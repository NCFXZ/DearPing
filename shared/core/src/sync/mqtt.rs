use crate::crypto::{decrypt_payload, encrypt_payload, EncryptedEnvelope};
use crate::domain::{SyncConnectionState, SyncSettings, SyncStatusInfo};
use crate::device_sync::{DeviceWireSnapshot, DEVICE_ROOM_CONTACT};
use crate::sync::{
    RoomSubscription, SyncInbound, SyncTransport, WireContactRequest, WireInboxMessage, WireLiveEvent, WireStateSnapshot,
    CONTACT_INBOX, REVOKED_PAIRING_PREFIX,
};
use chrono::Utc;
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS, SubscribeFilter, TlsConfiguration, Transport};
use std::collections::{HashMap,HashSet};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;
use tracing::{debug, warn};

const TOPIC_PREFIX: &str = "dearping/v1";

#[derive(Debug)]
enum MqttCmd {
    ActivateContact { room_id: String },
    AuthorizeDevices { device_id: String },
    ActivateSync { device_id: String },
    PublishDevices { room: RoomSubscription, snapshot: DeviceWireSnapshot },
    Reconfigure {
        /// Automatic reconnects must not replace a newer user/service configuration.
        expected_generation: Option<String>,
        retry_delay_secs: u64,
        settings: SyncSettings,
        device_id: String,
        rooms: Vec<RoomSubscription>,
    },
    PublishState {
        room: RoomSubscription,
        snapshot: WireStateSnapshot,
    },
    PublishLive {
        room: RoomSubscription,
        event: WireLiveEvent,
    },
    PublishRequest {
        inbox: RoomSubscription,
        request_id: String,
        request: Option<WireContactRequest>,
    },
}

/// Latest outgoing inbox publication per topic, replayed after every reconnect.
type RequestCache = Arc<Mutex<HashMap<String, (RoomSubscription, String, Option<WireContactRequest>)>>>;

pub struct MqttSyncTransport {
    cmd_tx: mpsc::UnboundedSender<MqttCmd>,
}

impl MqttSyncTransport {
    /// Spawns the background MQTT worker onto the current Tokio runtime.
    pub fn spawn(inbound_tx: mpsc::UnboundedSender<SyncInbound>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        tokio::spawn(run_mqtt_supervisor(cmd_rx, inbound_tx, cmd_tx.downgrade()));
        Self { cmd_tx }
    }
}

impl SyncTransport for MqttSyncTransport {
    fn contact_preflight_enabled(&self) -> bool { true }
    fn activate_contact(&self, room_id:String) { let _=self.cmd_tx.send(MqttCmd::ActivateContact{room_id}); }
    fn authorize_devices(&self, device_id: String) { let _ = self.cmd_tx.send(MqttCmd::AuthorizeDevices { device_id }); }
    fn activate_sync(&self, device_id: String) { let _ = self.cmd_tx.send(MqttCmd::ActivateSync { device_id }); }
    fn publish_devices(&self, room: RoomSubscription, snapshot: DeviceWireSnapshot) {
        let _ = self.cmd_tx.send(MqttCmd::PublishDevices { room, snapshot });
    }
    fn reconfigure(
        &self,
        settings: SyncSettings,
        device_id: String,
        rooms: Vec<RoomSubscription>,
    ) {
        let _ = self.cmd_tx.send(MqttCmd::Reconfigure {
            expected_generation: None,
            retry_delay_secs: 2,
            settings,
            device_id,
            rooms,
        });
    }

    fn publish_state(&self, room: RoomSubscription, snapshot: WireStateSnapshot) {
        let _ = self.cmd_tx.send(MqttCmd::PublishState { room, snapshot });
    }

    fn publish_live(&self, room: RoomSubscription, event: WireLiveEvent) {
        let _ = self.cmd_tx.send(MqttCmd::PublishLive { room, event });
    }

    fn publish_contact_request(&self, inbox: RoomSubscription, request_id: String, request: Option<WireContactRequest>) {
        let _ = self.cmd_tx.send(MqttCmd::PublishRequest { inbox, request_id, request });
    }
}

struct ActiveSession {
    generation: String,
    client: AsyncClient,
    device_id: String,
    task_handle: tokio::task::JoinHandle<()>,
    rooms: Vec<RoomSubscription>,
    data_allowed: Arc<AtomicBool>,
    contacts_allowed: Arc<AtomicBool>,
    preflight_done: Arc<AtomicBool>,
    contact_preflight: Arc<Mutex<HashSet<String>>>,
    contact_authorized: Arc<Mutex<HashSet<String>>>,
    contact_started: Arc<Mutex<HashSet<String>>>,
}

impl ActiveSession {
    fn abort(self) {
        self.task_handle.abort();
    }
}

async fn run_mqtt_supervisor(
    mut cmd_rx: mpsc::UnboundedReceiver<MqttCmd>,
    inbound_tx: mpsc::UnboundedSender<SyncInbound>,
    reconnect_tx: mpsc::WeakUnboundedSender<MqttCmd>,
) {
    let mut session: Option<ActiveSession> = None;
    let device_cache: Arc<Mutex<HashMap<String, DeviceWireSnapshot>>> = Arc::new(Mutex::new(HashMap::new()));
    let state_cache: Arc<Mutex<HashMap<String, WireStateSnapshot>>> = Arc::new(Mutex::new(HashMap::new()));
    let request_cache: RequestCache = Arc::new(Mutex::new(HashMap::new()));
    let mut cache_device_id: Option<String> = None;

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            MqttCmd::ActivateContact {room_id} => {
                if let Some(active)=&session {
                    if !active.contact_preflight.lock().unwrap().contains(&room_id) || !active.rooms.iter().any(|r| normal_contact(r) && r.room_id==room_id) { continue; }
                    active.contact_authorized.lock().unwrap().insert(room_id);
                    activate_ready_contacts(active,&state_cache).await;
                }
            }
            MqttCmd::AuthorizeDevices { device_id } => {
                if let Some(active) = &session {
                    if active.device_id != device_id || !active.preflight_done.load(Ordering::SeqCst) || active.data_allowed.swap(true, Ordering::SeqCst) { continue; }
                    for room in active.rooms.iter().filter(|r| r.contact_id == DEVICE_ROOM_CONTACT) {
                        let cached = device_cache.lock().unwrap().get(&room.room_id).cloned();
                        if let Some(snapshot) = cached { publish_device_snapshot(&active.client, &device_id, room, &snapshot).await; }
                    }
                }
            }
            MqttCmd::ActivateSync { device_id } => {
                if let Some(active) = &session {
                    if active.device_id != device_id || !active.preflight_done.load(Ordering::SeqCst) || !active.data_allowed.load(Ordering::SeqCst) || active.contacts_allowed.swap(true, Ordering::SeqCst) { continue; }
                    activate_ready_contacts(active,&state_cache).await;
                    let requests:Vec<_>=request_cache.lock().unwrap().values().cloned().collect();
                    for (inbox,id,request) in requests {publish_inbox(&active.client,&inbox,&id,request.as_ref()).await;}
                }
            }
            MqttCmd::Reconfigure {
                expected_generation,
                retry_delay_secs,
                settings,
                device_id,
                rooms,
            } => {
                if let Some(expected) = expected_generation {
                    if session.as_ref().map(|s| s.generation.as_str()) != Some(expected.as_str()) { continue; }
                }
                // A new local identity must not replay the previous identity's queued data.
                if cache_device_id.as_deref().is_some_and(|previous| previous != device_id) {
                    device_cache.lock().unwrap().clear();
                    state_cache.lock().unwrap().clear();
                    request_cache.lock().unwrap().clear();
                }
                cache_device_id = Some(device_id.clone());
                if let Some(prev) = session.take() {
                    prev.abort();
                }

                // The friend inbox and own-device room are not pairings with other people.
                let paired_count = rooms.iter().filter(|r| normal_contact(r)).count();
                if !settings.enabled {
                    let _ = inbound_tx.send(SyncInbound::StatusChanged(SyncStatusInfo {
                        state: SyncConnectionState::Disabled,
                        paired_rooms: paired_count,
                        last_error: None,
                        last_sync_ms: None,
                    }));
                    continue;
                }

                if rooms.is_empty() {
                    let _ = inbound_tx.send(SyncInbound::StatusChanged(SyncStatusInfo {
                        state: SyncConnectionState::Idle,
                        paired_rooms: 0,
                        last_error: None,
                        last_sync_ms: None,
                    }));
                    continue;
                }

                let _ = inbound_tx.send(SyncInbound::StatusChanged(SyncStatusInfo {
                    state: SyncConnectionState::Connecting,
                    paired_rooms: paired_count,
                    last_error: None,
                    last_sync_ms: None,
                }));

                let short_id: String = device_id.chars().take(12).collect();
                let client_id = format!(
                    "dp-{short_id}-{}",
                    Utc::now().timestamp_millis() % 100_000
                );
                let mut opts = MqttOptions::new(
                    client_id,
                    settings.broker_host.trim(),
                    settings.broker_port,
                );
                opts.set_keep_alive(Duration::from_secs(30));
                opts.set_clean_session(true);
                opts.set_max_packet_size(8 * 1024 * 1024, 8 * 1024 * 1024);

                if settings.use_tls {
                    opts.set_transport(Transport::Tls(TlsConfiguration::Native));
                }
                if let (Some(user), Some(pass)) = (&settings.username, &settings.password) {
                    if !user.trim().is_empty() {
                        opts.set_credentials(user.trim(), pass);
                    }
                }

                let (client, mut eventloop) = AsyncClient::new(opts, 64);
                let generation = uuid::Uuid::new_v4().to_string();
                let generation_loop = generation.clone();
                let reconnect_tx_loop = reconnect_tx.clone();
                let reconnect_settings = settings.clone();
                let reconnect_rooms = rooms.clone();

                let mut rooms_by_id = HashMap::new();
                for r in &rooms {
                    rooms_by_id.insert(r.room_id.clone(), r.clone());
                }

                let rooms_for_loop = rooms_by_id.clone();
                let my_device_id = device_id.clone();
                let inbound_clone = inbound_tx.clone();
                let client_clone = client.clone();
                let device_cache_loop = device_cache.clone();
                let request_cache_loop = request_cache.clone();
                let has_devices = rooms.iter().any(|r| r.contact_id == DEVICE_ROOM_CONTACT);
                let data_allowed = Arc::new(AtomicBool::new(!has_devices));
                let contacts_allowed = Arc::new(AtomicBool::new(!has_devices));
                let preflight_done = Arc::new(AtomicBool::new(false));
                let data_allowed_loop = data_allowed.clone();
                let contacts_allowed_loop = contacts_allowed.clone();
                let preflight_loop = preflight_done.clone();
                let contact_preflight=Arc::new(Mutex::new(HashSet::<String>::new()));
                let contact_authorized=Arc::new(Mutex::new(HashSet::<String>::new()));
                let contact_started=Arc::new(Mutex::new(HashSet::<String>::new()));
                let contact_preflight_loop=contact_preflight.clone();
                let contact_authorized_loop=contact_authorized.clone();
                let contact_started_loop=contact_started.clone();

                let task_handle = tokio::spawn(async move {
                    let mut backoff_secs = retry_delay_secs;
                    let mut subacks = 0usize;
                    let mut barrier_nonce = String::new();
                    // Children are aborted when the connection task is replaced. Never
                    // await request-channel capacity from the task polling that channel.
                    let mut preflight_tasks=tokio::task::JoinSet::new();
                    loop {
                        match eventloop.poll().await {
                            Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                                backoff_secs = 2;
                                subacks = 0;
                                data_allowed_loop.store(!has_devices, Ordering::SeqCst);
                                contacts_allowed_loop.store(!has_devices, Ordering::SeqCst);
                                preflight_loop.store(false, Ordering::SeqCst);
                                contact_preflight_loop.lock().unwrap().clear();
                                contact_authorized_loop.lock().unwrap().clear();
                                contact_started_loop.lock().unwrap().clear();
                                let _=inbound_clone.send(SyncInbound::ContactSyncStarted);
                                barrier_nonce = uuid::Uuid::new_v4().to_string();
                                if rooms_for_loop.values().any(|r| r.contact_id == DEVICE_ROOM_CONTACT) {
                                    let _ = inbound_clone.send(SyncInbound::DeviceSyncStarted);
                                }
                                preflight_tasks.abort_all();
                                let mut filters=Vec::with_capacity(rooms_for_loop.len()*2);
                                // Subscribe to controls first, batching filters into one request.
                                for (room_id, room) in &rooms_for_loop {
                                    if room.contact_id == CONTACT_INBOX {
                                        filters.push(SubscribeFilter::new(format!("{TOPIC_PREFIX}/{room_id}/request/+"),QoS::AtLeastOnce));
                                        continue;
                                    }
                                    let (state_filter, live_filter) = if room.contact_id == DEVICE_ROOM_CONTACT {
                                        filters.push(SubscribeFilter::new(format!("{TOPIC_PREFIX}/{room_id}/device-control/+"), QoS::AtLeastOnce));
                                        (format!("{TOPIC_PREFIX}/{room_id}/devices/+"), format!("{TOPIC_PREFIX}/{room_id}/barrier/{my_device_id}"))
                                    } else {
                                        (format!("{TOPIC_PREFIX}/{room_id}/unpair/+"), format!("{TOPIC_PREFIX}/{room_id}/contact-barrier/{my_device_id}"))
                                    };
                                    filters.push(SubscribeFilter::new(state_filter,QoS::AtLeastOnce));
                                    filters.push(SubscribeFilter::new(live_filter,QoS::AtLeastOnce));
                                }
                                let subscriber=client_clone.clone();
                                preflight_tasks.spawn(async move {
                                    if let Err(error)=subscriber.subscribe_many(filters).await {warn!("MQTT control subscribe error: {error}");}
                                });
                                let _ = inbound_clone.send(SyncInbound::StatusChanged(
                                    SyncStatusInfo {
                                        state: SyncConnectionState::Connected,
                                        paired_rooms: paired_count,
                                        last_error: None,
                                        last_sync_ms: Some(Utc::now().timestamp_millis()),
                                    },
                                ));
                            }
                            Ok(Event::Incoming(Incoming::SubAck(ack))) => {
                                if ack.return_codes.iter().any(|v| matches!(v, rumqttc::SubscribeReasonCode::Failure)) {
                                    warn!("MQTT subscription rejected; device notifications remain paused");
                                    continue;
                                }
                                subacks += 1;
                                if subacks == 1 {
                                    let publisher=client_clone.clone();
                                    let rooms:Vec<_>=rooms_for_loop.values().cloned().collect();
                                    let cache=device_cache_loop.clone();
                                    let device=my_device_id.clone();
                                    let nonce=barrier_nonce.clone();
                                    let requests:Vec<_>=request_cache_loop.lock().unwrap().values().cloned().collect();
                                    let request_gate=contacts_allowed_loop.clone();
                                    preflight_tasks.spawn(async move {
                                    for (inbox,request_id,request) in requests.iter().filter(|_|request_gate.load(Ordering::SeqCst)) {
                                        publish_inbox(&publisher,inbox,request_id,request.as_ref()).await;
                                    }
                                    for room in rooms.iter().filter(|r| r.contact_id.starts_with(REVOKED_PAIRING_PREFIX)) {
                                        publish_json(&publisher,room,&device,"unpair",true,&true).await;
                                    }
                                    for room in rooms.iter().filter(|r| normal_contact(r)) {
                                        publish_json(&publisher,room,&device,"contact-barrier",false,&nonce).await;
                                    }
                                    for room in rooms.iter().filter(|r| r.contact_id == DEVICE_ROOM_CONTACT) {
                                        let cached = cache.lock().unwrap().get(&room.room_id).cloned();
                                        if let Some(snapshot) = cached {
                                            publish_device_hello(&publisher, &device, room, &snapshot).await;
                                        }
                                        // This echo is a broker round trip after all subscriptions were acknowledged.
                                        publish_json(&publisher, room, &device, "barrier", false, &nonce).await;
                                    }
                                    });
                                }
                            }
                            Ok(Event::Incoming(Incoming::Publish(publish))) => {
                                if let Some(room)=rooms_for_loop.values().find(|r| normal_contact(r) && publish.topic==format!("{TOPIC_PREFIX}/{}/contact-barrier/{my_device_id}",r.room_id)) {
                                    if let Ok(envelope)=serde_json::from_slice::<EncryptedEnvelope>(&publish.payload) {
                                        if let Ok(plain)=decrypt_payload(&room.enc_key,publish.topic.as_bytes(),&envelope) {
                                            if serde_json::from_slice::<String>(&plain).ok().as_deref()==Some(barrier_nonce.as_str()) {
                                                contact_preflight_loop.lock().unwrap().insert(room.room_id.clone());
                                                let _=inbound_clone.send(SyncInbound::ContactCaughtUp{room_id:room.room_id.clone()});
                                            }
                                        }
                                    }
                                    continue;
                                }
                                if let Some(room) = rooms_for_loop.values().find(|r| r.contact_id == DEVICE_ROOM_CONTACT && publish.topic == format!("{TOPIC_PREFIX}/{}/barrier/{my_device_id}", r.room_id)) {
                                    if let Ok(envelope) = serde_json::from_slice::<EncryptedEnvelope>(&publish.payload) {
                                        if let Ok(plain) = decrypt_payload(&room.enc_key, publish.topic.as_bytes(), &envelope) {
                                            if serde_json::from_slice::<String>(&plain).ok().as_deref() == Some(barrier_nonce.as_str()) {
                                                preflight_loop.store(true, Ordering::SeqCst);
                                                let _ = inbound_clone.send(SyncInbound::DeviceSyncCaughtUp);
                                            }
                                        }
                                    }
                                    continue;
                                }
                                handle_incoming_publish(
                                    &publish.topic,
                                    &publish.payload,
                                    &my_device_id,
                                    &rooms_for_loop,
                                    &inbound_clone,
                                );
                            }
                            Ok(_) => {}
                            Err(err) => {
                                preflight_tasks.abort_all();
                                // rumqttc automatically queues unacknowledged publications and
                                // subscriptions for replay. Reusing its EventLoop would send those
                                // before our membership/unpair barriers. Retire the entire client,
                                // including its private request channel, and rebuild from the
                                // persisted caches only after a fresh control preflight.
                                data_allowed_loop.store(false, Ordering::SeqCst);
                                contacts_allowed_loop.store(false, Ordering::SeqCst);
                                preflight_loop.store(false, Ordering::SeqCst);
                                contact_preflight_loop.lock().unwrap().clear();
                                contact_authorized_loop.lock().unwrap().clear();
                                contact_started_loop.lock().unwrap().clear();
                                let _=inbound_clone.send(SyncInbound::ContactSyncStarted);
                                if rooms_for_loop.values().any(|r| r.contact_id == DEVICE_ROOM_CONTACT) {
                                    let _ = inbound_clone.send(SyncInbound::DeviceSyncStarted);
                                }
                                warn!("MQTT poll error: {err}");
                                let _ = inbound_clone.send(SyncInbound::StatusChanged(
                                    SyncStatusInfo {
                                        state: SyncConnectionState::Error,
                                        paired_rooms: paired_count,
                                        last_error: Some(err.to_string()),
                                        last_sync_ms: None,
                                    },
                                ));
                                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                                if let Some(tx) = reconnect_tx_loop.upgrade() {
                                    let _ = tx.send(MqttCmd::Reconfigure {
                                        expected_generation: Some(generation_loop.clone()),
                                        retry_delay_secs: (backoff_secs * 2).min(30),
                                        settings: reconnect_settings.clone(),
                                        device_id: my_device_id.clone(),
                                        rooms: reconnect_rooms.clone(),
                                    });
                                }
                                break;
                            }
                        }
                    }
                });

                session = Some(ActiveSession {
                    generation,
                    client,
                    device_id,
                    task_handle,
                    rooms,
                    data_allowed,
                    contacts_allowed,
                    preflight_done,
                    contact_preflight,
                    contact_authorized,
                    contact_started,
                });
            }
            MqttCmd::PublishState { room, snapshot } => {
                let previous = state_cache.lock().unwrap().insert(room.room_id.clone(), snapshot.clone());
                if let Some(active) = &session {
                    if !active.contacts_allowed.load(Ordering::SeqCst) || !active.contact_started.lock().unwrap().contains(&room.room_id) || !active.rooms.iter().any(|r| normal_contact(r) && r.room_id == room.room_id) { continue; }
                    publish_contact_state(&active.client, &active.device_id, &room, &snapshot, previous.as_ref()).await;
                }
            }
            MqttCmd::PublishDevices { room, snapshot } => {
                device_cache.lock().unwrap().insert(room.room_id.clone(), snapshot.clone());
                if let Some(active) = &session {
                    if !active.rooms.iter().any(|r| r.room_id == room.room_id) { continue; }
                    if active.data_allowed.load(Ordering::SeqCst) { publish_device_snapshot(&active.client, &active.device_id, &room, &snapshot).await; }
                    else { publish_device_hello(&active.client, &active.device_id, &room, &snapshot).await; }
                }
            }
            MqttCmd::PublishRequest { inbox, request_id, request } => {
                let topic = inbox_topic(&inbox, &request_id);
                request_cache.lock().unwrap().insert(topic, (inbox.clone(), request_id.clone(), request.clone()));
                if let Some(active) = &session {
                    if active.contacts_allowed.load(Ordering::SeqCst) {publish_inbox(&active.client, &inbox, &request_id, request.as_ref()).await;}
                }
            }
            MqttCmd::PublishLive { room, event } => {
                if let Some(active) = &session {
                    if !active.contacts_allowed.load(Ordering::SeqCst) || !active.contact_started.lock().unwrap().contains(&room.room_id) || !active.rooms.iter().any(|r| normal_contact(r) && r.room_id == room.room_id) { continue; }
                    publish_encrypted_live(&active.client, &active.device_id, &room, &event).await;
                }
            }
        }
    }

    if let Some(active) = session {
        active.abort();
    }
}

fn normal_contact(room:&RoomSubscription)->bool {
    room.contact_id!=DEVICE_ROOM_CONTACT && room.contact_id!=CONTACT_INBOX && !room.contact_id.starts_with(REVOKED_PAIRING_PREFIX)
}

fn inbox_topic(inbox: &RoomSubscription, request_id: &str) -> String {
    format!("{TOPIC_PREFIX}/{}/request/{request_id}", inbox.room_id)
}

/// Request ids are generated UUIDs; anything else on an inbox topic is ignored.
fn valid_request_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Both sealed requests and signed withdrawals stay retained for offline receivers.
/// `None` only clears legacy retained data; no code-key-only removal is authoritative.
async fn publish_inbox(client: &AsyncClient, inbox: &RoomSubscription, request_id: &str, request: Option<&WireContactRequest>) {
    let topic = inbox_topic(inbox, request_id);
    let Some(request) = request else {
        let _ = client.publish(topic, QoS::AtLeastOnce, true, Vec::<u8>::new()).await;
        return;
    };
    let message = WireInboxMessage::Request(request.clone());
    let Ok(plain) = serde_json::to_vec(&message) else { return; };
    let Ok(envelope) = encrypt_payload(&inbox.enc_key, topic.as_bytes(), &plain) else { return; };
    let Ok(body) = serde_json::to_vec(&envelope) else { return; };
    if let Err(error) = client.publish(topic, QoS::AtLeastOnce, true, body).await {
        warn!(%error, "Friend request publish will be retried on reconnect");
    }
}

async fn activate_ready_contacts(active:&ActiveSession, cache:&Arc<Mutex<HashMap<String,WireStateSnapshot>>>) {
    if !active.contacts_allowed.load(Ordering::SeqCst) { return; }
    for room in active.rooms.iter().filter(|r| normal_contact(r)) {
        if !active.contact_authorized.lock().unwrap().contains(&room.room_id) || !active.contact_started.lock().unwrap().insert(room.room_id.clone()) { continue; }
        let _=active.client.subscribe(format!("{TOPIC_PREFIX}/{}/state/+",room.room_id),QoS::AtLeastOnce).await;
        let _=active.client.subscribe(format!("{TOPIC_PREFIX}/{}/backlog/+",room.room_id),QoS::AtLeastOnce).await;
        let _=active.client.subscribe(format!("{TOPIC_PREFIX}/{}/live/+",room.room_id),QoS::AtLeastOnce).await;
        let cached=cache.lock().unwrap().get(&room.room_id).cloned();
        if let Some(snapshot)=cached { publish_contact_state(&active.client,&active.device_id,room,&snapshot,None).await; }
    }
}

async fn publish_contact_state(
    client: &AsyncClient, device_id: &str, room: &RoomSubscription, snapshot: &WireStateSnapshot, previous: Option<&WireStateSnapshot>,
) {
    publish_encrypted_state(client, device_id, room, snapshot).await;
    let previous_pages = previous.map_or(&[][..], |state| state.backlog_pages.as_slice());
    let mut page = WireStateSnapshot {
        sender_user_id: snapshot.sender_user_id.clone(), contact_approval: snapshot.contact_approval.clone(),
        notification_receipts: vec![], reminder_versions: Default::default(), deleted_reminders: Default::default(),
        sender_device_id: snapshot.sender_device_id.clone(), sender_name: snapshot.sender_name.clone(),
        sender_avatar_id: snapshot.sender_avatar_id.clone(), sender_custom_avatar_url: snapshot.sender_custom_avatar_url.clone(),
        sender_animated_avatar_url: snapshot.sender_animated_avatar_url.clone(), sender_dnd_enabled: snapshot.sender_dnd_enabled,
        reminders: vec![], recent_pings: vec![], updated_at_ms: snapshot.updated_at_ms,
        backlog_pages: vec![], backlog_only: false,
    };
    for index in 0..snapshot.backlog_pages.len().max(previous_pages.len()) {
        let pings = snapshot.backlog_pages.get(index).map_or(&[][..], Vec::as_slice);
        if previous_pages.get(index).is_some_and(|old| old.as_slice() == pings) { continue; }
        let sender_page = format!("{device_id}.{index}");
        if pings.is_empty() {
            let topic = format!("{TOPIC_PREFIX}/{}/backlog/{sender_page}", room.room_id);
            let _ = client.publish(topic, QoS::AtLeastOnce, true, Vec::new()).await;
        } else {
            page.recent_pings.clear();
            page.recent_pings.extend_from_slice(pings);
            publish_json(client, room, &sender_page, "backlog", true, &page).await;
        }
    }
}

async fn publish_device_hello(client: &AsyncClient, device_id: &str, room: &RoomSubscription, snapshot: &DeviceWireSnapshot) {
    let mut hello = snapshot.clone();
    hello.records.clear();
    hello.animated_avatars.clear();
    hello.static_avatars.clear();
    hello.reminder_scope_tombstones.clear();
    hello.membership_only = true;
    publish_json(client, room, device_id, "device-control", true, &hello).await;
    // Legacy peers listen only on the data topic. Let connected ones hear
    // enrollment and revocations without displacing its retained records.
    if snapshot.membership_only || !snapshot.removed_members.is_empty() || !snapshot.revoked_pairings.is_empty() {
        publish_json(client, room, device_id, "devices", false, &hello).await;
    }
}

async fn publish_json<T: serde::Serialize>(client: &AsyncClient, room: &RoomSubscription, device_id: &str, channel: &str, retained: bool, value: &T) {
    let topic = format!("{TOPIC_PREFIX}/{}/{channel}/{device_id}", room.room_id);
    let Ok(plain) = serde_json::to_vec(value) else { return; };
    let Ok(envelope) = encrypt_payload(&room.enc_key, topic.as_bytes(), &plain) else { return; };
    let Ok(body) = serde_json::to_vec(&envelope) else { return; };
    if let Err(error) = client.publish(topic, QoS::AtLeastOnce, retained, body).await {
        warn!(%error, "Device state publish will be retried on reconnect");
    }
}

async fn publish_device_snapshot(client: &AsyncClient, device_id: &str, room: &RoomSubscription, snapshot: &DeviceWireSnapshot) {
    publish_json(client, room, device_id, "devices", true, snapshot).await;
}

async fn publish_encrypted_state(
    client: &AsyncClient,
    device_id: &str,
    room: &RoomSubscription,
    snapshot: &WireStateSnapshot,
) {
    let topic = format!("{TOPIC_PREFIX}/{}/state/{device_id}", room.room_id);
    let Ok(plaintext) = serde_json::to_vec(snapshot) else {
        return;
    };
    let Ok(envelope) = encrypt_payload(&room.enc_key, topic.as_bytes(), &plaintext) else {
        return;
    };
    let Ok(body) = serde_json::to_vec(&envelope) else {
        return;
    };
    if let Err(e) = client.publish(topic, QoS::AtLeastOnce, true, body).await {
        warn!("MQTT publish state failed: {e}");
    }
}

async fn publish_encrypted_live(
    client: &AsyncClient,
    device_id: &str,
    room: &RoomSubscription,
    event: &WireLiveEvent,
) {
    let topic = format!("{TOPIC_PREFIX}/{}/live/{device_id}", room.room_id);
    let Ok(plaintext) = serde_json::to_vec(event) else {
        return;
    };
    let Ok(envelope) = encrypt_payload(&room.enc_key, topic.as_bytes(), &plaintext) else {
        return;
    };
    let Ok(body) = serde_json::to_vec(&envelope) else {
        return;
    };
    if let Err(e) = client.publish(topic, QoS::AtLeastOnce, false, body).await {
        warn!("MQTT publish live failed: {e}");
    }
}

fn handle_incoming_publish(
    topic: &str,
    payload: &[u8],
    my_device_id: &str,
    rooms_by_id: &HashMap<String, RoomSubscription>,
    inbound_tx: &mpsc::UnboundedSender<SyncInbound>,
) {
    // Expected: dearping/v1/<room_id>/<channel>/<sender_device_id>
    let parts: Vec<&str> = topic.split('/').collect();
    if parts.len() != 5 || parts[0] != "dearping" || parts[1] != "v1" {
        return;
    }
    let room_id = parts[2];
    let channel = parts[3];
    let sender_device_id = parts[4];

    // Ignore our own echoes
    if sender_device_id == my_device_id {
        return;
    }

    let Some(room) = rooms_by_id.get(room_id) else {
        return;
    };

    let Ok(envelope) = serde_json::from_slice::<EncryptedEnvelope>(payload) else {
        debug!("Ignoring non-envelope payload on {topic}");
        return;
    };

    let Ok(plaintext) = decrypt_payload(&room.enc_key, topic.as_bytes(), &envelope) else {
        warn!("Failed to decrypt E2EE message on {topic}");
        return;
    };

    match channel {
        "devices" | "device-control" if room.contact_id == DEVICE_ROOM_CONTACT => {
            if let Ok(snapshot) = serde_json::from_slice::<DeviceWireSnapshot>(&plaintext) {
                if snapshot.device_id == sender_device_id && (channel == "devices" || snapshot.membership_only) {
                    let _ = inbound_tx.send(SyncInbound::DeviceSnapshot(snapshot));
                }
            }
        }
        "request" if room.contact_id == CONTACT_INBOX => {
            if !valid_request_id(sender_device_id) { return; }
            if let Ok(WireInboxMessage::Request(request)) = serde_json::from_slice::<WireInboxMessage>(&plaintext) {
                let _ = inbound_tx.send(SyncInbound::ContactRequest { request_id: sender_device_id.to_string(), request: Some(request) });
            }
        }
        "unpair" if room.contact_id != DEVICE_ROOM_CONTACT && room.contact_id != CONTACT_INBOX => {
            if serde_json::from_slice::<bool>(&plaintext).ok()==Some(true) { let _=inbound_tx.send(SyncInbound::PairingRevoked{room_id:room.room_id.clone()}); }
        }
        "state" if normal_contact(room) => {
            if let Ok(snapshot) = serde_json::from_slice::<WireStateSnapshot>(&plaintext) {
                if snapshot.sender_device_id != sender_device_id { return; }
                let _ = inbound_tx.send(SyncInbound::StateSnapshot {
                    contact_id: room.contact_id.clone(),
                    room_id: room_id.to_string(),
                    snapshot,
                });
            }
        }
        "backlog" if normal_contact(room) => {
            let Some((sender, index)) = sender_device_id.rsplit_once('.') else { return; };
            if sender == my_device_id || index.parse::<u64>().is_err() { return; }
            if let Ok(mut snapshot) = serde_json::from_slice::<WireStateSnapshot>(&plaintext) {
                if snapshot.sender_device_id != sender || snapshot.recent_pings.is_empty() || snapshot.recent_pings.len() > 30 { return; }
                snapshot.backlog_only = true;
                let _ = inbound_tx.send(SyncInbound::StateSnapshot {
                    contact_id: room.contact_id.clone(), room_id: room_id.to_string(), snapshot,
                });
            }
        }
        "live" if normal_contact(room) => {
            if let Ok(event) = serde_json::from_slice::<WireLiveEvent>(&plaintext) {
                let sender_matches = match &event {
                    WireLiveEvent::InstantPing { sender_device_id, .. } | WireLiveEvent::ProfileUpdated { sender_device_id, .. } => sender_device_id.as_str() == parts[4],
                    _ => true,
                };
                if !sender_matches { return; }
                let _ = inbound_tx.send(SyncInbound::LiveEvent {
                    contact_id: room.contact_id.clone(),
                    room_id: room_id.to_string(),
                    event,
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod adversarial_tests {
    use super::*;
    use serde_json::{json,Value};
    fn receive(channel:&str,room_kind:&str,body:Value)->Option<SyncInbound> {
        let keys=crate::crypto::derive_room_keys("local-test-mqtt-envelope").unwrap();
        let topic=format!("dearping/v1/{}/{channel}/peer",keys.room_id);
        let envelope=encrypt_payload(&keys.enc_key,topic.as_bytes(),&serde_json::to_vec(&body).unwrap()).unwrap();
        let room=RoomSubscription{contact_id:room_kind.into(),room_id:keys.room_id.clone(),enc_key:keys.enc_key};
        let(tx,mut rx)=mpsc::unbounded_channel();
        handle_incoming_publish(&topic,&serde_json::to_vec(&envelope).unwrap(),"local",&HashMap::from([(keys.room_id,room)]),&tx);
        rx.try_recv().ok()
    }
    fn state(sender:&str)->Value {
        json!({"sender_device_id":sender,"sender_name":"Peer","sender_avatar_id":"boy_beanie","reminders":[],"recent_pings":[],"updated_at_ms":0})
    }
    fn profile(sender:&str)->Value {
        json!({"kind":"profile_updated","sender_device_id":sender,"sender_name":"Peer","sender_avatar_id":"boy_beanie","updated_at_ms":0})
    }
    #[test]
    fn mqtt_payload_identity_is_bound_to_its_authenticated_topic() {
        assert!(matches!(receive("state","contact",state("peer")),Some(SyncInbound::StateSnapshot{..})));
        assert!(receive("state","contact",state("spoofed-device")).is_none());
        assert!(matches!(receive("live","contact",profile("peer")),Some(SyncInbound::LiveEvent{..})));
        assert!(receive("live","contact",profile("spoofed-device")).is_none());
    }
    #[test]
    fn device_rooms_cannot_deliver_contact_events_or_state() {
        assert!(receive("state",DEVICE_ROOM_CONTACT,state("peer")).is_none());
        assert!(receive("live",DEVICE_ROOM_CONTACT,profile("peer")).is_none());
        assert!(receive("devices","contact",json!({"user_id":"u","device_id":"peer","device_name":"Peer","members":[],"records":[]})).is_none());
    }
    #[test]
    fn legacy_inbox_removals_cannot_change_secure_request_state() {
        assert!(receive("request", CONTACT_INBOX, json!({"kind":"withdrawn"})).is_none());
    }
    #[test]
    fn malformed_or_wrongly_authenticated_mqtt_packets_never_reach_the_service() {
        let keys=crate::crypto::derive_room_keys("local-test-mqtt-envelope").unwrap();
        let room=RoomSubscription{contact_id:"contact".into(),room_id:keys.room_id.clone(),enc_key:keys.enc_key};
        let rooms=HashMap::from([(keys.room_id.clone(),room)]);let(tx,mut rx)=mpsc::unbounded_channel();
        let topic=format!("dearping/v1/{}/state/peer",keys.room_id);
        for size in 0..256 {
            let malformed=vec![size as u8;size];handle_incoming_publish(&topic,&malformed,"local",&rooms,&tx);
            let malformed=json!({"v":1,"n":"!".repeat(size),"c":"A".repeat(size)});
            handle_incoming_publish(&topic,&serde_json::to_vec(&malformed).unwrap(),"local",&rooms,&tx);
        }
        let envelope=encrypt_payload(&keys.enc_key,b"different-topic",&serde_json::to_vec(&state("peer")).unwrap()).unwrap();
        handle_incoming_publish(&topic,&serde_json::to_vec(&envelope).unwrap(),"local",&rooms,&tx);
        assert!(rx.try_recv().is_err());
    }
}

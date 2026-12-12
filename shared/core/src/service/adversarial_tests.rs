use super::*;
use crate::storage::{StateStore, StorageError};
use crate::sync::NoopSyncTransport;

struct MemoryStore(Mutex<PersistedState>);
impl StateStore for MemoryStore {
    fn load(&self) -> Result<PersistedState, StorageError> { Ok(self.0.lock().unwrap().clone()) }
    fn save(&self, state: &PersistedState) -> Result<(), StorageError> { *self.0.lock().unwrap() = state.clone(); Ok(()) }
}
struct FailingStore { value:MemoryStore, fail:std::sync::atomic::AtomicBool }
impl StateStore for FailingStore {
    fn load(&self)->Result<PersistedState,StorageError>{self.value.load()}
    fn save(&self,state:&PersistedState)->Result<(),StorageError>{
        if self.fail.load(std::sync::atomic::Ordering::SeqCst){return Err(StorageError::Io(std::io::Error::other("disk full")));}
        self.value.save(state)
    }
}
fn failing_store()->Arc<FailingStore>{Arc::new(FailingStore{value:MemoryStore(Mutex::new(PersistedState::new_default())),fail:std::sync::atomic::AtomicBool::new(false)})}

#[derive(Default)]
struct RecordingTransport{states:Mutex<Vec<WireStateSnapshot>>,live:Mutex<Vec<WireLiveEvent>>}
impl SyncTransport for RecordingTransport {
    fn reconfigure(&self,_:SyncSettings,_:String,_:Vec<RoomSubscription>){}
    fn publish_state(&self,_:RoomSubscription,state:WireStateSnapshot){self.states.lock().unwrap().push(state);}
    fn publish_live(&self,_:RoomSubscription,event:WireLiveEvent){self.live.lock().unwrap().push(event);}
}

#[test]
fn stale_drafts_cannot_use_a_contact_id_reassigned_to_a_different_peer() {
    let id = "partner-default";
    let mut state = PersistedState::new_default();
    state.contacts.iter_mut().find(|contact| contact.id == id).unwrap().pairing_secret = "first-paired-room".into();
    let store = Arc::new(MemoryStore(Mutex::new(state)));
    let service = DearPingService::new(store, Arc::new(NoopSyncTransport)).unwrap();
    let token = service.get_snapshot().recipient_tokens[id].clone();
    service.patch_contact(PatchContactInput { id: id.into(), name: Some("New remark".into()), relation: None }).unwrap();
    assert_eq!(service.get_snapshot().recipient_tokens[id], token);
    let reminder = || CreateReminderInput {
        title: "Reminder draft".into(), target_contact_id: id.into(),
        schedule: ScheduleRule::Daily { times: vec!["11:00".into()] },
    };
    let existing = service.create_reminder_for_recipient(reminder(), Some(&token)).unwrap().reminders[0].reminder.id.clone();

    // Enrollment can preserve a different computer's contact under this ID.
    service.inner.lock().unwrap().persisted.contacts.iter_mut()
        .find(|contact| contact.id == id).unwrap().pairing_secret = "other-paired-room".into();
    let ping = || SendInstantPingInput { content: "Unsaved draft".into(), target_contact_id: id.into(), ..Default::default() };
    let patch = PatchReminderInput { id: existing, title: Some("Edited draft".into()), target_contact_id: None,
        schedule: None, expected_target_contact_id: Some(id.into()) };
    assert_eq!(service.send_instant_ping_for_recipient(ping(), Some(&token)).unwrap_err(), "recipient_changed");
    assert_eq!(service.send_quick_ping_for_recipient(ping(), Some(&token)).unwrap_err(), "recipient_changed");
    assert_eq!(service.create_reminder_for_recipient(reminder(), Some(&token)).unwrap_err(), "recipient_changed");
    assert_eq!(service.patch_reminder_for_recipient(patch, Some(&token)).unwrap_err(), "recipient_changed");
    let current = service.get_snapshot();
    assert!(current.instant_pings.is_empty());
    assert_eq!(current.reminders.len(), 1);
    assert_eq!(current.reminders[0].reminder.title, "Reminder draft");
    assert!(service.send_instant_ping_for_recipient(ping(), Some(&current.recipient_tokens[id])).is_ok());
}

#[test]
fn failed_startup_migration_or_unread_recovery_never_starts_the_transport() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct StartupStore { value: MemoryStore, writes: AtomicUsize, fail_on: AtomicUsize }
    impl StateStore for StartupStore {
        fn load(&self) -> Result<PersistedState, StorageError> { self.value.load() }
        fn save(&self, state: &PersistedState) -> Result<(), StorageError> {
            let write = self.writes.fetch_add(1, Ordering::SeqCst) + 1;
            if write == self.fail_on.load(Ordering::SeqCst) {
                return Err(StorageError::Io(std::io::Error::other("startup disk full")));
            }
            self.value.save(state)
        }
    }
    #[derive(Default)]
    struct StartupTransport(AtomicUsize);
    impl SyncTransport for StartupTransport {
        fn reconfigure(&self, _: SyncSettings, _: String, _: Vec<RoomSubscription>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        fn publish_state(&self, _: RoomSubscription, _: WireStateSnapshot) { panic!("startup failed before publish"); }
        fn publish_live(&self, _: RoomSubscription, _: WireLiveEvent) { panic!("startup failed before publish"); }
    }
    for fail_on in [1, 2] {
        let mut persisted = PersistedState::new_default();
        persisted.friend_identity_secret.clear();
        // A linked device performs a second durable write after unread recovery.
        persisted.device_sync.pairing_code = device_sync::generate_device_code();
        let store = Arc::new(StartupStore { value: MemoryStore(Mutex::new(persisted)),
            writes: AtomicUsize::new(0), fail_on: AtomicUsize::new(fail_on) });
        let transport = Arc::new(StartupTransport::default());
        assert!(DearPingService::new(store.clone(), transport.clone()).err().unwrap().contains("startup disk full"));
        assert_eq!(store.writes.load(Ordering::SeqCst), fail_on);
        assert_eq!(transport.0.load(Ordering::SeqCst), 0);
        if fail_on == 1 { assert!(store.load().unwrap().friend_identity_secret.is_empty()); }
        // Once storage recovers, the persisted secret and published address agree.
        store.fail_on.store(0, Ordering::SeqCst);
        let recovered = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        let saved = store.load().unwrap();
        assert_eq!(crate::friend_crypto::Identity::from_secret_hex(&saved.friend_identity_secret).unwrap().friend_code(),
            recovered.get_snapshot().profile.friend_code);
    }
}

#[test]
fn failed_contact_catchup_keeps_unread_work_paused_until_a_durable_retry() {
    use std::sync::atomic::Ordering;
    let store=failing_store();
    store.value.0.lock().unwrap().contacts.iter_mut().find(|c|c.id=="partner-default").unwrap().pairing_secret="test-default-room".into();
    let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    svc.send_instant_ping(SendInstantPingInput{content:"Wait for durable catchup".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    let id=svc.get_active_popup().unwrap().id;
    svc.handle_sync_inbound(SyncInbound::ContactSyncStarted);
    let before=serde_json::to_value(svc.get_snapshot()).unwrap();
    let mut events=svc.subscribe();store.fail.store(true,Ordering::SeqCst);
    svc.handle_sync_inbound(SyncInbound::ContactCaughtUp{room_id:room("test-default-room")});
    assert_eq!(serde_json::to_value(svc.get_snapshot()).unwrap(),before);
    assert!(events.try_recv().is_err());
    store.fail.store(false,Ordering::SeqCst);
    svc.handle_sync_inbound(SyncInbound::ContactCaughtUp{room_id:room("test-default-room")});
    assert_eq!(svc.get_active_popup().unwrap().id,id);
    assert_eq!(store.load().unwrap().open_notification.unwrap().id,id);
}

#[test]
fn failed_device_snapshot_or_catchup_does_not_publish_uncommitted_membership_or_popups() {
    use std::sync::atomic::Ordering;
    for snapshot_phase in [false,true] {
        let store=failing_store();let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
        svc.create_my_device_code("A".into()).unwrap();
        svc.send_instant_ping(SendInstantPingInput{content:"Retry durable device catchup".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
        let id=svc.get_active_popup().unwrap().id;
        svc.handle_sync_inbound(SyncInbound::DeviceSyncStarted);
        let event=if snapshot_phase {
            let mut wire=device_sync::wire_snapshot(&store.load().unwrap()).unwrap();
            wire.device_id="peer-device".into();wire.membership_only=true;
            wire.members.push(device_sync::LinkedDevice{id:wire.device_id.clone(),name:"B".into(),updated_at_ms:Utc::now().timestamp_millis()});
            SyncInbound::DeviceSnapshot(wire)
        } else { SyncInbound::DeviceSyncCaughtUp };
        let before=serde_json::to_value(svc.get_snapshot()).unwrap();let mut events=svc.subscribe();
        store.fail.store(true,Ordering::SeqCst);svc.handle_sync_inbound(event.clone());
        assert_eq!(serde_json::to_value(svc.get_snapshot()).unwrap(),before);
        assert!(events.try_recv().is_err());
        store.fail.store(false,Ordering::SeqCst);svc.handle_sync_inbound(event);
        if snapshot_phase {
            assert!(store.load().unwrap().device_sync.members.contains_key("peer-device"));
        } else {
            assert_eq!(svc.get_active_popup().unwrap().id,id);
            assert_eq!(store.load().unwrap().open_notification.unwrap().id,id);
        }
    }
}

#[test]
fn failed_device_snapshot_keeps_authenticated_revocations_fail_closed() {
    use std::sync::atomic::Ordering;
    let store=failing_store();let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    svc.create_my_device_code("A".into()).unwrap();
    svc.upsert_contact(UpsertContactInput{id:Some("partner-default".into()),name:"Peer".into(),relation:RelationKind::Friend,
        avatar_id:"boy_beanie".into(),custom_avatar_url:None,pairing_secret:"revoked-secret".into()}).unwrap();
    let mut wire=device_sync::wire_snapshot(&store.load().unwrap()).unwrap();
    wire.device_id="trusted-peer".into();wire.membership_only=true;
    wire.removed_members.insert("revoked-device".into(),device_sync::RecordVersion{counter:1,device_id:wire.device_id.clone()});
    wire.revoked_pairings.insert(room("revoked-secret"),"revoked-secret".into());
    let mut events=svc.subscribe();store.fail.store(true,Ordering::SeqCst);
    svc.handle_sync_inbound(SyncInbound::DeviceSnapshot(wire.clone()));
    let inner=svc.inner.lock().unwrap();
    assert!(inner.persisted.device_sync.removed_members.contains_key("revoked-device"));
    assert!(inner.persisted.revoked_pairings.contains_key(&room("revoked-secret")));
    assert!(!inner.persisted.contacts.iter().any(|c|c.id=="partner-default"));
    assert!(!inner.devices_ready);assert!(inner.active_popup.is_none());drop(inner);
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)));}
    // Recovery persists the same terminal security state rather than restoring
    // the old pairing, even if the retained packet is delivered a second time.
    store.fail.store(false,Ordering::SeqCst);svc.handle_sync_inbound(SyncInbound::DeviceSnapshot(wire));
    let saved=store.load().unwrap();
    assert!(saved.device_sync.removed_members.contains_key("revoked-device"));
    assert!(saved.revoked_pairings.contains_key(&room("revoked-secret")));
}

#[test]
fn failed_user_writes_do_not_leak_messages_reminders_or_contacts_into_a_later_save(){
    use std::sync::atomic::Ordering;
    let store=failing_store();let tx=Arc::new(RecordingTransport::default());let svc=DearPingService::new(store.clone(),tx.clone()).unwrap();
    let contact=|id,name:&str|UpsertContactInput{id,name:name.into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:"test-room".into()};
    svc.upsert_contact(contact(Some("partner-default".into()),"Original peer")).unwrap();
    tx.states.lock().unwrap().clear();tx.live.lock().unwrap().clear();
    store.fail.store(true,Ordering::SeqCst);
    assert!(svc.send_instant_ping(SendInstantPingInput{content:"Failed outgoing".into(),target_contact_id:"partner-default".into(),..Default::default()}).is_err());
    assert!(svc.create_reminder(CreateReminderInput{title:"Failed reminder".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).is_err());
    assert!(svc.upsert_contact(contact(Some("partner-default".into()),"Must not rename")).is_err());
    assert!(svc.upsert_contact(contact(None,"Must not add")).is_err());
    let failed=svc.get_snapshot();assert!(failed.instant_pings.is_empty());assert!(failed.reminders.is_empty());assert!(failed.history.is_empty());
    assert_eq!(failed.contacts.len(),2);assert_eq!(failed.contacts.iter().find(|c|c.id=="partner-default").unwrap().name,"Original peer");
    assert!(tx.states.lock().unwrap().is_empty());assert!(tx.live.lock().unwrap().is_empty());
    store.fail.store(false,Ordering::SeqCst);
    let saved=svc.send_instant_ping(SendInstantPingInput{content:"Only successful outgoing".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    assert_eq!(saved.instant_pings.len(),1);assert_eq!(saved.instant_pings[0].content,"Only successful outgoing");
    for state in tx.states.lock().unwrap().iter(){assert!(state.reminders.is_empty());assert!(state.recent_pings.iter().all(|p|p.content=="Only successful outgoing"));}
    assert_eq!(store.load().unwrap().instant_pings.len(),1);
}

#[test]
fn failed_device_enrollment_and_rename_restore_identity_and_notification_state(){
    use std::sync::atomic::Ordering;
    let store=failing_store();let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    let original=svc.get_snapshot();store.fail.store(true,Ordering::SeqCst);
    assert!(svc.create_my_device_code("Failed device".into()).is_err());
    assert!(!svc.get_snapshot().device_sync.enabled);assert_eq!(svc.get_snapshot().device_sync.user_id,original.device_sync.user_id);
    store.fail.store(false,Ordering::SeqCst);let code=svc.create_my_device_code("Original device".into()).unwrap();
    store.fail.store(true,Ordering::SeqCst);assert!(svc.rename_my_device("Failed rename".into()).is_err());
    assert_eq!(svc.get_snapshot().device_sync.device_name,"Original device");
    let joining_store=failing_store();let joining=DearPingService::new(joining_store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    joining.send_instant_ping(SendInstantPingInput{content:"Keep active on failed enrollment".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    let before=joining.get_snapshot();joining_store.fail.store(true,Ordering::SeqCst);
    assert!(joining.join_my_devices(code.clone(),"Joiner".into()).is_err());
    let failed=joining.get_snapshot();assert!(!failed.device_sync.enabled);assert_eq!(failed.device_sync.user_id,before.device_sync.user_id);
    assert_eq!(failed.active_popup.unwrap().id,before.active_popup.unwrap().id);
    assert!(joining.inner.lock().unwrap().persisted.pending_popups.is_empty());
    joining_store.fail.store(false,Ordering::SeqCst);assert!(joining.join_my_devices(code,"Joiner".into()).unwrap().device_sync.joining);
}
fn service() -> DearPingService {
    let mut state = PersistedState::new_default();
    state.contacts.iter_mut().find(|c| c.id == "partner-default").unwrap().pairing_secret = "test-default-room".into();
    DearPingService::new(Arc::new(MemoryStore(Mutex::new(state))), Arc::new(NoopSyncTransport)).unwrap()
}
fn room(secret: &str) -> String { derive_room_keys(secret).unwrap().room_id }
fn wire() -> WireStateSnapshot {
    WireStateSnapshot { sender_user_id: None, contact_approval: None, notification_receipts: vec![], reminder_versions: Default::default(), deleted_reminders: Default::default(), sender_device_id:"peer".into(), sender_name:"Peer".into(), sender_avatar_id:"boy_beanie".into(), sender_custom_avatar_url:None,sender_animated_avatar_url:None, sender_dnd_enabled:false, reminders:vec![],recent_pings:vec![],updated_at_ms:Utc::now().timestamp_millis(),backlog_pages:vec![],backlog_only:false }
}

#[test]
fn disabled_network_sync_keeps_self_notifications_available() {
    struct ContactGate;
    impl SyncTransport for ContactGate {
        fn contact_preflight_enabled(&self) -> bool { true }
        fn reconfigure(&self, _: SyncSettings, _: String, _: Vec<RoomSubscription>) {}
        fn publish_state(&self, _: RoomSubscription, _: WireStateSnapshot) {}
        fn publish_live(&self, _: RoomSubscription, _: WireLiveEvent) {}
    }
    let mut state = PersistedState::new_default();
    state.contacts.iter_mut().find(|c| c.id == "partner-default").unwrap().pairing_secret = "paired-test-room".into();
    let service = DearPingService::new(Arc::new(MemoryStore(Mutex::new(state))), Arc::new(ContactGate)).unwrap();
    let mut settings = service.get_snapshot().sync_settings;
    settings.enabled = false;
    service.update_sync_settings(settings).unwrap();
    let sent = service.send_quick_ping(SendInstantPingInput { content: "Local message".into(), target_contact_id: "self".into(), ..Default::default() }).unwrap();
    assert_eq!(sent.active_popup.unwrap().message, "Local message");
}

#[test]
fn later_contact_projection_fills_a_missing_quote_without_replaying_the_popup() {
    let service = service();
    let mut original = wire();
    original.recent_pings.push(WireInstantPing {
        id: "retained-reply".into(), content: "Same reply".into(), created_at_ms: Utc::now().timestamp_millis(),
        reply_to_id: Some("original-id".into()), reply_to_message: Some("The original text".into()),
    });
    let mut legacy = original.clone();
    legacy.recent_pings[0].reply_to_id = None;
    legacy.recent_pings[0].reply_to_message = None;
    let deliver = |snapshot| service.handle_sync_inbound(SyncInbound::StateSnapshot {
        room_id: room("test-default-room"), contact_id: "partner-default".into(), snapshot,
    });
    deliver(legacy);
    assert!(service.get_active_popup().unwrap().reply_to_message.is_none());
    let mut events = service.subscribe();
    deliver(original);
    let state = service.get_snapshot();
    assert_eq!(state.instant_pings[0].reply_to_id.as_deref(), Some("original-id"));
    assert_eq!(state.active_popup.unwrap().reply_to_message.as_deref(), Some("The original text"));
    while let Ok(event) = events.try_recv() { assert!(!matches!(event, ServiceEvent::PopupTriggered(_))); }
}
fn ack(id: &str) -> WireLiveEvent {
    WireLiveEvent::Ack { sender_user_id:None,ref_id:id.into(),source_kind:Some(PopupSourceKind::InstantPing),occurrence_key:None,responder_name:"Peer".into(),timestamp_ms:Utc::now().timestamp_millis() }
}

#[test]
fn peer_receipts_are_scoped_to_the_contact_and_replay_is_idempotent() {
    let svc=service();
    let a=svc.upsert_contact(UpsertContactInput {id:None,name:"A".into(),relation:RelationKind::Friend,avatar_id:"boy_beanie".into(),custom_avatar_url:None,pairing_secret:"secret-a".into()}).unwrap().contacts.into_iter().find(|c|c.name=="A").unwrap().id;
    let own=svc.send_instant_ping(SendInstantPingInput{content:"Self".into(),target_contact_id:"self".into(),..Default::default()}).unwrap().active_popup.unwrap().id;
    let out=svc.send_instant_ping(SendInstantPingInput{content:"A".into(),target_contact_id:a.clone(),..Default::default()}).unwrap().instant_pings.into_iter().find(|p|p.target_contact_id==a).unwrap().id;
    for id in [&own,&out] {
        svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event:ack(id)});
        svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event:WireLiveEvent::Snooze{sender_user_id:None,ref_id:id.clone(),source_kind:Some(PopupSourceKind::InstantPing),occurrence_key:None,responder_name:"Peer".into(),snoozed_until_ms:i64::MAX,snooze_minutes:None}});
    }
    let mut snapshot=wire(); snapshot.notification_receipts.push(device_sync::NotificationReceipt{ref_id:own.clone(),source_kind:PopupSourceKind::InstantPing,occurrence_key:None,status:ReceiptStatus::Acknowledged,timestamp_ms:1,snoozed_until_ms:None});
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot});
    assert!(svc.get_snapshot().instant_pings.iter().all(|p|p.acknowledged_at_ms.is_none()));
    assert_eq!(svc.get_active_popup().unwrap().id,own);
    assert!(svc.inner.lock().unwrap().persisted.notification_receipts.is_empty());
    svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("secret-a"),contact_id:a.clone(),event:ack(&out)});
    let expected=svc.get_snapshot().history.len();
    for _ in 0..100 { svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("secret-a"),contact_id:a.clone(),event:ack(&out)}); }
    let state=svc.get_snapshot();
    assert!(state.instant_pings.iter().find(|p|p.id==out).unwrap().acknowledged_at_ms.is_some());
    assert_eq!(state.history.len(),expected);
    assert_eq!(svc.inner.lock().unwrap().persisted.notification_receipts.len(),1);
}

#[test]
fn duplicate_and_old_replayed_pings_do_not_grow_records_or_queues() {
    let svc=service(); let mut snapshot=wire();
    snapshot.recent_pings=(0..1000).map(|i|WireInstantPing{id:format!("ping-{i}"),content:format!("Message {i}"),created_at_ms:i,reply_to_id:None,reply_to_message:None}).collect();
    snapshot.recent_pings.extend(snapshot.recent_pings[..10].to_vec());
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot:snapshot.clone()});
    assert_eq!(svc.get_snapshot().instant_pings.len(),1000);
    let queued=svc.inner.lock().unwrap().persisted.pending_popups.len(); assert!(queued<=MAX_PENDING_POPUPS);
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot});
    svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event:WireLiveEvent::InstantPing{sender_user_id:None,sender_device_id:"peer".into(),sender_name:"Peer".into(),sender_avatar_id:"boy_beanie".into(),sender_custom_avatar_url:None,sender_animated_avatar_url:None,ping:WireInstantPing{id:"ping-0".into(),content:"replayed".into(),created_at_ms:0,reply_to_id:None,reply_to_message:None}}});
    assert_eq!(svc.get_snapshot().instant_pings.len(),1000);
    assert_eq!(svc.inner.lock().unwrap().persisted.pending_popups.len(),queued);
    assert!(svc.get_snapshot().history.len()<=MAX_HISTORY_ITEMS);
}

fn receive_peer_pings(svc: &DearPingService, count: usize) {
    let mut snapshot = wire();
    snapshot.recent_pings = (0..count).map(|i| WireInstantPing {
        id: format!("peer-{i}"), content: format!("Message {i}"), created_at_ms: i as i64,
        reply_to_id: None, reply_to_message: None,
    }).collect();
    svc.handle_sync_inbound(SyncInbound::StateSnapshot {
        room_id: room("test-default-room"), contact_id: "partner-default".into(), snapshot,
    });
}

#[test]
fn unpairing_prevents_snoozed_messages_from_reappearing_after_restart() {
    let svc = service();
    receive_peer_pings(&svc, 1);
    svc.snooze_popup(Some(1)).unwrap();
    svc.delete_contact("partner-default").unwrap();
    let mut state = svc.store.load().unwrap();
    // A previous build left this local deadline and the receipt on disk.
    // Restart after the deadline, then let another delivery reconcile receipts.
    let elapsed = Utc::now().timestamp_millis() - 1000;
    state.instant_pings[0].snoozed_until_ms = Some(elapsed);
    state.notification_receipts[0].snoozed_until_ms = Some(elapsed);
    let restarted = DearPingService::new(Arc::new(MemoryStore(Mutex::new(state))), Arc::new(NoopSyncTransport)).unwrap();
    restarted.tick_scheduler();
    assert!(restarted.get_active_popup().is_none());
    restarted.send_instant_ping(SendInstantPingInput {
        content: "Still usable".into(), target_contact_id: "self".into(), ..Default::default()
    }).unwrap();
    restarted.acknowledge_popup().unwrap();
    restarted.tick_scheduler();
    let snapshot = restarted.get_snapshot();
    assert!(snapshot.active_popup.is_none());
    assert!(snapshot.history.iter().any(|entry| entry.ref_id == "peer-0"));
    let old = snapshot.instant_pings.iter().find(|ping| ping.id == "peer-0").unwrap();
    assert!(old.snoozed_until_ms.is_none() && old.acknowledged_at_ms.is_none());
}

#[test]
fn unpairing_clears_overflow_and_refreshes_an_unrelated_popups_badge() {
    for remote in [false, true] {
        let svc = service();
        svc.send_instant_ping(SendInstantPingInput {
            content: "Keep this open".into(), target_contact_id: "self".into(), ..Default::default()
        }).unwrap();
        receive_peer_pings(&svc, MAX_PENDING_POPUPS + 1);
        assert_eq!(svc.get_active_popup().unwrap().queued_remaining, MAX_PENDING_POPUPS + 1);
        assert_eq!(svc.store.load().unwrap().deferred_overflow_pings.len(), 1);
        if remote {
            svc.handle_sync_inbound(SyncInbound::PairingRevoked { room_id: room("test-default-room") });
        } else {
            svc.delete_contact("partner-default").unwrap();
        }
        let saved = svc.store.load().unwrap();
        assert_eq!(pending_popup_count(&saved), 0);
        let active = svc.get_active_popup().unwrap();
        assert_eq!(active.message, "Keep this open");
        assert_eq!(active.queued_remaining, 0);
        assert_eq!(saved.open_notification.unwrap().queued_remaining, 0);
        svc.acknowledge_popup().unwrap();
        assert!(svc.get_active_popup().is_none());
    }
}

#[test]
fn malicious_contact_cannot_overwrite_local_reminder_with_a_colliding_id() {
    let svc=service();let created=svc.create_reminder(CreateReminderInput{title:"Private reminder".into(),target_contact_id:"self".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).unwrap();
    let id=created.reminders[0].reminder.id.clone();let mut snapshot=wire();
    snapshot.reminders.push(WireReminder{id:id.clone(),title:"Attacker".into(),schedule:ScheduleRule::Daily{times:vec!["00:00".into()]},enabled:true,created_at_ms:0,updated_at_ms:i64::MAX});
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot});
    let state=svc.get_snapshot();let matches:Vec<_>=state.reminders.iter().filter(|r|r.reminder.id==id).collect();
    assert_eq!(matches.len(),1);assert_eq!(matches[0].reminder.title,"Private reminder");
}

#[test]
fn invalid_avatars_and_unknown_contact_packets_do_not_mutate_state() {
    let svc=service(); let before=svc.get_snapshot();
    assert_eq!(svc.update_profile(UpdateProfileInput{display_name:"Changed".into(),avatar_id:"custom".into(),custom_avatar_url:Some("https://example.com/a.svg".into())}).unwrap_err(),"invalid_custom_avatar");
    let mut snapshot=wire();snapshot.sender_custom_avatar_url=Some(format!("data:image/png;base64,{}","A".repeat(512*1024)));
    snapshot.recent_pings.push(WireInstantPing{id:"invalid-avatar".into(),content:"Ignored".into(),created_at_ms:0,reply_to_id:None,reply_to_message:None});
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot});
    let mut snapshot=wire();snapshot.recent_pings.push(WireInstantPing{id:"unknown".into(),content:"Ignored".into(),created_at_ms:0,reply_to_id:None,reply_to_message:None});
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("unknown-room"),contact_id:"unknown-contact".into(),snapshot});
    assert_eq!(svc.get_snapshot().profile.display_name,before.profile.display_name);
    assert!(svc.get_snapshot().instant_pings.is_empty());
}

#[test]
fn extreme_remote_dates_and_legacy_snooze_timestamps_do_not_panic() {
    let svc=service();let mut snapshot=wire();
    snapshot.reminders.push(WireReminder{id:"maximum-date".into(),title:"Future".into(),schedule:ScheduleRule::Once{date:chrono::NaiveDate::MAX.format("%Y-%m-%d").to_string(),time:"23:59".into()},enabled:true,created_at_ms:i64::MIN,updated_at_ms:i64::MAX});
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot});
    assert_eq!(svc.get_snapshot().reminders.len(),1);svc.tick_scheduler();
    let store=Arc::new(MemoryStore(Mutex::new(PersistedState::new_default())));
    let initial=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    initial.send_instant_ping(SendInstantPingInput{content:"Legacy snooze".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    store.0.lock().unwrap().instant_pings[0].snoozed_until_ms=Some(i64::MIN);
    let restarted=DearPingService::new(store,Arc::new(NoopSyncTransport)).unwrap();
    assert_eq!(restarted.get_snapshot().instant_pings.len(),1);
}

#[test]
fn failed_live_event_save_keeps_notifications_and_receipts_retryable() {
    use std::sync::atomic::Ordering;
    let store=failing_store();let tx=Arc::new(RecordingTransport::default());
    store.value.0.lock().unwrap().contacts.iter_mut().find(|c|c.id=="partner-default").unwrap().pairing_secret="test-default-room".into();
    let svc=DearPingService::new(store.clone(),tx.clone()).unwrap();
    let out=svc.send_instant_ping(SendInstantPingInput{content:"Outgoing".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap().instant_pings[0].id.clone();
    let incoming=WireLiveEvent::InstantPing{sender_user_id:None,sender_device_id:"peer".into(),sender_name:"Peer".into(),sender_avatar_id:"boy_beanie".into(),sender_custom_avatar_url:None,sender_animated_avatar_url:None,
        ping:WireInstantPing{id:"retryable-incoming".into(),content:"Retry after storage recovers".into(),created_at_ms:Utc::now().timestamp_millis(),reply_to_id:None,reply_to_message:None}};
    let before=serde_json::to_value(svc.get_snapshot()).unwrap();
    tx.states.lock().unwrap().clear();let mut events=svc.subscribe();store.fail.store(true,Ordering::SeqCst);
    for event in [incoming.clone(),ack(&out)] {
        svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event});
        assert_eq!(serde_json::to_value(svc.get_snapshot()).unwrap(),before);
    }
    assert!(events.try_recv().is_err());assert!(tx.states.lock().unwrap().is_empty());
    assert!(store.load().unwrap().notification_receipts.is_empty());
    store.fail.store(false,Ordering::SeqCst);
    for event in [incoming,ack(&out)] {svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event});}
    let saved=store.load().unwrap();
    assert_eq!(saved.instant_pings.iter().filter(|p|p.id=="retryable-incoming").count(),1);
    assert!(saved.instant_pings.iter().find(|p|p.id==out).unwrap().acknowledged_at_ms.is_some());
    assert_eq!(svc.get_active_popup().unwrap().id,"retryable-incoming");
}

#[test]
fn failed_scheduler_save_does_not_consume_a_due_reminder_or_emit_its_notice() {
    use std::sync::atomic::Ordering;
    let store=failing_store();let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    let target = Local::now() + chrono::Duration::days(1);
    svc.create_reminder(CreateReminderInput{title:"Retryable once reminder".into(),target_contact_id:"self".into(),schedule:ScheduleRule::Once{date:target.format("%Y-%m-%d").to_string(),time:"00:00".into()}}).unwrap();
    let mut saved = store.load().unwrap();
    saved.reminders[0].schedule = ScheduleRule::Once { date: "2000-01-01".into(), time: "00:00".into() };
    store.save(&saved).unwrap();
    drop(svc);
    let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    let before=serde_json::to_value(svc.get_snapshot()).unwrap();let mut events=svc.subscribe();store.fail.store(true,Ordering::SeqCst);
    svc.tick_scheduler();assert_eq!(serde_json::to_value(svc.get_snapshot()).unwrap(),before);assert!(events.try_recv().is_err());
    assert!(store.load().unwrap().reminders[0].last_fired_slot.is_none());
    store.fail.store(false,Ordering::SeqCst);svc.tick_scheduler();
    assert_eq!(svc.get_active_popup().unwrap().message,"Retryable once reminder");
    let saved=store.load().unwrap();assert!(!saved.reminders[0].enabled);assert_eq!(saved.reminders[0].last_fired_slot.as_deref(),Some("2000-01-01 00:00"));
    let delivered=saved.history.iter().filter(|h|h.status==HistoryStatus::Delivered).count();svc.tick_scheduler();
    assert_eq!(store.load().unwrap().history.iter().filter(|h|h.status==HistoryStatus::Delivered).count(),delivered);
}

#[test]
fn failed_screen_share_resume_keeps_the_popup_queued_and_retryable_without_emitting() {
    use std::sync::atomic::Ordering;
    let store = failing_store();
    let svc = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    svc.send_instant_ping(SendInstantPingInput { content: "Resume only after durable save".into(), target_contact_id: "self".into(), ..Default::default() }).unwrap();
    let id = svc.get_active_popup().unwrap().id;
    svc.set_runtime_suppressed(true);
    svc.requeue_active_popup();
    let mut events = svc.subscribe();
    store.fail.store(true, Ordering::SeqCst);
    svc.set_runtime_suppressed(false);
    assert!(svc.get_active_popup().is_none());
    assert_eq!(svc.inner.lock().unwrap().persisted.pending_popups[0].id, id);
    assert!(events.try_recv().is_err());
    assert!(store.load().unwrap().open_notification.is_none());

    store.fail.store(false, Ordering::SeqCst);
    svc.set_runtime_suppressed(false);
    assert_eq!(svc.get_active_popup().unwrap().id, id);
    assert_eq!(store.load().unwrap().open_notification.unwrap().id, id);
    let mut delivered = 0;
    while let Ok(event) = events.try_recv() { if matches!(event, ServiceEvent::PopupTriggered(_)) { delivered += 1; } }
    assert_eq!(delivered, 1);
    assert!(svc.get_snapshot().instant_pings[0].acknowledged_at_ms.is_none());
}

#[test]
fn failed_privacy_deferral_keeps_the_unread_popup_hidden_and_recoverable() {
    use std::sync::atomic::Ordering;
    let store = failing_store();
    let svc = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    svc.send_instant_ping(SendInstantPingInput { content: "Private".into(), target_contact_id: "self".into(), ..Default::default() }).unwrap();
    let id = svc.get_active_popup().unwrap().id;
    store.fail.store(true, Ordering::SeqCst);
    let mut events = svc.subscribe();
    svc.set_runtime_suppressed(true);
    svc.requeue_active_popup();
    assert!(svc.get_active_popup().is_none());
    assert_eq!(store.load().unwrap().open_notification.unwrap().id, id);
    svc.set_runtime_suppressed(false);
    assert!(svc.get_active_popup().is_none());
    while let Ok(event) = events.try_recv() { assert!(!matches!(event, ServiceEvent::PopupTriggered(_))); }

    store.fail.store(false, Ordering::SeqCst);
    svc.set_runtime_suppressed(false);
    assert_eq!(svc.get_active_popup().unwrap().id, id);
    let durable = store.load().unwrap();
    assert!(durable.pending_popups.is_empty());
    assert!(durable.instant_pings[0].acknowledged_at_ms.is_none());
    assert_eq!(durable.open_notification.unwrap().id, id);
}

#[test]
fn deleting_a_visible_reminder_advances_the_queue_only_after_a_durable_write() {
    use std::sync::atomic::Ordering;
    for from_peer in [false, true] {
        let store = failing_store();
        store.value.0.lock().unwrap().contacts.iter_mut().find(|c| c.id == "partner-default").unwrap().pairing_secret = "test-default-room".into();
        let svc = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        let schedule = ScheduleRule::Once { date: "2000-01-01".into(), time: "00:00".into() };
        let inbound = |snapshot| SyncInbound::StateSnapshot { room_id: room("test-default-room"), contact_id: "partner-default".into(), snapshot };
        let id = if from_peer {
            let mut snapshot = wire();
            snapshot.reminders.push(WireReminder { id: "peer-reminder".into(), title: "Due".into(), schedule,
                enabled: true, created_at_ms: 1, updated_at_ms: 1 });
            svc.handle_sync_inbound(inbound(snapshot));
            "peer-reminder".to_string()
        } else {
            let target = Local::now();
            let schedule = ScheduleRule::Once { date: target.format("%Y-%m-%d").to_string(), time: target.format("%H:%M").to_string() };
            svc.create_reminder(CreateReminderInput { title: "Due".into(), target_contact_id: "self".into(), schedule }).unwrap()
                .reminders[0].reminder.id.clone()
        };
        svc.tick_scheduler();
        assert_eq!(svc.get_active_popup().unwrap().id, id);
        svc.send_instant_ping(SendInstantPingInput { content: "Next unread message".into(), target_contact_id: "self".into(), ..Default::default() }).unwrap();
        let remove = || {
            if from_peer {
                let mut snapshot = wire();
                snapshot.deleted_reminders.insert(id.clone(), device_sync::RecordVersion { counter: 2, device_id: "peer".into() });
                svc.handle_sync_inbound(inbound(snapshot));
            } else {
                let result = svc.delete_reminder(&id);
                assert_eq!(result.is_err(), store.fail.load(Ordering::SeqCst));
            }
        };
        let mut events = svc.subscribe();
        store.fail.store(true, Ordering::SeqCst);
        remove();
        assert!(events.try_recv().is_err());
        assert_eq!(svc.get_active_popup().unwrap().id, id);
        store.fail.store(false, Ordering::SeqCst);
        remove();
        assert_eq!(svc.get_active_popup().unwrap().message, "Next unread message");
        let saved = store.load().unwrap();
        assert!(saved.reminders.is_empty());
        assert!(saved.pending_popups.is_empty());
        assert_eq!(saved.open_notification.unwrap().message, "Next unread message");
        assert!(saved.instant_pings[0].acknowledged_at_ms.is_none());
    }
}

#[test]
fn failed_compact_handoff_rolls_back_the_arrival_marker_queue_and_visible_message() {
    use std::sync::atomic::Ordering;
    let store = failing_store(); let svc = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    for content in ["A", "B"] { svc.send_instant_ping(SendInstantPingInput { content: content.into(), target_contact_id: "self".into(), ..Default::default() }).unwrap(); }
    let a = svc.get_active_popup().unwrap();
    let expected = || crate::domain::NotificationRef { id: a.id.clone(), occurrence_key: a.occurrence_key.clone() };
    let before = serde_json::to_value(svc.get_snapshot()).unwrap(); let mut events = svc.subscribe();
    store.fail.store(true, Ordering::SeqCst);
    assert!(svc.present_next_pending_popup(expected()).is_err());
    assert_eq!(serde_json::to_value(svc.get_snapshot()).unwrap(), before);
    assert!(events.try_recv().is_err());
    store.fail.store(false, Ordering::SeqCst);
    assert!(svc.present_next_pending_popup(expected()).unwrap());
    assert_eq!(svc.get_active_popup().unwrap().message, "B");
    assert!(svc.get_snapshot().instant_pings.iter().all(|p| p.acknowledged_at_ms.is_none()));
}

#[test]
fn snooze_wire_preserves_the_actual_choice_and_receipt_titles_support_old_peers() {
    let mut state=PersistedState::new_default();state.contacts.iter_mut().find(|c|c.id=="partner-default").unwrap().pairing_secret="test-default-room".into();
    let tx=Arc::new(RecordingTransport::default());let svc=DearPingService::new(Arc::new(MemoryStore(Mutex::new(state))),tx.clone()).unwrap();
    svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event:WireLiveEvent::InstantPing{
        sender_user_id:None,sender_device_id:"peer".into(),sender_name:"Peer".into(),sender_avatar_id:"boy_beanie".into(),sender_custom_avatar_url:None,sender_animated_avatar_url:None,
        ping:WireInstantPing{id:"snoozed-incoming".into(),content:"Incoming".into(),created_at_ms:Utc::now().timestamp_millis(),reply_to_id:None,reply_to_message:None}}});
    svc.snooze_popup(Some(5)).unwrap();
    assert!(matches!(tx.live.lock().unwrap().last(),Some(WireLiveEvent::Snooze{snooze_minutes:Some(5),..})));
    for (minutes,until,expected) in [(Some(5),Utc::now().timestamp_millis()-60_000,5),(None,Utc::now().timestamp_millis()+7*60_000,7),(Some(999),i64::MAX,120)] {
        let id=svc.send_instant_ping(SendInstantPingInput{content:"Outgoing".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap().instant_pings[0].id.clone();
        let event=WireLiveEvent::Snooze{sender_user_id:None,ref_id:id.clone(),source_kind:Some(PopupSourceKind::InstantPing),occurrence_key:None,responder_name:"Peer".into(),snoozed_until_ms:until,snooze_minutes:minutes};
        let json=serde_json::to_value(&event).unwrap();
        if minutes.is_none(){assert!(json.get("snooze_minutes").is_none());}
        let event:WireLiveEvent=serde_json::from_value(json).unwrap();
        svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event});
        let snapshot=svc.get_snapshot();let receipt=snapshot.history.iter().find(|h|h.ref_id==id&&h.status==HistoryStatus::Snoozed).unwrap();
        // Receipts name the responder by my remark for the contact ("TA"), not the wire name.
        assert_eq!(receipt.title,format!("TA 选择了稍后 {expected} 分钟"));
        if until==i64::MAX{assert_eq!(receipt.detail,"将于 120 分钟后 再次提醒");}
    }
}

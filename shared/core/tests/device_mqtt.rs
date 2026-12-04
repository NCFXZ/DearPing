#[path="../examples/support/mqtt_broker.rs"] mod mqtt_broker;
#[path="../examples/support/lab_device.rs"] mod lab_device;
use dearping_core::{
    crypto::{decrypt_payload, EncryptedEnvelope},
    device_sync::{device_room, DeviceValue, DeviceWireSnapshot, ReceiptStatus},
    domain::*,
    service::ServiceEvent,
    storage::{JsonFileStore, StateStore},
    sync::RoomSubscription,
};
use std::time::Duration;
async fn wait(condition: impl FnMut() -> bool) {
    wait_for("MQTT device synchronization", Duration::from_secs(5), condition).await;
}

async fn wait_for(label: &str, timeout: Duration, mut condition: impl FnMut() -> bool) {
    let start = tokio::time::Instant::now();
    loop {
        if condition() { return; }
        assert!(start.elapsed() < timeout, "timed out waiting for {label}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn has_retained_acknowledgment(broker: &mqtt_broker::Broker, room: &RoomSubscription, device_id: &str, ref_id: &str) -> bool {
    let topic = format!("dearping/v1/{}/devices/{device_id}", room.room_id);
    broker.retained_payload(&topic)
        .and_then(|raw| serde_json::from_slice::<EncryptedEnvelope>(&raw).ok())
        .and_then(|envelope| decrypt_payload(&room.enc_key, topic.as_bytes(), &envelope).ok())
        .and_then(|plain| serde_json::from_slice::<DeviceWireSnapshot>(&plain).ok())
        .is_some_and(|snapshot| snapshot.records.iter().any(|record| matches!(&record.value,
            Some(DeviceValue::Receipt(receipt)) if receipt.ref_id == ref_id && receipt.status == ReceiptStatus::Acknowledged)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeated_large_gif_records_fit_one_device_snapshot_and_preserve_avatars() {
    use base64::{engine::general_purpose::STANDARD, Engine};

    let broker = mqtt_broker::Broker::start(0).unwrap();
    let dir = std::env::temp_dir().join(format!("dearping-gif-mqtt-test-{}", uuid::Uuid::new_v4()));
    let store = JsonFileStore::new(dir.join("gif-source.json"));
    // Legal GIF comment sub-blocks give this tiny raster a near-limit upload size.
    let mut image = STANDARD.decode("R0lGODdhAQABAIAAAAAAAP///ywAAAAAAQABAAACAkQBADs=").unwrap();
    assert_eq!(image.pop(), Some(0x3b));
    image.extend([0x21, 0xfe]);
    for _ in 0..1518 {
        image.push(255);
        image.extend([b'g'; 255]);
    }
    image.extend([0, 0x3b]);
    let gif = format!("data:image/gif;base64,{}", STANDARD.encode(image));
    let mut state = PersistedState::new_default();
    state.profile.custom_avatar_url = Some(gif.clone());
    for index in 0..15 {
        state.instant_pings.push(InstantPing {
            id: format!("history-{index}"), content: format!("History {index}"),
            sender_device_id: state.profile.device_id.clone(), sender_name: state.profile.display_name.clone(),
            sender_avatar_id: state.profile.avatar_id.clone(), sender_custom_avatar_url: Some(gif.clone()),
            target_contact_id: "partner-default".into(), target_name: "Contact".into(),
            direction: MessageDirection::Outgoing, created_at_ms: index,
            acknowledged_at_ms: None, snoozed_until_ms: None,
            reply_to_id: None, reply_to_message: None,
        });
    }
    assert!(gif.len() * (state.instant_pings.len() + 1) * 4 / 3 > 8 * 1024 * 1024);
    store.save(&state).unwrap();
    let mut a = lab_device::LabDevice::new(&dir.join("gif-source.json"), broker.port, "GIF source");
    let mut b = lab_device::LabDevice::new(&dir.join("gif-receiver.json"), broker.port, "GIF receiver");
    let code = a.service.create_my_device_code("GIF source".into()).unwrap();
    b.service.join_my_devices(code, "GIF receiver".into()).unwrap();
    // Debug builds repeatedly process multi-megabyte local state during this handshake.
    let gif_timeout = Duration::from_secs(30);
    wait_for("the initial GIF snapshot and device preflight", gif_timeout, || {
        let incoming = b.service.get_snapshot();
        incoming.device_sync.ready && incoming.profile.custom_avatar_url.as_ref() == Some(&gif)
            && incoming.instant_pings.len() == 15
            && incoming.instant_pings.iter().all(|ping| ping.sender_custom_avatar_url.as_ref() == Some(&gif))
    }).await;
    a.service.send_instant_ping(SendInstantPingInput { content: "GIF on another device".into(), target_contact_id: "self".into(), ..Default::default() }).unwrap();
    wait_for("the new GIF popup", gif_timeout, || {
        b.service.get_active_popup().is_some_and(|popup| popup.custom_avatar_url.as_ref() == Some(&gif))
    }).await;
    b.service.acknowledge_popup().unwrap();
    wait_for("the GIF popup receipt", gif_timeout, || a.service.get_active_popup().is_none()).await;
    a.shutdown().await;
    b.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn real_mqtt_pair_read_and_offline_reconnect_do_not_replay_read_messages(){
    let broker=mqtt_broker::Broker::start(0).unwrap();
    let dir=std::env::temp_dir().join(format!("dearping-mqtt-test-{}",uuid::Uuid::new_v4()));
    let a=lab_device::LabDevice::new(&dir.join("a.json"),broker.port,"电脑 A");
    let b=lab_device::LabDevice::new(&dir.join("b.json"),broker.port,"电脑 B");
    let code=a.service.create_my_device_code("电脑 A".into()).unwrap();
    b.service.join_my_devices(code,"电脑 B".into()).unwrap();
    wait(||a.service.get_snapshot().device_sync.devices.len()==2 && a.service.get_snapshot().device_sync.ready && b.service.get_snapshot().device_sync.ready).await;
    a.service.send_instant_ping(SendInstantPingInput{content:"两台都在线".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    wait(||b.service.get_active_popup().is_some()).await;
    a.service.acknowledge_popup().unwrap();
    wait(||b.service.get_active_popup().is_none() && b.service.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some()).await;
    b.transport.set_online(false);
    wait(||!b.service.get_snapshot().device_sync.ready).await;
    a.service.send_instant_ping(SendInstantPingInput{content:"B 离线时已读".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    a.service.acknowledge_popup().unwrap();
    // The API commits locally and queues a publication; another client's
    // subscription cannot order writes still pending on A's connection.
    // Verify the test's already-read retained-state premise at the broker.
    let saved=JsonFileStore::new(dir.join("a.json")).load().unwrap();
    let room=device_room(&saved).unwrap();
    let read_id=a.service.get_snapshot().instant_pings.iter().find(|p|p.content=="B 离线时已读").unwrap().id.clone();
    wait(|| has_retained_acknowledgment(&broker, &room, &saved.profile.device_id, &read_id)).await;
    let mut events=b.service.subscribe();
    b.transport.set_online(true);
    wait(||b.service.get_snapshot().device_sync.ready && b.service.get_snapshot().instant_pings.len()==2).await;
    b.service.tick_scheduler();
    assert!(b.service.get_active_popup().is_none());
    assert!(b.service.get_snapshot().instant_pings.iter().all(|p|p.acknowledged_at_ms.is_some()));
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)),"a read message flashed before the receipt barrier");}
    // Unread work is still delivered after the same reconnect path.
    b.transport.set_online(false);wait(||!b.service.get_snapshot().device_sync.ready).await;
    a.service.send_instant_ping(SendInstantPingInput{content:"确实未读".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    b.transport.set_online(true);wait(||b.service.get_active_popup().is_some()).await;
    assert_eq!(b.service.get_active_popup().unwrap().message,"确实未读");
    b.service.acknowledge_popup().unwrap();wait(||a.service.get_active_popup().is_none()).await;
    let _=std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn incoming_contact_message_and_receipt_survive_both_other_computers_offline(){
    let broker=mqtt_broker::Broker::start(0).unwrap();
    let dir=std::env::temp_dir().join(format!("dearping-contact-mqtt-test-{}",uuid::Uuid::new_v4()));
    let a=lab_device::LabDevice::new(&dir.join("a.json"),broker.port,"接收 A");
    let b=lab_device::LabDevice::new(&dir.join("b.json"),broker.port,"接收 B");
    let c=lab_device::LabDevice::new(&dir.join("c.json"),broker.port,"发送方");
    let pair=|name:&str|UpsertContactInput{id:Some("partner-default".into()),name:name.into(),relation:RelationKind::Partner,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:"DP-LOCAL-TRANSPORT-TEST".into()};
    a.service.upsert_contact(pair("发送方")).unwrap();c.service.upsert_contact(pair("接收方")).unwrap();
    let code=a.service.create_my_device_code("接收 A".into()).unwrap();b.service.join_my_devices(code,"接收 B".into()).unwrap();
    wait(||a.service.get_snapshot().device_sync.devices.len()==2&&a.service.get_snapshot().device_sync.ready&&b.service.get_snapshot().device_sync.ready&&c.service.get_snapshot().sync_status.state==SyncConnectionState::Connected).await;
    // Same-user computers must not interpret their own outgoing contact traffic as incoming.
    a.service.send_instant_ping(SendInstantPingInput{content:"A 发给联系人".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    wait(||c.service.get_active_popup().is_some()&&b.service.get_snapshot().instant_pings.iter().any(|p|p.content=="A 发给联系人")).await;
    assert!(b.service.get_active_popup().is_none());
    assert_eq!(b.service.get_snapshot().instant_pings[0].direction,MessageDirection::Outgoing);
    c.service.acknowledge_popup().unwrap();
    wait(||a.service.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some()).await;
    c.service.send_instant_ping(SendInstantPingInput{content:"来自真实联系人通道".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    wait(||a.service.get_active_popup().is_some()&&b.service.get_active_popup().is_some()).await;
    let read_id = a.service.get_active_popup().unwrap().id;
    b.transport.set_online(false);c.transport.set_online(false);
    wait(||!b.service.get_snapshot().device_sync.ready&&c.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    a.service.acknowledge_popup().unwrap();
    // B's barrier can only see receipts A has published to the broker already.
    let saved = JsonFileStore::new(dir.join("a.json")).load().unwrap();
    let room = device_room(&saved).unwrap();
    wait_for("the retained acknowledgment of the contact message", Duration::from_secs(5), || {
        has_retained_acknowledgment(&broker, &room, &saved.profile.device_id, &read_id)
    }).await;
    let mut events=b.service.subscribe();b.transport.set_online(true);c.transport.set_online(true);
    let acknowledged = |device: &lab_device::LabDevice| device.service.get_snapshot().instant_pings.iter()
        .any(|ping| ping.id == read_id && ping.acknowledged_at_ms.is_some());
    wait(|| b.service.get_snapshot().device_sync.ready && acknowledged(&c)).await;
    assert!(b.service.get_active_popup().is_none());
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)), "a read contact message flashed before the receipt barrier");}
    assert!(acknowledged(&b));
    let _=std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_contact_recovers_retained_pages_with_sender_offline() {
    use dearping_core::{crypto::derive_room_keys, sync::WireStateSnapshot};
    use std::collections::BTreeSet;
    let broker = mqtt_broker::Broker::start(0).unwrap();
    let dir = std::env::temp_dir().join(format!("dearping-backlog-pages-{}", uuid::Uuid::new_v4()));
    let sender_path = dir.join("sender.json");
    let mut sender = lab_device::LabDevice::new(&sender_path, broker.port, "Sender");
    let mut recipient = lab_device::LabDevice::new(&dir.join("recipient.json"), broker.port, "Recipient");
    let secret = "DP-MQTT-RETAINED-PAGING";
    for device in [&sender, &recipient] {
        device.service.upsert_contact(UpsertContactInput {
            id: Some("partner-default".into()), name: "Peer".into(), relation: RelationKind::Partner,
            avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: secret.into(),
        }).unwrap();
    }
    recipient.transport.set_online(false);
    wait(|| recipient.service.get_snapshot().sync_status.state == SyncConnectionState::Disabled).await;

    let contents: BTreeSet<_> = (0..55).map(|index| format!("Buffered {index:02}")).collect();
    for content in &contents {
        sender.service.send_quick_ping(SendInstantPingInput {
            content: content.clone(), target_contact_id: "partner-default".into(), ..Default::default()
        }).unwrap();
    }
    let room = derive_room_keys(secret).unwrap();
    let sender_id = sender.service.get_snapshot().profile.device_id;
    let state_topic = format!("dearping/v1/{}/state/{sender_id}", room.room_id);
    let page_topic = format!("dearping/v1/{}/backlog/{sender_id}.0", room.room_id);
    let retained = |topic: &str| broker.retained_payload(topic)
        .and_then(|raw| serde_json::from_slice::<EncryptedEnvelope>(&raw).ok())
        .and_then(|envelope| decrypt_payload(&room.enc_key, topic.as_bytes(), &envelope).ok())
        .and_then(|plain| serde_json::from_slice::<WireStateSnapshot>(&plain).ok());
    wait(|| retained(&state_topic).is_some_and(|state| state.recent_pings.len() == 30)
        && retained(&page_topic).is_some_and(|page| page.recent_pings.len() == 25)).await;
    sender.shutdown().await;
    drop(sender);

    recipient.transport.set_online(true);
    wait(|| recipient.service.get_snapshot().instant_pings.len() == contents.len()).await;
    let mut delivered = BTreeSet::new();
    while let Some(popup) = recipient.service.get_active_popup() {
        assert!(delivered.insert(popup.message));
        recipient.service.acknowledge_popup().unwrap();
    }
    assert_eq!(delivered, contents);

    let mut sender = lab_device::LabDevice::new(&sender_path, broker.port, "Sender");
    wait(|| sender.service.get_snapshot().instant_pings.iter().all(|ping| ping.acknowledged_at_ms.is_some())
        && broker.retained_payload(&page_topic).is_none()).await;
    assert!(recipient.service.get_active_popup().is_none());
    recipient.shutdown().await;
    sender.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn either_joined_computer_can_cold_start_after_its_peer_disconnects_during_preflight() {
    use dearping_core::{crypto::derive_room_keys, sync::WireStateSnapshot};

    let broker = mqtt_broker::Broker::start(0).unwrap();
    let dir = std::env::temp_dir().join(format!("dearping-cold-restart-{}", uuid::Uuid::new_v4()));
    let a_path = dir.join("a.json");
    let b_path = dir.join("b.json");
    let mut a = lab_device::LabDevice::new(&a_path, broker.port, "A");
    let mut b = lab_device::LabDevice::new(&b_path, broker.port, "B");
    let mut contact = lab_device::LabDevice::new(&dir.join("contact.json"), broker.port, "Contact");
    let pair = |name: &str| UpsertContactInput {
        id: Some("partner-default".into()), name: name.into(), relation: RelationKind::Partner, avatar_id: "girl_warm".into(),
        custom_avatar_url: None, pairing_secret: "DP-COLD-RESTART-PAIR".into(),
    };
    a.service.upsert_contact(pair("Contact")).unwrap();
    contact.service.upsert_contact(pair("A and B")).unwrap();
    let code = a.service.create_my_device_code("A".into()).unwrap();
    b.service.join_my_devices(code, "B".into()).unwrap();
    wait(|| a.service.get_snapshot().device_sync.devices.len() == 2 && a.service.get_snapshot().device_sync.ready && b.service.get_snapshot().device_sync.ready).await;

    let ping = |body: &str| SendInstantPingInput { content: body.into(), target_contact_id: "partner-default".into(), ..Default::default() };
    let outgoing = a.service.send_instant_ping(ping("Acknowledged by the contact while A is off")).unwrap().instant_pings[0].id.clone();
    wait(|| contact.service.get_active_popup().is_some() && b.service.get_snapshot().instant_pings.iter().any(|ping| ping.id == outgoing)).await;
    contact.service.send_instant_ping(ping("Read on B while A is off")).unwrap();
    wait(|| a.service.get_active_popup().is_some() && b.service.get_active_popup().is_some()).await;
    let read_id = b.service.get_active_popup().unwrap().id;
    a.transport.set_online(false);
    wait(|| a.service.get_snapshot().sync_status.state == SyncConnectionState::Disabled).await;
    a.service.send_instant_ping(ping("Persisted while A is offline")).unwrap();
    a.shutdown().await;
    drop(a);

    contact.service.acknowledge_popup().unwrap();
    wait(|| b.service.get_snapshot().instant_pings.iter().any(|ping| ping.id == outgoing && ping.acknowledged_at_ms.is_some())).await;
    assert!(contact.service.get_active_popup().is_none());
    b.service.acknowledge_popup().unwrap();
    let saved = JsonFileStore::new(&b_path).load().unwrap();
    let room = device_room(&saved).unwrap();
    let data_topic = format!("dearping/v1/{}/devices/{}", room.room_id, saved.profile.device_id);
    let control_topic = format!("dearping/v1/{}/device-control/{}", room.room_id, saved.profile.device_id);
    let has_retained_receipt = || has_retained_acknowledgment(&broker, &room, &saved.profile.device_id, &read_id);
    wait(has_retained_receipt).await;
    b.shutdown().await;
    drop(b);

    // Stop B immediately after its reconnect hello. Both topic names let this
    // trip at the same point with either version of the transport.
    broker.disconnect_on_next_publish(data_topic.clone());
    broker.disconnect_on_next_publish(control_topic.clone());
    let mut interrupted_b = lab_device::LabDevice::new(&b_path, broker.port, "B");
    wait(|| interrupted_b.service.get_snapshot().sync_status.state == SyncConnectionState::Error).await;
    interrupted_b.shutdown().await;
    drop(interrupted_b);
    broker.cancel_disconnect_on_publish(&data_topic);
    broker.cancel_disconnect_on_publish(&control_topic);

    let mut a = lab_device::LabDevice::new(&a_path, broker.port, "A");
    let mut a_events = a.service.subscribe();
    wait_for("A to resume with B still off", Duration::from_secs(5), || a.service.get_snapshot().device_sync.ready).await;
    assert!(has_retained_receipt());
    assert!(a.service.get_snapshot().instant_pings.iter().any(|ping| ping.id == read_id && ping.acknowledged_at_ms.is_some()));
    assert!(a.service.get_active_popup().is_none());
    while let Ok(event) = a_events.try_recv() { assert!(!matches!(event, ServiceEvent::PopupTriggered(_))); }
    wait(|| contact.service.get_active_popup().is_some_and(|popup| popup.message == "Persisted while A is offline")).await;
    let peer_room = derive_room_keys("DP-COLD-RESTART-PAIR").unwrap();
    let contact_topic = format!("dearping/v1/{}/state/{}", peer_room.room_id, a.service.get_snapshot().profile.device_id);
    let current: WireStateSnapshot = broker.retained_payload(&contact_topic)
        .and_then(|raw| serde_json::from_slice::<EncryptedEnvelope>(&raw).ok())
        .and_then(|envelope| decrypt_payload(&peer_room.enc_key, contact_topic.as_bytes(), &envelope).ok())
        .and_then(|plain| serde_json::from_slice(&plain).ok()).unwrap();
    assert!(current.recent_pings.iter().all(|ping| ping.id != outgoing));
    contact.service.acknowledge_popup().unwrap();
    contact.service.send_instant_ping(ping("A receives alone")).unwrap();
    wait(|| a.service.get_active_popup().is_some_and(|popup| popup.message == "A receives alone")).await;
    a.service.acknowledge_popup().unwrap();
    wait(|| contact.service.get_snapshot().instant_pings.iter().any(|ping| ping.content == "A receives alone" && ping.acknowledged_at_ms.is_some())).await;
    a.shutdown().await;
    drop(a);

    broker.resume_device(&saved.profile.device_id);
    let mut b = lab_device::LabDevice::new(&b_path, broker.port, "B");
    wait(|| b.service.get_snapshot().device_sync.ready).await;
    b.service.send_quick_ping(ping("B sends alone")).unwrap();
    wait(|| contact.service.get_active_popup().is_some_and(|popup| popup.message == "B sends alone")).await;
    contact.service.acknowledge_popup().unwrap();
    contact.service.send_instant_ping(ping("B receives alone")).unwrap();
    wait(|| b.service.get_active_popup().is_some_and(|popup| popup.message == "B receives alone")).await;

    b.shutdown().await;
    contact.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn offline_removed_device_neither_receives_nor_publishes_messages_on_reconnect(){
    let broker=mqtt_broker::Broker::start(0).unwrap();
    let dir=std::env::temp_dir().join(format!("dearping-remove-mqtt-test-{}",uuid::Uuid::new_v4()));
    let a=lab_device::LabDevice::new(&dir.join("a.json"),broker.port,"保留 A");
    let mut b=lab_device::LabDevice::new(&dir.join("b.json"),broker.port,"旧电脑 B");
    let c=lab_device::LabDevice::new(&dir.join("c.json"),broker.port,"联系人");
    let contact=|name:&str|UpsertContactInput{id:Some("partner-default".into()),name:name.into(),relation:RelationKind::Partner,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:"DP-LOCAL-REMOVE-TEST".into()};
    a.service.upsert_contact(contact("联系人")).unwrap();c.service.upsert_contact(contact("接收方")).unwrap();
    let code=a.service.create_my_device_code("保留 A".into()).unwrap();b.service.join_my_devices(code,"旧电脑 B".into()).unwrap();
    wait(||a.service.get_snapshot().device_sync.ready&&b.service.get_snapshot().device_sync.ready&&a.service.get_snapshot().device_sync.devices.len()==2).await;
    a.service.send_instant_ping(SendInstantPingInput{content:"移除前保留记录".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    wait(||b.service.get_active_popup().is_some()).await;
    let old_count=b.service.get_snapshot().instant_pings.len();let old_reminders=b.service.get_snapshot().reminders.len();
    b.transport.set_online(false);wait(||!b.service.get_snapshot().device_sync.ready).await;
    a.service.remove_my_device(b.service.get_snapshot().profile.device_id).unwrap();
    // A former device with an old local outbox must not publish it before membership preflight.
    b.service.send_instant_ping(SendInstantPingInput{content:"旧电脑离线待发，不应送达".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    let after_local_outbox=b.service.get_snapshot().instant_pings.len();
    c.service.send_instant_ping(SendInstantPingInput{content:"移除后的联系人消息".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    c.service.create_reminder(CreateReminderInput{title:"移除后的新提醒".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["23:59".into()]}}).unwrap();
    wait(||a.service.get_snapshot().instant_pings.len()>old_count&&a.service.get_snapshot().reminders.len()>old_reminders).await;
    let mut events=b.service.subscribe();b.transport.set_online(true);
    wait(||b.service.get_snapshot().device_sync.removed&&b.service.get_snapshot().sync_status.state==SyncConnectionState::Idle).await;
    b.service.tick_scheduler();
    assert!(b.service.get_active_popup().is_none());
    assert_eq!(b.service.get_snapshot().instant_pings.len(),after_local_outbox);
    assert_eq!(b.service.get_snapshot().reminders.len(),old_reminders);
    assert!(!c.service.get_snapshot().instant_pings.iter().any(|p|p.content=="旧电脑离线待发，不应送达"));
    assert!(!a.service.get_snapshot().instant_pings.iter().any(|p|p.content=="旧电脑离线待发，不应送达"));
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)));}
    b.shutdown().await;
    let restarted=lab_device::LabDevice::new(&dir.join("b.json"),broker.port,"旧电脑 B");
    wait(||restarted.service.get_snapshot().sync_status.state==SyncConnectionState::Idle).await;
    assert!(restarted.service.get_snapshot().device_sync.removed);
    assert!(restarted.service.get_active_popup().is_none());
    let _=std::fs::remove_dir_all(dir);
}

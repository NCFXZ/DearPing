#[path="../examples/support/mqtt_broker.rs"] mod mqtt_broker;
#[path="../examples/support/lab_device.rs"] mod lab_device;
use dearping_core::{domain::*,service::ServiceEvent};
use std::time::Duration;
async fn wait(mut condition:impl FnMut()->bool){
    for _ in 0..250 {if condition(){return;}tokio::time::sleep(Duration::from_millis(20)).await;}
    assert!(condition(),"timed out waiting for MQTT device synchronization");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeated_large_gif_records_fit_one_device_snapshot_and_preserve_avatars() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use dearping_core::storage::{JsonFileStore, StateStore};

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
        });
    }
    assert!(gif.len() * (state.instant_pings.len() + 1) * 4 / 3 > 8 * 1024 * 1024);
    store.save(&state).unwrap();
    let mut a = lab_device::LabDevice::new(&dir.join("gif-source.json"), broker.port, "GIF source");
    let mut b = lab_device::LabDevice::new(&dir.join("gif-receiver.json"), broker.port, "GIF receiver");
    let code = a.service.create_my_device_code("GIF source".into()).unwrap();
    b.service.join_my_devices(code, "GIF receiver".into()).unwrap();
    wait(|| {
        let incoming = b.service.get_snapshot();
        incoming.device_sync.ready && incoming.profile.custom_avatar_url.as_ref() == Some(&gif)
            && incoming.instant_pings.len() == 15
            && incoming.instant_pings.iter().all(|ping| ping.sender_custom_avatar_url.as_ref() == Some(&gif))
    }).await;
    a.service.send_instant_ping(SendInstantPingInput { content: "GIF on another device".into(), target_contact_id: "self".into() }).unwrap();
    wait(|| b.service.get_active_popup().is_some_and(|popup| popup.custom_avatar_url.as_ref() == Some(&gif))).await;
    b.service.acknowledge_popup().unwrap();
    wait(|| a.service.get_active_popup().is_none()).await;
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
    a.service.send_instant_ping(SendInstantPingInput{content:"两台都在线".into(),target_contact_id:"self".into()}).unwrap();
    wait(||b.service.get_active_popup().is_some()).await;
    a.service.acknowledge_popup().unwrap();
    wait(||b.service.get_active_popup().is_none() && b.service.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some()).await;
    b.transport.set_online(false);
    wait(||!b.service.get_snapshot().device_sync.ready).await;
    a.service.send_instant_ping(SendInstantPingInput{content:"B 离线时已读".into(),target_contact_id:"self".into()}).unwrap();
    a.service.acknowledge_popup().unwrap();
    // The API commits locally and queues a publication; another client's
    // subscription cannot order writes still pending on A's connection.
    // Verify the test's already-read retained-state premise at the broker.
    use dearping_core::{crypto::{decrypt_payload, EncryptedEnvelope}, device_sync::{DeviceValue, DeviceWireSnapshot, ReceiptStatus}, storage::{JsonFileStore, StateStore}};
    let saved=JsonFileStore::new(dir.join("a.json")).load().unwrap();
    let room=dearping_core::device_sync::device_room(&saved).unwrap();
    let topic=format!("dearping/v1/{}/devices/{}",room.room_id,saved.profile.device_id);
    let read_id=a.service.get_snapshot().instant_pings.iter().find(|p|p.content=="B 离线时已读").unwrap().id.clone();
    wait(||broker.retained_payload(&topic)
        .and_then(|raw|serde_json::from_slice::<EncryptedEnvelope>(&raw).ok())
        .and_then(|envelope|decrypt_payload(&room.enc_key,topic.as_bytes(),&envelope).ok())
        .and_then(|plain|serde_json::from_slice::<DeviceWireSnapshot>(&plain).ok())
        .is_some_and(|snapshot|snapshot.records.iter().any(|record|matches!(&record.value,
            Some(DeviceValue::Receipt(receipt)) if receipt.ref_id==read_id && receipt.status==ReceiptStatus::Acknowledged)))).await;
    let mut events=b.service.subscribe();
    b.transport.set_online(true);
    wait(||b.service.get_snapshot().device_sync.ready && b.service.get_snapshot().instant_pings.len()==2).await;
    b.service.tick_scheduler();
    assert!(b.service.get_active_popup().is_none());
    assert!(b.service.get_snapshot().instant_pings.iter().all(|p|p.acknowledged_at_ms.is_some()));
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)),"a read message flashed before the receipt barrier");}
    // Unread work is still delivered after the same reconnect path.
    b.transport.set_online(false);wait(||!b.service.get_snapshot().device_sync.ready).await;
    a.service.send_instant_ping(SendInstantPingInput{content:"确实未读".into(),target_contact_id:"self".into()}).unwrap();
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
    a.service.send_instant_ping(SendInstantPingInput{content:"A 发给联系人".into(),target_contact_id:"partner-default".into()}).unwrap();
    wait(||c.service.get_active_popup().is_some()&&b.service.get_snapshot().instant_pings.iter().any(|p|p.content=="A 发给联系人")).await;
    assert!(b.service.get_active_popup().is_none());
    assert_eq!(b.service.get_snapshot().instant_pings[0].direction,MessageDirection::Outgoing);
    c.service.acknowledge_popup().unwrap();
    wait(||a.service.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some()).await;
    c.service.send_instant_ping(SendInstantPingInput{content:"来自真实联系人通道".into(),target_contact_id:"partner-default".into()}).unwrap();
    wait(||a.service.get_active_popup().is_some()&&b.service.get_active_popup().is_some()).await;
    b.transport.set_online(false);c.transport.set_online(false);
    wait(||!b.service.get_snapshot().device_sync.ready&&c.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    a.service.acknowledge_popup().unwrap();
    let mut events=b.service.subscribe();b.transport.set_online(true);c.transport.set_online(true);
    wait(||b.service.get_snapshot().device_sync.ready&&c.service.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some()).await;
    assert!(b.service.get_active_popup().is_none());
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)));}
    assert!(b.service.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some());
    let _=std::fs::remove_dir_all(dir);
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
    a.service.send_instant_ping(SendInstantPingInput{content:"移除前保留记录".into(),target_contact_id:"self".into()}).unwrap();
    wait(||b.service.get_active_popup().is_some()).await;
    let old_count=b.service.get_snapshot().instant_pings.len();let old_reminders=b.service.get_snapshot().reminders.len();
    b.transport.set_online(false);wait(||!b.service.get_snapshot().device_sync.ready).await;
    a.service.remove_my_device(b.service.get_snapshot().profile.device_id).unwrap();
    // A former device with an old local outbox must not publish it before membership preflight.
    b.service.send_instant_ping(SendInstantPingInput{content:"旧电脑离线待发，不应送达".into(),target_contact_id:"partner-default".into()}).unwrap();
    let after_local_outbox=b.service.get_snapshot().instant_pings.len();
    c.service.send_instant_ping(SendInstantPingInput{content:"移除后的联系人消息".into(),target_contact_id:"partner-default".into()}).unwrap();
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

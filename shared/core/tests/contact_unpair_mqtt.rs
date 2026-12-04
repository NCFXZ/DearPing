#[path="../examples/support/mqtt_broker.rs"] mod mqtt_broker;
#[path="../examples/support/lab_device.rs"] mod lab_device;
use dearping_core::{crypto::derive_room_keys,domain::*,service::ServiceEvent};
use std::time::Duration;
async fn wait(mut condition:impl FnMut()->bool){
    for _ in 0..500 {if condition(){return;}tokio::time::sleep(Duration::from_millis(20)).await;}
    assert!(condition(),"timed out waiting for bilateral unpair synchronization");
}
fn contact(secret:&str,name:&str)->UpsertContactInput {
    UpsertContactInput{id:Some("partner-default".into()),name:name.into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:secret.into()}
}
fn has_peer(device:&lab_device::LabDevice)->bool{device.service.get_snapshot().contacts.iter().any(|c|c.id=="partner-default")}
async fn setup(dir:&std::path::Path,port:u16,secret:&str)->(lab_device::LabDevice,lab_device::LabDevice){
    let a=lab_device::LabDevice::new(&dir.join("a.json"),port,"A");let b=lab_device::LabDevice::new(&dir.join("b.json"),port,"B");
    a.service.upsert_contact(contact(secret,"B")).unwrap();b.service.upsert_contact(contact(secret,"A")).unwrap();
    wait(||a.service.get_snapshot().contacts.iter().any(|c|c.id=="partner-default"&&c.avatar_synced)&&b.service.get_snapshot().contacts.iter().any(|c|c.id=="partner-default"&&c.avatar_synced)).await;
    (a,b)
}
fn clean(dir:&std::path::Path){assert!(dir.starts_with(std::env::temp_dir()));let _=std::fs::remove_dir_all(dir);}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn unpair_online_is_bilateral_quiet_and_preserves_history_and_unrelated_contacts(){
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-unpair-online-{}",uuid::Uuid::new_v4()));
    let(a,b)=setup(&dir,broker.port,"old-online-code").await;
    b.service.send_instant_ping(SendInstantPingInput{content:"Keep history".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    wait(||a.service.get_active_popup().is_some()).await;
    b.service.create_reminder(CreateReminderInput{title:"Stop reminder".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["23:59".into()]}}).unwrap();
    wait(||!a.service.get_snapshot().reminders.is_empty()).await;
    let other=a.service.upsert_contact(UpsertContactInput{id:None,name:"Other".into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:"unrelated-room".into()}).unwrap().contacts.into_iter().find(|c|c.name=="Other").unwrap().id;
    let mut events=b.service.subscribe();a.service.delete_contact("partner-default").unwrap();
    wait(||!has_peer(&b)).await;
    assert!(!has_peer(&a));assert!(a.service.get_active_popup().is_none());
    assert!(a.service.get_snapshot().reminders.is_empty());assert!(b.service.get_snapshot().reminders.is_empty());
    assert!(a.service.get_snapshot().contacts.iter().any(|c|c.id==other));
    assert!(a.service.get_snapshot().history.iter().any(|h|h.title=="Keep history"));
    assert!(b.service.get_snapshot().history.iter().any(|h|h.title=="Keep history"));
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)),"unpair must not create a notification");}
    assert!(a.service.upsert_contact(contact("old-online-code","B")).unwrap_err().contains("pairing_code_revoked"));
    assert!(b.service.upsert_contact(contact("old-online-code","A")).unwrap_err().contains("pairing_code_revoked"));
    let mut new_a=contact("new-online-code","B");new_a.id=None;let mut new_b=contact("new-online-code","A");new_b.id=None;
    let a_id=a.service.upsert_contact(new_a).unwrap().contacts.into_iter().find(|c|c.name=="B").unwrap().id;
    let b_id=b.service.upsert_contact(new_b).unwrap().contacts.into_iter().find(|c|c.name=="A").unwrap().id;
    wait(||a.service.get_snapshot().contacts.iter().any(|c|c.id==a_id&&c.avatar_synced)&&b.service.get_snapshot().contacts.iter().any(|c|c.id==b_id&&c.avatar_synced)).await;
    assert!(a.service.get_active_popup().is_none(),"old unacknowledged history must not be resent through the new pairing");
    b.service.send_instant_ping(SendInstantPingInput{content:"New pairing works".into(),target_contact_id:b_id,..Default::default()}).unwrap();
    wait(||a.service.get_active_popup().map_or(false,|p|p.message=="New pairing works")).await;clean(&dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn offline_peer_observes_unpair_before_publishing_its_cached_outbox_and_after_restart(){
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-unpair-peer-offline-{}",uuid::Uuid::new_v4()));
    let(a,mut b)=setup(&dir,broker.port,"offline-peer-code").await;
    b.transport.set_online(false);wait(||b.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    b.service.send_instant_ping(SendInstantPingInput{content:"Old outbox".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    a.service.delete_contact("partner-default").unwrap();
    let room=derive_room_keys("offline-peer-code").unwrap().room_id;
    let unpair=format!("dearping/v1/{room}/unpair/{}",a.service.get_snapshot().profile.device_id);
    wait(||broker.publication_count(&unpair)>0).await;
    let outbox_topic=format!("dearping/v1/{room}/state/{}",b.service.get_snapshot().profile.device_id);
    let before=broker.publication_count(&outbox_topic);let mut events=b.service.subscribe();
    b.transport.set_online(true);wait(||!has_peer(&b)).await;
    assert_eq!(broker.publication_count(&outbox_topic),before);
    while let Ok(event)=events.try_recv(){assert!(!matches!(event,ServiceEvent::PopupTriggered(_)));}
    b.shutdown().await;
    let restarted=lab_device::LabDevice::new(&dir.join("b.json"),broker.port,"B restarted");
    assert!(!has_peer(&restarted));assert!(restarted.service.upsert_contact(contact("offline-peer-code","A")).is_err());clean(&dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn offline_actor_persists_control_and_delivers_unpair_when_it_returns(){
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-unpair-actor-offline-{}",uuid::Uuid::new_v4()));
    let(mut a,b)=setup(&dir,broker.port,"offline-actor-code").await;
    a.transport.set_online(false);wait(||a.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    a.service.delete_contact("partner-default").unwrap();assert!(!has_peer(&a));assert!(has_peer(&b));
    a.shutdown().await;
    let restarted=lab_device::LabDevice::new(&dir.join("a.json"),broker.port,"A restarted");
    wait(||!has_peer(&b)).await;assert!(!has_peer(&restarted));assert!(restarted.service.upsert_contact(contact("offline-actor-code","B")).is_err());clean(&dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn unpair_propagates_to_both_users_other_computers_including_offline_members(){
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-unpair-devices-{}",uuid::Uuid::new_v4()));
    let(a,b)=setup(&dir,broker.port,"unpair-device-groups").await;
    let a2=lab_device::LabDevice::new(&dir.join("a2.json"),broker.port,"A2");let b2=lab_device::LabDevice::new(&dir.join("b2.json"),broker.port,"B2");
    let code=a.service.create_my_device_code("A".into()).unwrap();a2.service.join_my_devices(code,"A2".into()).unwrap();
    let code=b.service.create_my_device_code("B".into()).unwrap();b2.service.join_my_devices(code,"B2".into()).unwrap();
    wait(||a.service.get_snapshot().device_sync.ready&&a2.service.get_snapshot().device_sync.ready&&b.service.get_snapshot().device_sync.ready&&b2.service.get_snapshot().device_sync.ready&&has_peer(&a2)&&has_peer(&b2)).await;
    a2.transport.set_online(false);b2.transport.set_online(false);wait(||!a2.service.get_snapshot().device_sync.ready&&!b2.service.get_snapshot().device_sync.ready).await;
    a.service.delete_contact("partner-default").unwrap();wait(||!has_peer(&b)).await;
    a2.transport.set_online(true);b2.transport.set_online(true);wait(||!has_peer(&a2)&&!has_peer(&b2)).await;
    assert!(a2.service.upsert_contact(contact("unpair-device-groups","B")).is_err());assert!(b2.service.upsert_contact(contact("unpair-device-groups","A")).is_err());clean(&dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn true_socket_reconnect_drops_unacknowledged_data_before_unpair_preflight(){
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-unpair-socket-{}",uuid::Uuid::new_v4()));
    let(a,b)=setup(&dir,broker.port,"socket-unpair-code").await;
    let room=derive_room_keys("socket-unpair-code").unwrap().room_id;let b_id=b.service.get_snapshot().profile.device_id;
    let live=format!("dearping/v1/{room}/live/{b_id}");broker.disconnect_on_next_publish(live.clone());
    b.service.send_instant_ping(SendInstantPingInput{content:"Lose this PUBACK".into(),target_contact_id:"partner-default".into(),..Default::default()}).unwrap();
    wait(||b.service.get_snapshot().sync_status.state==SyncConnectionState::Error).await;
    let before=broker.publication_count(&live);assert!(before>0);
    a.service.delete_contact("partner-default").unwrap();
    let unpair=format!("dearping/v1/{room}/unpair/{}",a.service.get_snapshot().profile.device_id);wait(||broker.publication_count(&unpair)>0).await;
    broker.resume_device(&b_id);wait(||!has_peer(&b)).await;
    assert_eq!(broker.publication_count(&live),before,"unacknowledged live data was retransmitted ahead of revocation preflight");clean(&dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn many_active_and_revoked_rooms_do_not_deadlock_mqtt_preflight(){
    use dearping_core::storage::{JsonFileStore,StateStore};
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-many-rooms-{}",uuid::Uuid::new_v4()));
    let mut state=PersistedState::new_default();
    for i in 0..40 {state.contacts.push(Contact{id:format!("contact-{i}"),name:format!("Peer {i}"),name_is_remark:true,peer_nickname:None,relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:format!("active-{i}"),is_self:false,remote_dnd_enabled:false,avatar_synced:false,pending_request:None,request_approval:None});}
    let mut revoked=Vec::new();
    for i in 0..48 {let secret=format!("revoked-{i}");let room=derive_room_keys(&secret).unwrap().room_id;state.revoked_pairings.insert(room.clone(),secret);revoked.push(room);}
    let id=state.profile.device_id.clone();JsonFileStore::new(dir.join("many.json")).save(&state).unwrap();
    let device=lab_device::LabDevice::new(&dir.join("many.json"),broker.port,"Many rooms");
    wait(||device.service.get_snapshot().sync_status.state==SyncConnectionState::Connected).await;
    wait(||revoked.iter().all(|room|broker.publication_count(&format!("dearping/v1/{room}/unpair/{id}"))>0)).await;
    device.service.send_instant_ping(SendInstantPingInput{content:"All contact barriers completed".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    wait(||device.service.get_active_popup().is_some()).await;clean(&dir);
}

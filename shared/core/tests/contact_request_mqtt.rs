#[path="../examples/support/mqtt_broker.rs"] mod mqtt_broker;
#[path="../examples/support/lab_device.rs"] mod lab_device;
use dearping_core::domain::*;
use std::time::Duration;
async fn wait(what:&str,mut condition:impl FnMut()->bool){
    for _ in 0..500 {if condition(){return;}tokio::time::sleep(Duration::from_millis(20)).await;}
    assert!(condition(),"timed out waiting for {what}");
}
fn named(dir:&std::path::Path,port:u16,file:&str,name:&str)->lab_device::LabDevice{
    let d=lab_device::LabDevice::new(&dir.join(file),port,name);
    d.service.update_profile(UpdateProfileInput{display_name:name.into(),avatar_id:"boy_sunny".into(),custom_avatar_url:None}).unwrap();d
}

/// One side enters the other's friend code; the other approves once. The request waits in the
/// retained inbox while the receiver is offline, and approval pairs both sides over the relay.
#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn friend_request_reaches_an_offline_receiver_and_approval_pairs_both_sides(){
    let broker=mqtt_broker::Broker::start(0).unwrap();
    let dir=std::env::temp_dir().join(format!("dearping-request-mqtt-{}",uuid::Uuid::new_v4()));
    let a=named(&dir,broker.port,"a.json","甲");let b=named(&dir,broker.port,"b.json","乙");
    b.transport.set_online(false);
    wait("receiver offline",||b.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    let code=b.service.get_snapshot().profile.friend_code;
    let sent=a.service.send_contact_request(SendContactRequestInput{contact_id:None,name:"乙".into(),relation:RelationKind::Partner,friend_code:code}).unwrap();
    let id=sent.contacts.iter().find(|c|c.pending_request.is_some()).unwrap().id.clone();
    tokio::time::sleep(Duration::from_millis(300)).await;
    b.transport.set_online(true);
    wait("request delivered from the retained inbox",||b.service.get_snapshot().contact_requests.len()==1).await;
    wait("request notice",||b.service.get_active_popup().map_or(false,|p|p.source_kind==PopupSourceKind::ContactRequest)).await;
    let request=b.service.get_snapshot().contact_requests[0].clone();
    assert_eq!((request.sender_name.as_str(),request.relation),("甲",RelationKind::Partner));
    b.service.accept_contact_request(&request.id).unwrap();
    wait("requester sees the approval",||a.service.get_snapshot().contacts.iter().any(|c|c.id==id&&c.pending_request.is_none()&&c.avatar_synced)).await;
    wait("approval notice",||a.service.get_active_popup().map_or(false,|p|p.source_kind==PopupSourceKind::ContactAccepted)).await;
    a.service.acknowledge_popup().unwrap();
    a.service.send_instant_ping(SendInstantPingInput{content:"配对成功".into(),target_contact_id:id,..Default::default()}).unwrap();
    wait("message over the new pairing",||b.service.get_active_popup().map_or(false,|p|p.message=="配对成功")).await;
    assert!(b.service.get_snapshot().contact_requests.is_empty());
    assert!(dir.starts_with(std::env::temp_dir()));let _=std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn offline_withdrawal_survives_sender_restart_and_clears_the_retained_request(){
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-request-withdraw-{}",uuid::Uuid::new_v4()));
    let mut a=named(&dir,broker.port,"a.json","A");let b=named(&dir,broker.port,"b.json","B");
    b.transport.set_online(false);wait("B offline",||b.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    let code=b.service.get_snapshot().profile.friend_code;let inbox=dearping_core::crypto::derive_friend_inbox_keys(&code).unwrap().room_id;
    let sent=a.service.send_contact_request(SendContactRequestInput{contact_id:None,name:"B".into(),relation:RelationKind::Friend,friend_code:code}).unwrap();
    let contact=sent.contacts.iter().find(|c|c.pending_request.is_some()).unwrap();let request=contact.pending_request.as_ref().unwrap().request_id.clone();
    let topic=format!("dearping/v1/{inbox}/request/{request}");wait("request retained",||broker.publication_count(&topic)>0).await;
    a.transport.set_online(false);wait("A offline",||a.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    a.service.delete_contact(&contact.id).unwrap();a.shutdown().await;
    // A request may be published both directly and by the first SUBACK replay,
    // depending on which task reaches the cache first. A restart must publish
    // the saved withdrawal, but the protocol does not require duplicate sends.
    let before_restart=broker.publication_count(&topic);
    let _restarted=named(&dir,broker.port,"a.json","A restarted");wait("withdrawal replayed after restart",||broker.publication_count(&topic)>before_restart).await;
    b.transport.set_online(true);wait("B reconnected",||b.service.get_snapshot().sync_status.state==SyncConnectionState::Connected).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(b.service.get_snapshot().contact_requests.is_empty());assert!(b.service.get_active_popup().is_none());
    assert!(dir.starts_with(std::env::temp_dir()));let _=std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn shared_friend_inbox_and_ignored_requests_survive_other_computer_offline(){
    use dearping_core::service::ServiceEvent;
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-request-own-devices-{}",uuid::Uuid::new_v4()));
    let mut a=named(&dir,broker.port,"a.json","A");let b=named(&dir,broker.port,"b.json","B");let b2=named(&dir,broker.port,"b2.json","B2");
    let code=b.service.create_my_device_code("B".into()).unwrap();b2.service.join_my_devices(code,"B2".into()).unwrap();
    wait("B group ready",||b.service.get_snapshot().device_sync.ready&&b2.service.get_snapshot().device_sync.ready&&b.service.get_snapshot().device_sync.devices.len()==2).await;
    assert_eq!(b.service.get_snapshot().profile.friend_code,b2.service.get_snapshot().profile.friend_code);
    b.transport.set_online(false);wait("B offline",||b.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    let friend=b.service.get_snapshot().profile.friend_code;
    let sent=a.service.send_contact_request(SendContactRequestInput{contact_id:None,name:"B".into(),relation:RelationKind::Friend,friend_code:friend}).unwrap();
    let request=sent.contacts.iter().find_map(|c|c.pending_request.as_ref()).unwrap().request_id.clone();
    wait("shared inbox reaches B2",||b2.service.get_snapshot().contact_requests.len()==1).await;
    let b2id=b2.service.get_snapshot().profile.device_id;let group=b2.service.get_snapshot().device_sync.user_id;
    let group_topic=format!("dearping/v1/{group}/devices/{b2id}");let before=broker.publication_count(&group_topic);
    b2.service.ignore_contact_request(&request).unwrap();wait("handled marker shared",||broker.publication_count(&group_topic)>before).await;
    b2.transport.set_online(false);wait("B2 offline",||b2.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    let mut events=b.service.subscribe();b.transport.set_online(true);wait("B caught up",||b.service.get_snapshot().device_sync.ready).await;
    // Ignoring is silent to A, so a restart can replay its pending request. B must remember B2's answer.
    a.shutdown().await;let _restarted=named(&dir,broker.port,"a.json","A restarted");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(b.service.get_snapshot().contact_requests.is_empty());
    while let Ok(event)=events.try_recv(){if let ServiceEvent::PopupTriggered(p)=event {assert_ne!(p.source_kind,PopupSourceKind::ContactRequest);}}
    assert!(dir.starts_with(std::env::temp_dir()));let _=std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn removed_computer_does_not_replay_pending_friend_requests_before_membership_preflight(){
    let broker=mqtt_broker::Broker::start(0).unwrap();let dir=std::env::temp_dir().join(format!("dearping-request-removed-device-{}",uuid::Uuid::new_v4()));
    let a=named(&dir,broker.port,"a.json","A");let a2=named(&dir,broker.port,"a2.json","A2");let c=named(&dir,broker.port,"c.json","C");
    let code=a.service.create_my_device_code("A".into()).unwrap();a2.service.join_my_devices(code,"A2".into()).unwrap();
    wait("A group ready",||a.service.get_snapshot().device_sync.ready&&a2.service.get_snapshot().device_sync.ready&&a.service.get_snapshot().device_sync.devices.len()==2).await;
    a2.transport.set_online(false);wait("A2 offline",||!a2.service.get_snapshot().device_sync.ready).await;
    let friend=c.service.get_snapshot().profile.friend_code;let inbox=dearping_core::crypto::derive_friend_inbox_keys(&friend).unwrap().room_id;
    let sent=a2.service.send_contact_request(SendContactRequestInput{contact_id:None,name:"C".into(),relation:RelationKind::Friend,friend_code:friend}).unwrap();
    let request=sent.contacts.iter().find_map(|c|c.pending_request.as_ref()).unwrap().request_id.clone();let topic=format!("dearping/v1/{inbox}/request/{request}");
    a.service.remove_my_device(a2.service.get_snapshot().profile.device_id).unwrap();a2.transport.set_online(true);
    wait("A2 removed",||a2.service.get_snapshot().device_sync.removed).await;
    assert_eq!(broker.publication_count(&topic),0,"removed device leaked a request before its revocation was checked");
    assert!(c.service.get_snapshot().contact_requests.is_empty());
    assert!(dir.starts_with(std::env::temp_dir()));let _=std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn offline_sender_receives_one_bound_approval_after_receiver_restart(){
    use dearping_core::service::ServiceEvent;
    let broker=mqtt_broker::Broker::start(0).unwrap();
    let dir=std::env::temp_dir().join(format!("dearping-approval-restart-{}",uuid::Uuid::new_v4()));
    let mut a=named(&dir,broker.port,"a.json","A");let mut b=named(&dir,broker.port,"b.json","B");
    let sent=a.service.send_contact_request(SendContactRequestInput{contact_id:None,name:"B".into(),relation:RelationKind::Partner,
        friend_code:b.service.get_snapshot().profile.friend_code}).unwrap();
    let contact=sent.contacts.iter().find(|c|c.pending_request.is_some()).unwrap().clone();
    let request_id=contact.pending_request.as_ref().unwrap().request_id.clone();
    wait("B receives the request",||b.service.get_snapshot().contact_requests.len()==1).await;
    a.transport.set_online(false);
    wait("A offline before approval",||a.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    b.service.accept_contact_request(&request_id).unwrap();
    assert!(a.service.get_snapshot().contacts.iter().find(|c|c.id==contact.id).unwrap().pending_request.is_some());
    let room=dearping_core::crypto::derive_room_keys(&contact.pairing_secret).unwrap().room_id;
    let state_topic=format!("dearping/v1/{room}/state/{}",b.service.get_snapshot().profile.device_id);
    wait("B publishes its accepted contact",||broker.publication_count(&state_topic)>0).await;
    let before_restart=broker.publication_count(&state_topic);
    b.shutdown().await;
    b=named(&dir,broker.port,"b.json","B restarted");
    wait("restarted B connected",||b.service.get_snapshot().sync_status.state==SyncConnectionState::Connected).await;
    wait("restarted B republishes its stored approval",||broker.publication_count(&state_topic)>before_restart).await;
    let before_profile=broker.publication_count(&state_topic);
    b.service.update_profile(UpdateProfileInput{display_name:"B restarted".into(),avatar_id:"boy_beanie".into(),custom_avatar_url:None}).unwrap();
    wait("restarted B publishes a fresh approved state",||broker.publication_count(&state_topic)>before_profile).await;
    assert!(b.service.get_snapshot().contact_requests.is_empty());
    assert!(b.service.get_snapshot().contacts.iter().any(|c|c.pairing_secret==contact.pairing_secret));
    let mut events=a.service.subscribe();a.transport.set_online(true);
    wait("A verifies the approval after B restart",||a.service.get_snapshot().contacts.iter().any(|c|c.id==contact.id&&c.pending_request.is_none()&&c.avatar_synced&&c.avatar_id=="boy_beanie")).await;
    wait("A sees one approval notice",||a.service.get_active_popup().map_or(false,|p|p.source_kind==PopupSourceKind::ContactAccepted&&p.id==request_id)).await;
    a.service.acknowledge_popup().unwrap();
    a.transport.set_online(false);
    wait("A offline again",||a.service.get_snapshot().sync_status.state==SyncConnectionState::Disabled).await;
    a.transport.set_online(true);
    wait("A reconnected",||a.service.get_snapshot().sync_status.state==SyncConnectionState::Connected).await;
    b.service.update_profile(UpdateProfileInput{display_name:"B restarted".into(),avatar_id:"cat_peach".into(),custom_avatar_url:None}).unwrap();
    wait("new profile reaches A after reconnect",||a.service.get_snapshot().contacts.iter().any(|c|c.id==contact.id&&c.avatar_id=="cat_peach")).await;
    assert!(a.service.get_active_popup().is_none(),"replayed approval must not show a second notice");
    a.service.send_instant_ping(SendInstantPingInput{content:"Message after approval restart".into(),target_contact_id:contact.id,..Default::default()}).unwrap();
    wait("message over the restored pairing",||b.service.get_active_popup().map_or(false,|p|p.message=="Message after approval restart")).await;
    let mut approvals=0;
    while let Ok(event)=events.try_recv(){if let ServiceEvent::PopupTriggered(p)=event {if p.source_kind==PopupSourceKind::ContactAccepted {approvals+=1;}}}
    assert_eq!(approvals,1,"approval is notified once across reconnects");
    a.shutdown().await;b.shutdown().await;
    assert!(dir.starts_with(std::env::temp_dir()));let _=std::fs::remove_dir_all(dir);
}

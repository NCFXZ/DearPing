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
fn failed_user_writes_do_not_leak_messages_reminders_or_contacts_into_a_later_save(){
    use std::sync::atomic::Ordering;
    let store=failing_store();let tx=Arc::new(RecordingTransport::default());let svc=DearPingService::new(store.clone(),tx.clone()).unwrap();
    let contact=|id,name:&str|UpsertContactInput{id,name:name.into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:"test-room".into()};
    svc.upsert_contact(contact(Some("partner-default".into()),"Original peer")).unwrap();
    tx.states.lock().unwrap().clear();tx.live.lock().unwrap().clear();
    store.fail.store(true,Ordering::SeqCst);
    assert!(svc.send_instant_ping(SendInstantPingInput{content:"Failed outgoing".into(),target_contact_id:"partner-default".into()}).is_err());
    assert!(svc.create_reminder(CreateReminderInput{title:"Failed reminder".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).is_err());
    assert!(svc.upsert_contact(contact(Some("partner-default".into()),"Must not rename")).is_err());
    assert!(svc.upsert_contact(contact(None,"Must not add")).is_err());
    let failed=svc.get_snapshot();assert!(failed.instant_pings.is_empty());assert!(failed.reminders.is_empty());assert!(failed.history.is_empty());
    assert_eq!(failed.contacts.len(),2);assert_eq!(failed.contacts.iter().find(|c|c.id=="partner-default").unwrap().name,"Original peer");
    assert!(tx.states.lock().unwrap().is_empty());assert!(tx.live.lock().unwrap().is_empty());
    store.fail.store(false,Ordering::SeqCst);
    let saved=svc.send_instant_ping(SendInstantPingInput{content:"Only successful outgoing".into(),target_contact_id:"partner-default".into()}).unwrap();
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
    joining.send_instant_ping(SendInstantPingInput{content:"Keep active on failed enrollment".into(),target_contact_id:"self".into()}).unwrap();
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
    WireStateSnapshot { sender_user_id: None, contact_approval: None, notification_receipts: vec![], reminder_versions: Default::default(), deleted_reminders: Default::default(), sender_device_id:"peer".into(), sender_name:"Peer".into(), sender_avatar_id:"boy_beanie".into(), sender_custom_avatar_url:None, sender_dnd_enabled:false, reminders:vec![],recent_pings:vec![],updated_at_ms:Utc::now().timestamp_millis() }
}
fn ack(id: &str) -> WireLiveEvent {
    WireLiveEvent::Ack { sender_user_id:None,ref_id:id.into(),source_kind:Some(PopupSourceKind::InstantPing),occurrence_key:None,responder_name:"Peer".into(),timestamp_ms:Utc::now().timestamp_millis() }
}

#[test]
fn peer_receipts_are_scoped_to_the_contact_and_replay_is_idempotent() {
    let svc=service();
    let a=svc.upsert_contact(UpsertContactInput {id:None,name:"A".into(),relation:RelationKind::Friend,avatar_id:"boy_beanie".into(),custom_avatar_url:None,pairing_secret:"secret-a".into()}).unwrap().contacts.into_iter().find(|c|c.name=="A").unwrap().id;
    let own=svc.send_instant_ping(SendInstantPingInput{content:"Self".into(),target_contact_id:"self".into()}).unwrap().active_popup.unwrap().id;
    let out=svc.send_instant_ping(SendInstantPingInput{content:"A".into(),target_contact_id:a.clone()}).unwrap().instant_pings.into_iter().find(|p|p.target_contact_id==a).unwrap().id;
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
    snapshot.recent_pings=(0..1000).map(|i|WireInstantPing{id:format!("ping-{i}"),content:format!("Message {i}"),created_at_ms:i}).collect();
    snapshot.recent_pings.extend(snapshot.recent_pings[..10].to_vec());
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot:snapshot.clone()});
    assert_eq!(svc.get_snapshot().instant_pings.len(),1000);
    let queued=svc.inner.lock().unwrap().persisted.pending_popups.len(); assert!(queued<=MAX_PENDING_POPUPS);
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot});
    svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event:WireLiveEvent::InstantPing{sender_user_id:None,sender_device_id:"peer".into(),sender_name:"Peer".into(),sender_avatar_id:"boy_beanie".into(),sender_custom_avatar_url:None,ping:WireInstantPing{id:"ping-0".into(),content:"replayed".into(),created_at_ms:0}}});
    assert_eq!(svc.get_snapshot().instant_pings.len(),1000);
    assert_eq!(svc.inner.lock().unwrap().persisted.pending_popups.len(),queued);
    assert!(svc.get_snapshot().history.len()<=MAX_HISTORY_ITEMS);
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
    snapshot.recent_pings.push(WireInstantPing{id:"invalid-avatar".into(),content:"Ignored".into(),created_at_ms:0});
    svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:room("test-default-room"),contact_id:"partner-default".into(),snapshot});
    let mut snapshot=wire();snapshot.recent_pings.push(WireInstantPing{id:"unknown".into(),content:"Ignored".into(),created_at_ms:0});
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
    initial.send_instant_ping(SendInstantPingInput{content:"Legacy snooze".into(),target_contact_id:"self".into()}).unwrap();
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
    let out=svc.send_instant_ping(SendInstantPingInput{content:"Outgoing".into(),target_contact_id:"partner-default".into()}).unwrap().instant_pings[0].id.clone();
    let incoming=WireLiveEvent::InstantPing{sender_user_id:None,sender_device_id:"peer".into(),sender_name:"Peer".into(),sender_avatar_id:"boy_beanie".into(),sender_custom_avatar_url:None,
        ping:WireInstantPing{id:"retryable-incoming".into(),content:"Retry after storage recovers".into(),created_at_ms:Utc::now().timestamp_millis()}};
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
    svc.create_reminder(CreateReminderInput{title:"Retryable once reminder".into(),target_contact_id:"self".into(),schedule:ScheduleRule::Once{date:"2000-01-01".into(),time:"00:00".into()}}).unwrap();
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
fn snooze_wire_preserves_the_actual_choice_and_receipt_titles_support_old_peers() {
    let mut state=PersistedState::new_default();state.contacts.iter_mut().find(|c|c.id=="partner-default").unwrap().pairing_secret="test-default-room".into();
    let tx=Arc::new(RecordingTransport::default());let svc=DearPingService::new(Arc::new(MemoryStore(Mutex::new(state))),tx.clone()).unwrap();
    svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event:WireLiveEvent::InstantPing{
        sender_user_id:None,sender_device_id:"peer".into(),sender_name:"Peer".into(),sender_avatar_id:"boy_beanie".into(),sender_custom_avatar_url:None,
        ping:WireInstantPing{id:"snoozed-incoming".into(),content:"Incoming".into(),created_at_ms:Utc::now().timestamp_millis()}}});
    svc.snooze_popup(Some(5)).unwrap();
    assert!(matches!(tx.live.lock().unwrap().last(),Some(WireLiveEvent::Snooze{snooze_minutes:Some(5),..})));
    for (minutes,until,expected) in [(Some(5),Utc::now().timestamp_millis()-60_000,5),(None,Utc::now().timestamp_millis()+7*60_000,7),(Some(999),i64::MAX,120)] {
        let id=svc.send_instant_ping(SendInstantPingInput{content:"Outgoing".into(),target_contact_id:"partner-default".into()}).unwrap().instant_pings[0].id.clone();
        let event=WireLiveEvent::Snooze{sender_user_id:None,ref_id:id.clone(),source_kind:Some(PopupSourceKind::InstantPing),occurrence_key:None,responder_name:"Peer".into(),snoozed_until_ms:until,snooze_minutes:minutes};
        let json=serde_json::to_value(&event).unwrap();
        if minutes.is_none(){assert!(json.get("snooze_minutes").is_none());}
        let event:WireLiveEvent=serde_json::from_value(json).unwrap();
        svc.handle_sync_inbound(SyncInbound::LiveEvent{room_id:room("test-default-room"),contact_id:"partner-default".into(),event});
        let snapshot=svc.get_snapshot();let receipt=snapshot.history.iter().find(|h|h.ref_id==id&&h.status==HistoryStatus::Snoozed).unwrap();
        assert_eq!(receipt.title,format!("Peer 选择了稍后 {expected} 分钟"));
        if until==i64::MAX{assert_eq!(receipt.detail,"将于 120 分钟后 再次提醒");}
    }
}

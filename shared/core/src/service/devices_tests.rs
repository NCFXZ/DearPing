use super::*;
use crate::device_sync::{DeviceValue, DeviceWireSnapshot, ReceiptStatus};
use crate::domain::SendContactRequestInput;
use crate::storage::{JsonFileStore, StateStore};
use crate::sync::NoopSyncTransport;
use std::path::PathBuf;

#[derive(Default)]
struct CaptureTransport { latest: Mutex<Option<DeviceWireSnapshot>> }
impl SyncTransport for CaptureTransport {
    fn reconfigure(&self, _: crate::domain::SyncSettings, _: String, _: Vec<RoomSubscription>) {}
    fn publish_state(&self, _: RoomSubscription, _: WireStateSnapshot) {}
    fn publish_live(&self, _: RoomSubscription, _: WireLiveEvent) {}
    fn publish_devices(&self, _: RoomSubscription, snapshot: DeviceWireSnapshot) { *self.latest.lock().unwrap() = Some(snapshot); }
}
struct TestDevice { svc: DearPingService, tx: Arc<CaptureTransport>, dir: PathBuf }
impl TestDevice {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("dearping-device-test-{}", uuid::Uuid::new_v4()));
        let tx = Arc::new(CaptureTransport::default());
        let svc = DearPingService::new(Arc::new(JsonFileStore::new(dir.join("state.json"))), tx.clone()).unwrap();
        Self { svc, tx, dir }
    }
    fn wire(&self) -> DeviceWireSnapshot { self.tx.latest.lock().unwrap().clone().unwrap() }
    fn accept(&self, wire: DeviceWireSnapshot) { self.svc.handle_sync_inbound(SyncInbound::DeviceSnapshot(wire)); }
    fn ping(&self, text: &str) { self.svc.send_instant_ping(SendInstantPingInput {content:text.into(),target_contact_id:"self".into(),..Default::default()}).unwrap(); }
}
impl Drop for TestDevice { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
fn exchange(a: &TestDevice, b: &TestDevice) {
    for _ in 0..4 {
        b.accept(a.wire()); a.accept(b.wire());
        a.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
        b.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
    }
}
fn pair() -> (TestDevice, TestDevice) {
    let a = TestDevice::new(); let b = TestDevice::new();
    let code = a.svc.create_my_device_code("电脑 A".into()).unwrap();
    b.svc.join_my_devices(code, "电脑 B".into()).unwrap();
    exchange(&a,&b);
    assert!(a.svc.get_snapshot().device_sync.ready);
    assert!(b.svc.get_snapshot().device_sync.ready);
    (a,b)
}

#[test]
fn removing_device_stops_its_notifications_and_preserves_shared_history() {
    let(a,b)=pair();a.ping("移除前的消息");exchange(&a,&b);
    assert!(b.svc.get_active_popup().is_some());
    let id=b.svc.get_snapshot().profile.device_id;
    let state=a.svc.remove_my_device(id.clone()).unwrap();
    assert_eq!(state.device_sync.devices.len(),1);assert!(state.device_sync.ready);
    b.accept(a.wire());
    let removed=b.svc.get_snapshot();assert!(removed.device_sync.removed);assert!(!removed.device_sync.enabled);
    assert!(removed.active_popup.is_none());assert_eq!(removed.instant_pings.len(),1);
    a.ping("移除后不应同步");b.accept(a.wire());b.svc.tick_scheduler();
    assert_eq!(b.svc.get_snapshot().instant_pings.len(),1);assert!(b.svc.get_active_popup().is_none());
    assert!(b.svc.inner.lock().unwrap().persisted.pending_popups.is_empty());
    assert!(a.svc.remove_my_device(id).is_ok());
}

#[test]
fn removal_is_applied_before_offline_data_and_survives_restart() {
    let(a,b)=pair();let id=b.svc.get_snapshot().profile.device_id;
    b.svc.handle_sync_inbound(SyncInbound::DeviceSyncStarted);
    a.ping("等待资格确认的消息");b.accept(a.wire());
    assert!(b.svc.get_snapshot().instant_pings.is_empty());
    a.svc.remove_my_device(id).unwrap();b.accept(a.wire());
    b.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
    assert!(b.svc.get_snapshot().device_sync.removed);assert!(b.svc.get_snapshot().instant_pings.is_empty());
    let svc=DearPingService::new(Arc::new(JsonFileStore::new(b.dir.join("state.json"))),Arc::new(NoopSyncTransport)).unwrap();
    svc.tick_scheduler();assert!(svc.get_snapshot().device_sync.removed);assert!(svc.get_active_popup().is_none());
    svc.handle_sync_inbound(SyncInbound::DeviceSnapshot(a.wire()));assert!(svc.get_snapshot().instant_pings.is_empty());
}

#[test]
fn stale_removed_device_cannot_restore_membership_or_relay_new_records() {
    let(a,b)=pair();let c=TestDevice::new();let code=a.svc.create_my_device_code("A".into()).unwrap();
    c.svc.join_my_devices(code,"C".into()).unwrap();
    for _ in 0..3 {exchange(&a,&b);exchange(&a,&c);exchange(&b,&c);}
    b.ping("B 已经共享的内容");exchange(&a,&b);exchange(&a,&c);
    let id=b.svc.get_snapshot().profile.device_id;
    let mut stale=b.wire();a.svc.remove_my_device(id.clone()).unwrap();
    b.ping("B 移除后离线新增");stale.records.extend(b.wire().records);
    a.accept(stale.clone());assert!(!a.svc.get_snapshot().device_sync.devices.iter().any(|d|d.id==id));
    let mut relayed=c.wire();relayed.records=stale.records.clone();
    a.accept(relayed);assert!(!a.svc.get_snapshot().instant_pings.iter().any(|p|p.content=="B 移除后离线新增"));
    exchange(&a,&c);c.accept(stale);
    assert!(!c.svc.get_snapshot().device_sync.devices.iter().any(|d|d.id==id));
    assert!(c.svc.get_snapshot().instant_pings.iter().any(|p|p.content=="B 已经共享的内容"));
}

#[test]
fn removed_device_can_only_return_by_explicit_pairing_with_a_fresh_id() {
    let(a,b)=pair();let old_id=b.svc.get_snapshot().profile.device_id;let code=a.svc.create_my_device_code("A".into()).unwrap();
    a.svc.remove_my_device(old_id.clone()).unwrap();b.accept(a.wire());
    assert!(b.svc.create_my_device_code("B".into()).is_err());
    b.svc.join_my_devices(code,"B 重新加入".into()).unwrap();exchange(&a,&b);
    assert!(!b.svc.get_snapshot().device_sync.removed);assert!(b.svc.get_snapshot().device_sync.ready);
    assert_ne!(b.svc.get_snapshot().profile.device_id,old_id);
    assert!(!a.svc.get_snapshot().device_sync.devices.iter().any(|d|d.id==old_id));
    a.ping("重新配对后的新消息");exchange(&a,&b);assert_eq!(b.svc.get_active_popup().unwrap().message,"重新配对后的新消息");
}

#[test]
fn removal_rejects_current_and_unknown_devices_and_rolls_back_failed_save() {
    let(mut a,b)=pair();let own=a.svc.get_snapshot().profile.device_id;let target=b.svc.get_snapshot().profile.device_id;
    assert!(a.svc.remove_my_device(own).is_err());assert!(a.svc.remove_my_device("unknown".into()).is_err());
    struct BrokenStore(PersistedState);
    impl StateStore for BrokenStore {
        fn load(&self)->Result<PersistedState,crate::storage::StorageError>{Ok(self.0.clone())}
        fn save(&self,_:&PersistedState)->Result<(),crate::storage::StorageError>{Err(crate::storage::StorageError::Io(std::io::Error::other("disk full")))}
    }
    let state=a.svc.inner.lock().unwrap().persisted.clone();a.svc.store=Arc::new(BrokenStore(state));
    assert!(a.svc.remove_my_device(target.clone()).is_err());
    assert!(a.svc.get_snapshot().device_sync.devices.iter().any(|d|d.id==target));
    assert!(a.wire().removed_members.is_empty());
}

#[test]
fn pairs_same_user_with_distinct_devices_and_preserves_local_preferences() {
    let a = TestDevice::new(); let b = TestDevice::new();
    let mut prefs=b.svc.get_snapshot().preferences; prefs.auto_expand_popup=false; b.svc.update_preferences(prefs).unwrap();
    a.svc.update_profile(UpdateProfileInput{display_name:"共同身份".into(),avatar_id:"xiaobai".into(),custom_avatar_url:None}).unwrap();
    let code=a.svc.create_my_device_code("办公室".into()).unwrap();
    b.svc.join_my_devices(code.to_lowercase(),"家里".into()).unwrap(); exchange(&a,&b);
    let sa=a.svc.get_snapshot(); let sb=b.svc.get_snapshot();
    assert_eq!(sa.device_sync.user_id,sb.device_sync.user_id);
    assert_ne!(sa.profile.device_id,sb.profile.device_id);
    assert_eq!(sb.profile.display_name,"共同身份"); assert_eq!(sb.profile.avatar_id,"xiaobai");
    assert!(!sb.preferences.auto_expand_popup); assert_eq!(sb.device_sync.devices.len(),2);
    assert!(b.svc.join_my_devices("DP-DEMO-2026-LOVE".into(),"家里".into()).is_err());
}

#[test]
fn acknowledgement_closes_other_active_popup_and_replay_cannot_restore_it() {
    let(a,b)=pair(); a.ping("记得喝水"); let old=a.wire(); exchange(&a,&b);
    assert!(b.svc.get_active_popup().is_some());
    a.svc.acknowledge_popup().unwrap(); exchange(&a,&b);
    assert!(b.svc.get_active_popup().is_none());
    b.accept(old); b.svc.tick_scheduler();
    assert!(b.svc.get_active_popup().is_none());
    assert!(b.svc.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some());
}

#[test]
fn acknowledgement_clears_queued_popup_without_removing_unrelated_message() {
    let(a,b)=pair(); let mut prefs=b.svc.get_snapshot().preferences; prefs.dnd_enabled=true; b.svc.update_preferences(prefs.clone()).unwrap();
    a.ping("第一条"); a.ping("第二条"); exchange(&a,&b);
    a.svc.acknowledge_popup().unwrap(); exchange(&a,&b);
    prefs.dnd_enabled=false; b.svc.update_preferences(prefs).unwrap();
    assert_eq!(b.svc.get_active_popup().unwrap().message,"第二条");
    b.svc.acknowledge_popup().unwrap(); assert!(b.svc.get_active_popup().is_none());
}

#[test]
fn reconnect_barrier_waits_for_read_receipts_before_replaying_unread() {
    let(a,b)=pair(); a.ping("离线期间"); let unread=a.wire();
    b.svc.handle_sync_inbound(SyncInbound::DeviceSyncStarted);
    let mut events=b.svc.subscribe(); b.accept(unread);
    assert!(b.svc.get_active_popup().is_none());
    a.svc.acknowledge_popup().unwrap(); b.accept(a.wire());
    b.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp); b.svc.tick_scheduler();
    assert!(b.svc.get_active_popup().is_none());
    while let Ok(e)=events.try_recv() { assert!(!matches!(e,ServiceEvent::PopupTriggered(_))); }
}

#[test]
fn receipt_before_message_and_offline_restart_stays_read() {
    let(a,b)=pair(); a.ping("先到回执"); let unread=a.wire(); a.svc.acknowledge_popup().unwrap();
    let mut receipt_only=a.wire(); receipt_only.records.retain(|r| matches!(r.value,Some(DeviceValue::Receipt(_))));
    b.accept(receipt_only); b.accept(unread); b.svc.tick_scheduler(); assert!(b.svc.get_active_popup().is_none());
    let restart=DearPingService::new(Arc::new(JsonFileStore::new(b.dir.join("state.json"))),Arc::new(NoopSyncTransport)).unwrap();
    restart.tick_scheduler(); assert!(restart.get_active_popup().is_none());
    assert!(restart.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some());
}

#[test]
fn acknowledgement_wins_over_newer_snooze_and_duplicate_snapshots() {
    let(a,b)=pair(); a.ping("稍后竞争"); exchange(&a,&b);
    a.svc.acknowledge_popup().unwrap(); b.svc.snooze_popup(Some(10)).unwrap();
    let old_snooze=b.wire(); exchange(&a,&b); a.accept(old_snooze); exchange(&a,&b);
    for d in [&a,&b] {
        let inner=d.svc.inner.lock().unwrap();
        assert!(inner.persisted.notification_receipts.iter().any(|r| r.status==ReceiptStatus::Acknowledged));
        assert!(inner.persisted.instant_pings[0].snoozed_until_ms.is_none());
        assert!(inner.active_popup.is_none());
    }
}

#[test]
fn snooze_is_shared_and_repeated_state_does_not_rearm_delivered_snooze() {
    let(a,b)=pair(); a.ping("共享稍后"); exchange(&a,&b); a.svc.snooze_popup(Some(10)).unwrap(); exchange(&a,&b);
    assert!(b.svc.get_active_popup().is_none()); assert!(b.svc.get_snapshot().instant_pings[0].snoozed_until_ms.is_some());
    let mut inner=b.svc.inner.lock().unwrap();
    let r=inner.persisted.notification_receipts[0].clone();
    let key=device_sync::receipt_key(&r.source_kind,&r.ref_id,r.occurrence_key.as_deref());
    inner.persisted.delivered_snoozes.insert(key,r.snoozed_until_ms.unwrap());
    devices::reconcile_receipts(&mut inner,Utc::now().timestamp_millis());
    assert!(inner.persisted.instant_pings[0].snoozed_until_ms.is_none());
}

#[test]
fn recurring_receipt_is_scoped_to_one_date_and_one_time() {
    let(a,b)=pair();
    let snap=a.svc.create_reminder(CreateReminderInput{title:"吃饭".into(),target_contact_id:"self".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into(),"18:00".into()]}}).unwrap();
    let id=snap.reminders[0].reminder.id.clone(); exchange(&a,&b);
    let mut popup=default_preview_popup(&a.svc.inner.lock().unwrap().persisted,Utc::now().timestamp_millis());
    popup.id=id; popup.is_preview=false; popup.occurrence_key=Some("2026-12-02 12:00".into());
    { let mut i=a.svc.inner.lock().unwrap(); i.active_popup=Some(popup.clone()); }
    a.svc.acknowledge_popup().unwrap(); exchange(&a,&b);
    let mut i=b.svc.inner.lock().unwrap();
    assert!(enqueue_popup(&mut i,popup.clone()).is_none());
    popup.occurrence_key=Some("2026-12-02 18:00".into());
    assert!(enqueue_popup(&mut i,popup.clone()).is_some()); i.active_popup=None;
    popup.occurrence_key=Some("2026-12-03 12:00".into());
    assert!(enqueue_popup(&mut i,popup).is_some());
}

#[test]
fn concurrent_reminders_merge_and_deletion_tombstone_survives_stale_snapshot() {
    let(a,b)=pair();
    let create=|d:&TestDevice,text:&str| d.svc.create_reminder(CreateReminderInput{title:text.into(),target_contact_id:"self".into(),schedule:ScheduleRule::Daily{times:vec!["23:59".into()]}}).unwrap();
    let sa=create(&a,"A 创建"); create(&b,"B 创建"); exchange(&a,&b);
    assert_eq!(a.svc.get_snapshot().reminders.len(),2); assert_eq!(b.svc.get_snapshot().reminders.len(),2);
    let stale=a.wire(); a.svc.delete_reminder(&sa.reminders[0].reminder.id).unwrap(); exchange(&a,&b); b.accept(stale);
    assert_eq!(b.svc.get_snapshot().reminders.len(),1); assert_eq!(b.svc.get_snapshot().reminders[0].reminder.title,"B 创建");
}

#[test]
fn persisted_legacy_state_migrates_without_changing_device_identity_or_preferences() {
    let d=TestDevice::new(); let store=JsonFileStore::new(d.dir.join("state.json")); let state=store.load().unwrap();
    let id=state.profile.device_id.clone(); let mut json=serde_json::to_value(state).unwrap();
    for key in ["device_sync","notification_receipts","delivered_snoozes","peer_reminder_versions"] { json.as_object_mut().unwrap().remove(key); }
    std::fs::write(store.path(),serde_json::to_vec(&json).unwrap()).unwrap();
    let restarted=DearPingService::new(Arc::new(store),Arc::new(NoopSyncTransport)).unwrap();
    assert_eq!(restarted.get_snapshot().profile.device_id,id); assert!(!restarted.get_snapshot().device_sync.enabled);
}

#[test]
fn stale_popup_click_does_not_acknowledge_the_next_message() {
    let(a,b)=pair(); a.ping("旧弹窗"); a.ping("新弹窗"); exchange(&a,&b);
    let old=b.svc.get_active_popup().unwrap(); a.svc.acknowledge_popup().unwrap(); exchange(&a,&b);
    assert_eq!(b.svc.get_active_popup().unwrap().message,"新弹窗");
    b.svc.acknowledge_popup_for(Some(crate::domain::NotificationRef{id:old.id.clone(),occurrence_key:old.occurrence_key.clone()})).unwrap();
    b.svc.snooze_popup_for(Some(10),Some(crate::domain::NotificationRef{id:old.id,occurrence_key:old.occurrence_key})).unwrap();
    assert_eq!(b.svc.get_active_popup().unwrap().message,"新弹窗");
}

#[test]
fn receipt_storage_failure_keeps_message_open_and_unread() {
    struct FailingStore { value:Mutex<PersistedState>,fail:std::sync::atomic::AtomicBool }
    impl StateStore for FailingStore {
        fn load(&self)->Result<PersistedState,crate::storage::StorageError>{Ok(self.value.lock().unwrap().clone())}
        fn save(&self,state:&PersistedState)->Result<(),crate::storage::StorageError>{
            if self.fail.load(std::sync::atomic::Ordering::SeqCst){return Err(crate::storage::StorageError::Io(std::io::Error::other("disk full")));}
            *self.value.lock().unwrap()=state.clone();Ok(())
        }
    }
    let store=Arc::new(FailingStore{value:Mutex::new(PersistedState::new_default()),fail:std::sync::atomic::AtomicBool::new(false)});
    let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    svc.send_instant_ping(SendInstantPingInput{content:"保留未读".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    store.fail.store(true,std::sync::atomic::Ordering::SeqCst);
    assert!(svc.acknowledge_popup().is_err()); assert!(svc.get_active_popup().is_some());
    assert!(svc.get_snapshot().instant_pings[0].acknowledged_at_ms.is_none());
    assert!(store.load().unwrap().notification_receipts.is_empty());
    store.fail.store(false,std::sync::atomic::Ordering::SeqCst);
    svc.acknowledge_popup().unwrap();assert!(svc.get_active_popup().is_none());
}

#[test]
fn snoozed_once_reminder_can_fire_after_its_initial_delivery() {
    let d=TestDevice::new(); let target=Local::now();
    d.svc.create_reminder(CreateReminderInput{title:"一次提醒".into(),target_contact_id:"self".into(),schedule:ScheduleRule::Once{date:target.format("%Y-%m-%d").to_string(),time:target.format("%H:%M").to_string()}}).unwrap();
    d.svc.tick_scheduler();assert!(d.svc.get_active_popup().is_some());
    let snoozed = d.svc.snooze_popup(Some(5)).unwrap();
    assert_eq!(snoozed.history[0].kind, HistoryKind::Once);
    assert_eq!(snoozed.history[0].status, HistoryStatus::Snoozed);
    {let mut i=d.svc.inner.lock().unwrap();let now=Utc::now().timestamp_millis();i.persisted.notification_receipts[0].snoozed_until_ms=Some(now-1);}
    d.svc.tick_scheduler();assert!(d.svc.get_active_popup().unwrap().is_snooze_followup);
    let acknowledged = d.svc.acknowledge_popup().unwrap();
    assert_eq!(acknowledged.history[0].kind, HistoryKind::Once);
    assert_eq!(acknowledged.history[0].status, HistoryStatus::Acknowledged);
}

#[test]
fn late_preview_action_leaves_the_real_reminder_unread() {
    let device = TestDevice::new();
    let now = Local::now();
    let state = device.svc.create_reminder(CreateReminderInput {
        title: "Real reminder".into(), target_contact_id: "self".into(),
        schedule: ScheduleRule::Once { date: now.format("%Y-%m-%d").to_string(), time: now.format("%H:%M").to_string() },
    }).unwrap();
    let id = state.reminders[0].reminder.id.clone();
    device.svc.tick_scheduler();
    let active = device.svc.get_active_popup().unwrap();
    let preview = device.svc.trigger_preview_popup(Some(id));
    let expected = crate::domain::NotificationRef { id: preview.id, occurrence_key: preview.occurrence_key };
    device.svc.acknowledge_popup_for(Some(expected.clone())).unwrap();
    let after = device.svc.acknowledge_popup_for(Some(expected)).unwrap();
    assert_eq!(after.active_popup.as_ref().map(|popup| &popup.id), Some(&active.id));
    assert!(after.history.iter().all(|entry| entry.status != HistoryStatus::Acknowledged));
}

#[test]
fn an_old_once_receipt_does_not_disable_a_rescheduled_occurrence() {
    let device = TestDevice::new();
    let schedule = |time: chrono::DateTime<Local>| ScheduleRule::Once {
        date: time.format("%Y-%m-%d").to_string(), time: time.format("%H:%M").to_string(),
    };
    let create = |rule| device.svc.create_reminder(CreateReminderInput {
        title: "One time".into(), target_contact_id: "self".into(), schedule: rule,
    });
    let now = Local::now();
    assert_eq!(create(schedule(now - chrono::Duration::days(1))).unwrap_err(), "once_time_in_past");
    let id = create(schedule(now)).unwrap().reminders[0].reminder.id.clone();
    device.svc.tick_scheduler();
    device.svc.acknowledge_popup().unwrap();
    let update = |rule| device.svc.update_reminder(UpdateReminderInput {
        id: id.clone(), title: "New occurrence".into(), target_contact_id: "self".into(), schedule: rule,
    });
    assert_eq!(update(schedule(now - chrono::Duration::days(1))).unwrap_err(), "once_time_in_past");
    update(schedule(now + chrono::Duration::hours(1))).unwrap();
    let mut inner = device.svc.inner.lock().unwrap();
    reconcile_receipts(&mut inner, Utc::now().timestamp_millis());
    assert!(inner.persisted.reminders[0].enabled);
    assert!(inner.persisted.reminders[0].last_fired_slot.is_none());
}

#[test]
fn a_new_daily_delivery_keeps_the_earlier_slotted_snooze() {
    let device = TestDevice::new();
    let second = Local::now();
    let first = second - chrono::Duration::minutes(5);
    let slot = |time: chrono::DateTime<Local>| time.format("%Y-%m-%d %H:%M").to_string();
    let state = device.svc.create_reminder(CreateReminderInput {
        title: "Two daily slots".into(), target_contact_id: "self".into(),
        schedule: ScheduleRule::Daily { times: vec![first.format("%H:%M").to_string(), second.format("%H:%M").to_string()] },
    }).unwrap();
    let id = state.reminders[0].reminder.id.clone();
    {
        let mut inner = device.svc.inner.lock().unwrap();
        inner.persisted.notification_receipts.push(device_sync::NotificationReceipt {
            ref_id: id, source_kind: PopupSourceKind::ScheduledReminder, occurrence_key: Some(slot(first)),
            status: ReceiptStatus::Snoozed, timestamp_ms: first.timestamp_millis(),
            snoozed_until_ms: Some((second + chrono::Duration::minutes(5)).timestamp_millis()),
        });
    }
    device.svc.tick_scheduler();
    assert_eq!(device.svc.get_active_popup().unwrap().occurrence_key, Some(slot(second)));
    device.svc.acknowledge_popup().unwrap();
    {
        let mut inner = device.svc.inner.lock().unwrap();
        inner.persisted.notification_receipts[0].snoozed_until_ms = Some(Utc::now().timestamp_millis() - 1);
    }
    device.svc.tick_scheduler();
    let popup = device.svc.get_active_popup().unwrap();
    assert!(popup.is_snooze_followup);
    assert_eq!(popup.occurrence_key, Some(slot(first)));
}

#[test]
fn acknowledging_or_snoozing_a_preview_does_not_write_history_or_receipts() {
    let device = TestDevice::new();
    device.svc.trigger_preview_popup(None);
    assert!(device.svc.acknowledge_popup().unwrap().history.is_empty());
    device.svc.trigger_preview_popup(None);
    assert!(device.svc.snooze_popup(Some(5)).unwrap().history.is_empty());
    assert!(device.svc.inner.lock().unwrap().persisted.notification_receipts.is_empty());
}

#[test]
fn remote_snooze_is_a_receipt_even_if_legacy_sender_records_have_due_times() {
    let (a, b) = pair();
    let contact_id = "partner-default";
    let pairing_secret = "DP-REMOTE-SNOOZE-RECEIPT";
    a.svc.upsert_contact(UpsertContactInput {
        id: Some(contact_id.into()), name: "Peer".into(), relation: RelationKind::Partner,
        avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: pairing_secret.into(),
    }).unwrap();
    let outgoing = a.svc.send_instant_ping(SendInstantPingInput {
        content: "Sent ping".into(), target_contact_id: contact_id.into(), ..Default::default()
    }).unwrap().instant_pings[0].id.clone();
    let reminder = a.svc.create_reminder(CreateReminderInput {
        title: "Sent reminder".into(), target_contact_id: contact_id.into(),
        schedule: ScheduleRule::Once { date: "2035-01-01".into(), time: "08:00".into() },
    }).unwrap().reminders[0].reminder.id.clone();
    let occurrence = "2035-01-01 08:00";
    let past_due = Utc::now().timestamp_millis() - 1;
    for (id, source_kind, slot) in [(&outgoing, PopupSourceKind::InstantPing, None),
        (&reminder, PopupSourceKind::ScheduledReminder, Some(occurrence.into()))] {
        a.svc.handle_sync_inbound(SyncInbound::LiveEvent {
            contact_id: contact_id.into(), room_id: derive_room_keys(pairing_secret).unwrap().room_id,
            event: WireLiveEvent::Snooze {
                sender_user_id: None, ref_id: id.clone(), source_kind: Some(source_kind), occurrence_key: slot,
                responder_name: "Peer".into(), snoozed_until_ms: past_due, snooze_minutes: Some(5),
            },
        });
    }
    let assert_sender_state = |svc: &DearPingService| {
        svc.tick_scheduler();
        let state = svc.get_snapshot();
        assert!(state.active_popup.is_none());
        assert!(state.instant_pings[0].snoozed_until_ms.is_none());
        assert!(state.reminders[0].reminder.snoozed_until_ms.is_none());
        assert!(state.reminders[0].reminder.enabled);
        for id in [&outgoing, &reminder] {
            assert!(state.history.iter().any(|row| row.ref_id == *id && row.status == HistoryStatus::Snoozed));
        }
    };
    assert_sender_state(&a.svc);

    let mut legacy = a.wire();
    for record in &mut legacy.records {
        match &mut record.value {
            Some(DeviceValue::Ping(ping)) if ping.id == outgoing => ping.snoozed_until_ms = Some(past_due),
            Some(DeviceValue::Reminder(row)) if row.reminder.id == reminder => row.reminder.snoozed_until_ms = Some(past_due),
            _ => {}
        }
    }
    b.accept(legacy);
    assert_sender_state(&b.svc);

    let store = Arc::new(JsonFileStore::new(a.dir.join("state.json")));
    let mut saved = store.load().unwrap();
    saved.instant_pings[0].snoozed_until_ms = Some(past_due);
    saved.reminders[0].snoozed_until_ms = Some(past_due);
    let mut popup = a.svc.trigger_preview_popup(Some(reminder.clone()));
    popup.id = reminder.clone();
    popup.is_preview = false;
    popup.is_snooze_followup = true;
    popup.occurrence_key = Some(occurrence.into());
    saved.pending_popups.push(popup.clone());
    popup.id = outgoing.clone();
    popup.source_kind = PopupSourceKind::InstantPing;
    popup.occurrence_key = None;
    saved.open_notification = Some(popup);
    store.save(&saved).unwrap();
    let restarted = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    restarted.handle_sync_inbound(SyncInbound::DeviceSnapshot(b.wire()));
    restarted.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
    assert_sender_state(&restarted);
    let saved = store.load().unwrap();
    assert!(saved.pending_popups.is_empty() && saved.open_notification.is_none());
    assert_eq!(saved.notification_receipts.len(), 2);
}

#[test]
fn reply_to_once_reminder_keeps_its_occurrence_in_once_history() {
    let device = TestDevice::new();
    let target = Local::now();
    device.svc.create_reminder(CreateReminderInput {
        title: "Once reminder".into(), target_contact_id: "self".into(),
        schedule: ScheduleRule::Once { date: target.format("%Y-%m-%d").to_string(), time: target.format("%H:%M").to_string() },
    }).unwrap();
    device.svc.tick_scheduler();
    let popup = device.svc.get_active_popup().unwrap();
    let state = device.svc.reply_popup("Reply".into()).unwrap();
    assert!(state.history.iter().any(|row| row.ref_id == popup.id && row.kind == HistoryKind::Once && row.detail == "已回复"));
    assert_eq!(state.active_popup.unwrap().reply_to_message.as_deref(), Some("Once reminder"));
}

#[test]
fn recovered_reply_quote_refreshes_active_and_queued_popups_without_replay() {
    let (a, b) = pair();
    for message in ["First reply", "Second reply"] {
        a.svc.send_instant_ping(SendInstantPingInput {
            content: message.into(), target_contact_id: "self".into(),
            reply_to_id: Some("original".into()), reply_to_message: Some("Quoted text".into()),
        }).unwrap();
    }
    let complete = a.wire();
    let mut legacy = complete.clone();
    for record in &mut legacy.records {
        if let Some(DeviceValue::Ping(ping)) = record.value.as_mut() {
            ping.reply_to_id = None;
            ping.reply_to_message = None;
        }
    }
    b.accept(legacy);
    let active = b.svc.get_active_popup().unwrap();
    assert!(active.reply_to_message.is_none());
    let mut events = b.svc.subscribe();

    b.accept(complete);
    let refreshed = b.svc.get_active_popup().unwrap();
    assert_eq!(refreshed.id, active.id);
    assert_eq!(refreshed.header_label, "回复 Quoted text");
    assert_eq!(refreshed.reply_to_message.as_deref(), Some("Quoted text"));
    while let Ok(event) = events.try_recv() { assert!(!matches!(event, ServiceEvent::PopupTriggered(_))); }
    let next = b.svc.acknowledge_popup().unwrap().active_popup.unwrap();
    assert_ne!(next.id, active.id);
    assert_eq!(next.reply_to_message.as_deref(), Some("Quoted text"));
}

#[test]
fn quick_send_rejects_unavailable_recipients_before_writing_messages_or_history() {
    let device = TestDevice::new();
    let ping = |target: &str| SendInstantPingInput { content: "Quick ping".into(), target_contact_id: target.into(), ..Default::default() };
    for target in ["partner-default", "deleted-contact"] {
        assert_eq!(device.svc.send_quick_ping(ping(target)).unwrap_err(), "quick_send_recipient_unavailable");
    }
    let peer = TestDevice::new();
    device.svc.send_contact_request(SendContactRequestInput {
        contact_id: Some("partner-default".into()), name: "Pending contact".into(), relation: RelationKind::Partner,
        friend_code: peer.svc.get_snapshot().profile.friend_code,
    }).unwrap();
    assert_eq!(device.svc.send_quick_ping(ping("partner-default")).unwrap_err(), "quick_send_recipient_unavailable");
    let state = device.svc.get_snapshot();
    assert!(state.instant_pings.is_empty() && state.history.is_empty());
    assert!(device.svc.send_quick_ping(ping("self")).unwrap().active_popup.is_some());
}

#[test]
fn retained_legacy_membership_can_resume_enrolled_devices_but_cannot_confirm_enrollment() {
    let (a, b) = pair();
    let mut legacy = a.wire();
    legacy.records.clear();
    legacy.membership_only = true;

    b.svc.handle_sync_inbound(SyncInbound::DeviceSyncStarted);
    b.accept(legacy.clone());
    assert!(!b.svc.get_snapshot().device_sync.ready);
    b.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
    assert!(b.svc.get_snapshot().device_sync.ready);

    let joiner = TestDevice::new();
    let code = a.svc.create_my_device_code("A".into()).unwrap();
    joiner.svc.join_my_devices(code, "Joining".into()).unwrap();
    joiner.accept(legacy);
    joiner.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
    assert!(joiner.svc.get_snapshot().device_sync.joining);
    assert!(!joiner.svc.get_snapshot().device_sync.ready);
}

#[test]
fn shared_peer_reminder_version_rejects_older_contact_snapshot() {
    let(a,b)=pair(); let source=TestDevice::new();
    a.svc.upsert_contact(UpsertContactInput { id: Some("partner-default".into()), name: "Peer".into(), relation: RelationKind::Partner,
        avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: "DP-TEST-ONLY-LOCAL".into() }).unwrap();
    exchange(&a,&b);
    source.svc.create_reminder(CreateReminderInput{title:"较新内容".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).unwrap();
    let persisted=JsonFileStore::new(source.dir.join("state.json")).load().unwrap();
    // Install a paired contact only for constructing its retained wire state.
    let mut persisted=persisted;persisted.contacts.iter_mut().find(|c|c.id=="partner-default").unwrap().pairing_secret="DP-TEST-ONLY-LOCAL".into();
    let(_,wire)=build_room_state_for_contact(&persisted,"partner-default").unwrap();
    let mut old=wire.clone();old.reminders[0].title="过期内容".into();for version in old.reminder_versions.values_mut(){version.counter=version.counter.saturating_sub(1);}
    a.svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:derive_room_keys("DP-TEST-ONLY-LOCAL").unwrap().room_id,contact_id:"partner-default".into(),snapshot:wire});exchange(&a,&b);
    b.svc.handle_sync_inbound(SyncInbound::StateSnapshot{room_id:derive_room_keys("DP-TEST-ONLY-LOCAL").unwrap().room_id,contact_id:"partner-default".into(),snapshot:old});
    assert_eq!(b.svc.get_snapshot().reminders[0].reminder.title,"较新内容");
}

#[test]
fn joining_hellos_do_not_skip_established_identity_catch_up() {
    let a=TestDevice::new();let b=TestDevice::new();let code=device_sync::generate_device_code();
    a.svc.join_my_devices(code.clone(),"A".into()).unwrap();b.svc.join_my_devices(code,"B".into()).unwrap();
    exchange(&a,&b);
    assert!(a.svc.get_snapshot().device_sync.joining);assert!(!a.svc.get_snapshot().device_sync.ready);
    assert!(b.svc.get_snapshot().device_sync.joining);assert!(!b.svc.get_snapshot().device_sync.ready);
}

#[test]
fn first_pairing_waits_for_existing_device_to_acknowledge_membership() {
    let a=TestDevice::new();let b=TestDevice::new();
    let code=a.svc.create_my_device_code("A".into()).unwrap();let old=a.wire();
    b.svc.join_my_devices(code,"B".into()).unwrap();b.accept(old);
    b.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
    assert!(b.svc.get_snapshot().device_sync.joining);
    assert!(!b.svc.get_snapshot().device_sync.ready);
    exchange(&a,&b);assert!(b.svc.get_snapshot().device_sync.ready);
}

#[test]
fn unread_once_popup_survives_process_restart_and_read_state_still_suppresses_it() {
    let d=TestDevice::new();let target=Local::now();
    d.svc.create_reminder(CreateReminderInput{title:"重启后仍未读".into(),target_contact_id:"self".into(),schedule:ScheduleRule::Once{date:target.format("%Y-%m-%d").to_string(),time:target.format("%H:%M").to_string()}}).unwrap();
    d.svc.tick_scheduler();assert!(d.svc.get_active_popup().is_some());
    let restart=||DearPingService::new(Arc::new(JsonFileStore::new(d.dir.join("state.json"))),Arc::new(NoopSyncTransport)).unwrap();
    let svc=restart();svc.tick_scheduler();assert_eq!(svc.get_active_popup().unwrap().message,"重启后仍未读");
    svc.acknowledge_popup().unwrap();let svc=restart();svc.tick_scheduler();assert!(svc.get_active_popup().is_none());
}

#[test]
fn joining_preserves_distinct_existing_contacts_with_colliding_default_ids() {
    let a=TestDevice::new();let b=TestDevice::new();
    let contact=|name:&str,secret:&str|UpsertContactInput{id:Some("partner-default".into()),name:name.into(),relation:RelationKind::Partner,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:secret.into()};
    a.svc.upsert_contact(contact("甲","DP-LOCAL-A")).unwrap();b.svc.upsert_contact(contact("乙","DP-LOCAL-B")).unwrap();
    b.svc.create_reminder(CreateReminderInput{title:"乙的提醒".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).unwrap();
    b.svc.handle_sync_inbound(SyncInbound::LiveEvent {
        contact_id: "partner-default".into(), room_id: derive_room_keys("DP-LOCAL-B").unwrap().room_id,
        event: WireLiveEvent::InstantPing {
            sender_user_id: None, sender_device_id: "preceding-contact".into(), sender_name: "乙".into(),
            sender_avatar_id: "girl_warm".into(), sender_custom_avatar_url: None, sender_animated_avatar_url: None,
            ping: WireInstantPing { id: "before-enrollment".into(), content: "Prior conversation".into(), created_at_ms: Utc::now().timestamp_millis(),
                reply_to_id: None, reply_to_message: None },
        },
    });
    let code=a.svc.create_my_device_code("A".into()).unwrap();b.svc.join_my_devices(code,"B".into()).unwrap();exchange(&a,&b);
    for d in [&a,&b] {
        let state=d.svc.get_snapshot();
        let target=state.contacts.iter().find(|c|c.name=="乙").unwrap();
        assert_eq!(state.contacts.iter().filter(|c|!c.is_self).count(),2);
        assert_eq!(state.reminders[0].reminder.target_contact_id,target.id);
    }
    let state = b.svc.get_snapshot();
    let original_contact = state.contacts.iter().find(|contact| contact.name == "乙").unwrap();
    assert_eq!(state.active_popup.unwrap().origin_contact_id.as_deref(), Some(original_contact.id.as_str()));
    let after = b.svc.reply_popup("After enrollment".into()).unwrap();
    assert_eq!(after.instant_pings[0].target_contact_id, original_contact.id);
}

#[test]
fn moving_a_reminder_leaves_a_durable_cancellation_in_the_former_recipient_room() {
    let sender = TestDevice::new();
    let recipient = TestDevice::new();
    let secret = "DP-TEST-MOVE-REMINDER";
    for device in [&sender, &recipient] {
        device.svc.upsert_contact(UpsertContactInput {
            id: Some("partner-default".into()), name: "Peer".into(), relation: RelationKind::Partner,
            avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: secret.into(),
        }).unwrap();
    }
    let schedule = ScheduleRule::Daily { times: vec!["12:00".into()] };
    let state = sender.svc.create_reminder(CreateReminderInput {
        title: "Move between rooms".into(), target_contact_id: "partner-default".into(), schedule,
    }).unwrap();
    let id = state.reminders[0].reminder.id.clone();
    let store = JsonFileStore::new(sender.dir.join("state.json"));
    let deliver = || {
        let (room, snapshot) = build_room_state_for_contact(&store.load().unwrap(), "partner-default").unwrap();
        recipient.svc.handle_sync_inbound(SyncInbound::StateSnapshot {
            contact_id: "partner-default".into(), room_id: room.room_id, snapshot,
        });
    };
    deliver();
    assert_eq!(recipient.svc.get_snapshot().reminders[0].reminder.id, id);
    sender.svc.patch_reminder(PatchReminderInput {
        id: id.clone(), title: None, schedule: None, target_contact_id: Some("self".into()),
        expected_target_contact_id: Some("partner-default".into()),
    }).unwrap();
    deliver();
    assert!(recipient.svc.get_snapshot().reminders.is_empty());
    let moved = store.load().unwrap();
    assert!(moved.reminder_scope_tombstones["partner-default"].contains_key(&id));
    assert_eq!(sender.svc.patch_reminder(PatchReminderInput {
        id: id.clone(), title: Some("Stale edit".into()), schedule: None, target_contact_id: None,
        expected_target_contact_id: Some("partner-default".into()),
    }).unwrap_err(), "reminder_recipient_changed");
    sender.svc.patch_reminder(PatchReminderInput {
        id: id.clone(), title: None, schedule: None, target_contact_id: Some("partner-default".into()),
        expected_target_contact_id: Some("self".into()),
    }).unwrap();
    deliver();
    assert_eq!(recipient.svc.get_snapshot().reminders[0].reminder.id, id);
}

#[test]
fn peer_once_receipts_follow_the_reminder_category_and_reschedule_closes_old_popup() {
    let sender = TestDevice::new();
    let recipient = TestDevice::new();
    for device in [&sender, &recipient] {
        device.svc.upsert_contact(UpsertContactInput {
            id: Some("partner-default".into()), name: "Peer".into(), relation: RelationKind::Partner,
            avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: "DP-TEST-RESCHEDULE-ONCE".into(),
        }).unwrap();
    }
    let once = |target: chrono::DateTime<Local>| ScheduleRule::Once {
        date: target.format("%Y-%m-%d").to_string(), time: target.format("%H:%M").to_string(),
    };
    let now = Local::now();
    let state = sender.svc.create_reminder(CreateReminderInput {
        title: "Original schedule".into(), target_contact_id: "partner-default".into(), schedule: once(now),
    }).unwrap();
    let id = state.reminders[0].reminder.id.clone();
    let publish = || {
        let (room, snapshot) = build_room_state_for_contact(&sender.svc.inner.lock().unwrap().persisted, "partner-default").unwrap();
        recipient.svc.handle_sync_inbound(SyncInbound::StateSnapshot { contact_id: "partner-default".into(), room_id: room.room_id, snapshot });
    };
    publish();
    recipient.svc.tick_scheduler();
    let first = recipient.svc.get_active_popup().unwrap();
    assert_eq!(first.id, id);
    sender.svc.patch_reminder(PatchReminderInput {
        id: id.clone(), title: Some("Rescheduled".into()), schedule: Some(once(now + chrono::Duration::hours(1))),
        target_contact_id: None, expected_target_contact_id: Some("partner-default".into()),
    }).unwrap();
    publish();
    assert!(recipient.svc.get_active_popup().is_none());

    let room_id = derive_room_keys("DP-TEST-RESCHEDULE-ONCE").unwrap().room_id;
    let occurrence = (now + chrono::Duration::hours(1)).format("%Y-%m-%d %H:%M").to_string();
    let now_ms = Utc::now().timestamp_millis();
    for (event, status) in [
        (WireLiveEvent::Snooze {
            sender_user_id: None, ref_id: id.clone(), source_kind: Some(PopupSourceKind::ScheduledReminder),
            occurrence_key: Some(occurrence.clone()), responder_name: "Peer".into(),
            snoozed_until_ms: now_ms + 300_000, snooze_minutes: Some(5),
        }, HistoryStatus::Snoozed),
        (WireLiveEvent::Ack {
            sender_user_id: None, ref_id: id.clone(), source_kind: Some(PopupSourceKind::ScheduledReminder),
            occurrence_key: Some(occurrence), responder_name: "Peer".into(), timestamp_ms: now_ms,
        }, HistoryStatus::Acknowledged),
    ] {
        sender.svc.handle_sync_inbound(SyncInbound::LiveEvent { contact_id: "partner-default".into(), room_id: room_id.clone(), event });
        let state = sender.svc.get_snapshot();
        assert_eq!(state.history[0].status, status);
        assert_eq!(state.history[0].kind, HistoryKind::Once);
        assert!(state.active_popup.is_none());
    }
}

#[test]
fn dnd_syncs_between_my_devices_while_other_preferences_stay_local() {
    let(a,b)=pair();
    let mut prefs=a.svc.get_snapshot().preferences;
    prefs.dnd_enabled=true; prefs.auto_expand_popup=false; prefs.theme_mode=crate::domain::ThemeMode::Dark;
    a.svc.update_preferences(prefs).unwrap(); exchange(&a,&b);
    let sb=b.svc.get_snapshot();
    assert!(sb.preferences.dnd_enabled);
    assert!(sb.contacts.iter().find(|c| c.is_self).unwrap().remote_dnd_enabled);
    assert!(sb.preferences.auto_expand_popup); assert_eq!(sb.preferences.theme_mode,crate::domain::ThemeMode::System);
    // Messages wait while DND is on, and turning it off on the other computer releases them here.
    a.ping("勿扰期间"); exchange(&a,&b);
    assert!(b.svc.get_active_popup().is_none());
    let mut prefs=b.svc.get_snapshot().preferences; prefs.dnd_enabled=false; b.svc.update_preferences(prefs).unwrap(); exchange(&a,&b);
    assert!(!a.svc.get_snapshot().preferences.dnd_enabled);
    assert_eq!(a.svc.get_active_popup().unwrap().message,"勿扰期间");
    assert!(!a.svc.get_snapshot().preferences.auto_expand_popup);
}

#[test]
fn profile_without_dnd_from_older_device_keeps_local_dnd() {
    let(a,b)=pair();
    let mut prefs=b.svc.get_snapshot().preferences; prefs.dnd_enabled=true; b.svc.update_preferences(prefs).unwrap(); exchange(&a,&b);
    a.svc.update_profile(UpdateProfileInput{display_name:"旧版改名".into(),avatar_id:"xiaobai".into(),custom_avatar_url:None}).unwrap();
    let mut wire=a.wire();
    for record in &mut wire.records { if let Some(DeviceValue::Profile(p))=&mut record.value { p.dnd_enabled=None; } }
    b.accept(wire);
    let sb=b.svc.get_snapshot();
    assert_eq!(sb.profile.display_name,"旧版改名"); assert!(sb.preferences.dnd_enabled);
}

#[test]
fn patching_local_preferences_preserves_a_concurrently_synced_dnd_change() {
    let(a,b)=pair();
    // B has rendered the old DND=false state, then A changes it before B's click is handled.
    let stale_local_patch=PreferencesPatch{theme_mode:Some(crate::domain::ThemeMode::Dark),..Default::default()};
    a.svc.patch_preferences(PreferencesPatch{dnd_enabled:Some(true),..Default::default()}).unwrap();exchange(&a,&b);
    assert!(b.svc.get_snapshot().preferences.dnd_enabled);
    let changed=b.svc.patch_preferences(stale_local_patch).unwrap();
    assert_eq!(changed.preferences.theme_mode,crate::domain::ThemeMode::Dark);
    assert!(changed.preferences.dnd_enabled);
    assert!(changed.contacts.iter().find(|c|c.is_self).unwrap().remote_dnd_enabled);
    exchange(&a,&b);assert!(a.svc.get_snapshot().preferences.dnd_enabled);
    a.ping("Queued while DND is on");exchange(&a,&b);assert!(b.svc.get_active_popup().is_none());
    b.svc.patch_preferences(PreferencesPatch{auto_expand_popup:Some(false),..Default::default()}).unwrap();
    assert!(b.svc.get_snapshot().preferences.dnd_enabled);
    b.svc.patch_preferences(PreferencesPatch{dnd_enabled:Some(false),..Default::default()}).unwrap();exchange(&a,&b);
    assert!(!a.svc.get_snapshot().preferences.dnd_enabled);
    assert_eq!(b.svc.get_active_popup().unwrap().message,"Queued while DND is on");
    assert!(!b.svc.get_snapshot().preferences.auto_expand_popup);
}

#[test]
fn preferences_patch_rejects_unknown_fields_and_wrong_types() {
    for json in [r#"{"dnd_enabled":"false"}"#,r#"{"theme_mode":"unsupported"}"#,r#"{"unrecognized":true}"#] {
        assert!(serde_json::from_str::<PreferencesPatch>(json).is_err());
    }
    let patch:PreferencesPatch=serde_json::from_str(r#"{"auto_expand_popup":false}"#).unwrap();
    assert!(patch.dnd_enabled.is_none());assert_eq!(patch.auto_expand_popup,Some(false));
}

#[test]
fn default_preview_popup_uses_unified_copy() {
    let(a,_b)=pair();
    let preview=a.svc.trigger_preview_popup(None);
    assert_eq!(preview.message,"记得喝水！");
    assert!(preview.is_default_preview);
    let created = a.svc.create_reminder(CreateReminderInput { title: preview.message.clone(),
        target_contact_id: "self".into(), schedule: ScheduleRule::Daily { times: vec!["08:00".into()] } }).unwrap();
    let id = created.reminders.iter().find(|r| r.reminder.title == preview.message).unwrap().reminder.id.clone();
    let own_preview = a.svc.trigger_preview_popup(Some(id));
    assert!(own_preview.is_preview);
    assert!(!own_preview.is_default_preview);
    let legacy = serde_json::to_value(own_preview).unwrap();
    assert!(legacy.get("is_default_preview").is_none());
    assert!(!serde_json::from_value::<PopupPayload>(legacy).unwrap().is_default_preview);
}

#[test]
fn failed_preferences_patch_rolls_back_before_the_next_patch_is_saved() {
    use std::sync::atomic::{AtomicBool,Ordering};
    struct FailingStore { value:Mutex<PersistedState>, fail:AtomicBool }
    impl StateStore for FailingStore {
        fn load(&self)->Result<PersistedState,crate::storage::StorageError>{Ok(self.value.lock().unwrap().clone())}
        fn save(&self,state:&PersistedState)->Result<(),crate::storage::StorageError>{
            if self.fail.load(Ordering::SeqCst) { return Err(crate::storage::StorageError::Io(std::io::Error::other("disk full"))); }
            *self.value.lock().unwrap()=state.clone();Ok(())
        }
    }
    let store=Arc::new(FailingStore{value:Mutex::new(PersistedState::new_default()),fail:AtomicBool::new(false)});
    let svc=DearPingService::new(store.clone(),Arc::new(NoopSyncTransport)).unwrap();
    svc.patch_preferences(PreferencesPatch{dnd_enabled:Some(true),..Default::default()}).unwrap();
    svc.send_instant_ping(SendInstantPingInput{content:"Keep queued".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
    store.fail.store(true,Ordering::SeqCst);
    assert!(svc.patch_preferences(PreferencesPatch{theme_mode:Some(crate::domain::ThemeMode::Dark),dnd_enabled:Some(false),..Default::default()}).is_err());
    let failed=svc.get_snapshot();assert!(failed.preferences.dnd_enabled);
    assert_eq!(failed.preferences.theme_mode,crate::domain::ThemeMode::System);
    assert!(failed.contacts.iter().find(|c|c.is_self).unwrap().remote_dnd_enabled);assert!(failed.active_popup.is_none());
    store.fail.store(false,Ordering::SeqCst);
    let next=svc.patch_preferences(PreferencesPatch{language:Some(crate::domain::AppLanguage::En),..Default::default()}).unwrap();
    assert_eq!(next.preferences.language,crate::domain::AppLanguage::En);
    assert!(next.preferences.dnd_enabled);assert_eq!(next.preferences.theme_mode,crate::domain::ThemeMode::System);
    assert_eq!(store.load().unwrap().preferences.theme_mode,crate::domain::ThemeMode::System);
    let resumed=svc.patch_preferences(PreferencesPatch{dnd_enabled:Some(false),..Default::default()}).unwrap();
    assert_eq!(resumed.active_popup.unwrap().message,"Keep queued");
}

#[test]
fn unpairing_is_shared_permanent_and_old_contact_snapshots_cannot_restore_it() {
    let(a,b)=pair();
    let input=|id:Option<String>,name:&str,secret:&str|UpsertContactInput{id,name:name.into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:secret.into()};
    a.svc.upsert_contact(input(Some("partner-default".into()),"Peer","old-pairing-code")).unwrap();
    a.svc.upsert_contact(input(None,"Same room duplicate","old-pairing-code")).unwrap();
    a.svc.upsert_contact(input(None,"Unrelated peer","another-pairing-code")).unwrap();
    a.svc.create_reminder(CreateReminderInput{title:"Old contact reminder".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).unwrap();
    exchange(&a,&b);let mut stale=b.wire();let history=a.svc.get_snapshot().history.len();
    a.svc.delete_contact("partner-default").unwrap();exchange(&a,&b);
    for device in [&a,&b] {
        let snapshot=device.svc.get_snapshot();
        assert!(!snapshot.contacts.iter().any(|c|c.name=="Peer"||c.name=="Same room duplicate"));
        assert!(snapshot.contacts.iter().any(|c|c.name=="Unrelated peer"));
        assert!(snapshot.reminders.is_empty());
        assert!(device.svc.upsert_contact(input(None,"Rejected","old-pairing-code")).unwrap_err().contains("pairing_code_revoked"));
    }
    for record in &mut stale.records { record.version.counter=u64::MAX; }
    a.accept(stale);assert!(!a.svc.get_snapshot().contacts.iter().any(|c|c.name=="Peer"));
    assert!(a.svc.get_snapshot().history.len()>=history);
    a.svc.upsert_contact(input(None,"New pairing","brand-new-pairing-code")).unwrap();
    assert!(a.svc.get_snapshot().contacts.iter().any(|c|c.name=="New pairing"));
}

#[test]
fn failed_unpair_rolls_back_contacts_reminders_and_revocation_control() {
    struct BrokenStore(PersistedState);
    impl StateStore for BrokenStore {
        fn load(&self)->Result<PersistedState,crate::storage::StorageError>{Ok(self.0.clone())}
        fn save(&self,_:&PersistedState)->Result<(),crate::storage::StorageError>{Err(crate::storage::StorageError::Io(std::io::Error::other("disk full")))}
    }
    let mut a=TestDevice::new();a.svc.upsert_contact(UpsertContactInput{id:Some("partner-default".into()),name:"Peer".into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:"rollback-code".into()}).unwrap();
    a.svc.create_reminder(CreateReminderInput{title:"Retain reminder".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).unwrap();
    let before=a.svc.inner.lock().unwrap().persisted.clone();a.svc.store=Arc::new(BrokenStore(before));
    assert!(a.svc.delete_contact("partner-default").is_err());
    assert!(a.svc.get_snapshot().contacts.iter().any(|c|c.id=="partner-default"));
    assert_eq!(a.svc.get_snapshot().reminders.len(),1);
    assert!(a.svc.inner.lock().unwrap().persisted.revoked_pairings.is_empty());
    assert!(a.tx.latest.lock().unwrap().as_ref().map_or(true,|wire|wire.revoked_pairings.is_empty()));
}

#[test]
fn history_delete_syncs_to_own_devices_and_cannot_be_undone_by_stale_rows() {
    let(a,b)=pair();a.ping("Preserve the actual message");exchange(&a,&b);
    let entry=a.svc.get_snapshot().history.iter().find(|h|h.title=="Preserve the actual message").unwrap().id.clone();
    a.svc.acknowledge_popup().unwrap();exchange(&a,&b);
    let mut stale=b.wire();let ping_count=a.svc.get_snapshot().instant_pings.len();
    let receipt_count=a.svc.inner.lock().unwrap().persisted.notification_receipts.len();
    a.svc.delete_history(entry.clone()).unwrap();exchange(&a,&b);
    assert!(!a.svc.get_snapshot().history.iter().any(|h|h.id==entry));assert!(!b.svc.get_snapshot().history.iter().any(|h|h.id==entry));
    for record in &mut stale.records { if record.key==format!("history:{entry}") {record.version.counter=u64::MAX;} }
    a.accept(stale);exchange(&a,&b);
    for device in [&a,&b] {
        let state=device.svc.get_snapshot();assert!(!state.history.iter().any(|h|h.id==entry));
        assert_eq!(state.instant_pings.len(),ping_count);assert!(state.instant_pings[0].acknowledged_at_ms.is_some());
        assert_eq!(device.svc.inner.lock().unwrap().persisted.notification_receipts.len(),receipt_count);
    }
    a.svc.delete_history(entry).unwrap();a.svc.delete_history("unknown-entry".into()).unwrap();
}

#[test]
fn deleting_an_unread_history_row_does_not_acknowledge_or_dismiss_the_message() {
    let a=TestDevice::new();a.ping("Still unread");
    let state=a.svc.get_snapshot();let id=state.history[0].id.clone();let popup=state.active_popup.unwrap().id;
    a.svc.delete_history(id).unwrap();assert_eq!(a.svc.get_active_popup().unwrap().id,popup);
    assert!(a.svc.get_snapshot().instant_pings[0].acknowledged_at_ms.is_none());
    a.svc.acknowledge_popup().unwrap();assert!(a.svc.get_snapshot().instant_pings[0].acknowledged_at_ms.is_some());
}

#[test]
fn failed_history_delete_restores_the_row_and_emits_no_tombstone() {
    struct BrokenStore(PersistedState);
    impl StateStore for BrokenStore {
        fn load(&self)->Result<PersistedState,crate::storage::StorageError>{Ok(self.0.clone())}
        fn save(&self,_:&PersistedState)->Result<(),crate::storage::StorageError>{Err(crate::storage::StorageError::Io(std::io::Error::other("disk full")))}
    }
    let(mut a,b)=pair();a.ping("Keep on disk failure");exchange(&a,&b);
    let id=a.svc.get_snapshot().history[0].id.clone();
    let before=a.svc.inner.lock().unwrap().persisted.clone();a.svc.store=Arc::new(BrokenStore(before));
    assert!(a.svc.delete_history(id.clone()).is_err());assert!(a.svc.get_snapshot().history.iter().any(|h|h.id==id));
    assert!(a.wire().records.iter().any(|r|r.key==format!("history:{id}")&&r.value.is_some()));
}

#[test]
fn editing_a_paired_contact_cannot_bypass_unpair_by_changing_or_clearing_the_code() {
    let a=TestDevice::new();
    let input=|secret:&str,name:&str|UpsertContactInput{id:Some("partner-default".into()),name:name.into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:secret.into()};
    a.svc.upsert_contact(input("old-secret","Peer")).unwrap();
    for code in ["new-secret",""] {
        assert_eq!(a.svc.upsert_contact(input(code,"Must not rename")).unwrap_err(),"pairing_change_requires_unpair");
        let peer=a.svc.get_snapshot().contacts.into_iter().find(|c|c.id=="partner-default").unwrap();
        assert_eq!(peer.name,"Peer");assert_eq!(peer.pairing_secret,"old-secret");
    }
    a.svc.upsert_contact(input("old-secret","Renamed")).unwrap();
    a.svc.delete_contact("partner-default").unwrap();
    let mut new_pair=input("new-secret","New peer");new_pair.id=None;a.svc.upsert_contact(new_pair).unwrap();
    assert!(a.svc.get_snapshot().contacts.iter().any(|c|c.name=="New peer"));
}

#[test]
fn late_reminder_only_snapshot_cannot_restore_work_for_an_unpaired_contact() {
    let(a,b)=pair();
    a.svc.upsert_contact(UpsertContactInput{id:Some("partner-default".into()),name:"Peer".into(),relation:RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:"late-reminder-room".into()}).unwrap();
    a.svc.create_reminder(CreateReminderInput{title:"Must stay stopped".into(),target_contact_id:"partner-default".into(),schedule:ScheduleRule::Daily{times:vec!["12:00".into()]}}).unwrap();
    exchange(&a,&b);let mut stale=b.wire();
    a.svc.delete_contact("partner-default").unwrap();exchange(&a,&b);
    stale.records.retain(|r|matches!(r.value,Some(DeviceValue::Reminder(_))));
    for record in &mut stale.records {record.version.counter=u64::MAX;}
    a.accept(stale);assert!(a.svc.get_snapshot().reminders.is_empty());
    assert!(!a.svc.get_snapshot().contacts.iter().any(|c|c.id=="partner-default"));
}

#[test]
fn reminder_queue_linked_devices_keep_edited_titles_and_do_not_replay_a_paused_occurrence() {
    let (a, b) = pair();
    a.svc.patch_preferences(PreferencesPatch { dnd_enabled: Some(true), ..Default::default() }).unwrap();
    let now = Local::now();
    let times = vec![now.format("%H:%M").to_string()];
    let created = a.svc.create_reminder(CreateReminderInput {
        title: "old".into(), target_contact_id: "self".into(), schedule: ScheduleRule::Daily { times },
    }).unwrap();
    let id = created.reminders[0].reminder.id.clone();
    exchange(&a, &b);
    a.svc.tick_scheduler_at(now);
    b.svc.tick_scheduler_at(now);
    a.svc.patch_reminder(PatchReminderInput { id: id.clone(), title: Some("updated".into()), schedule: None,
        target_contact_id: None, expected_target_contact_id: None }).unwrap();
    b.accept(a.wire());
    assert_eq!(b.svc.inner.lock().unwrap().persisted.pending_popups[0].message, "updated");

    let old = b.wire();
    a.svc.toggle_reminder(&id, false).unwrap();
    a.svc.toggle_reminder(&id, true).unwrap();
    b.accept(a.wire());
    a.accept(old);
    a.svc.patch_preferences(PreferencesPatch { dnd_enabled: Some(false), ..Default::default() }).unwrap();
    exchange(&a, &b);
    for device in [&a, &b] {
        let inner = device.svc.inner.lock().unwrap();
        assert!(inner.persisted.reminders[0].enabled);
        assert!(inner.persisted.pending_popups.is_empty());
        assert!(inner.active_popup.is_none());
    }
}

#[test]
fn reminder_queue_cancelled_once_snooze_wins_over_earlier_device_snapshots() {
    let (a, b) = pair();
    let now = Local::now() + chrono::Duration::hours(1);
    let snap = a.svc.create_reminder(CreateReminderInput {
        title: "once".into(), target_contact_id: "self".into(),
        schedule: ScheduleRule::Once { date: now.format("%Y-%m-%d").to_string(), time: now.format("%H:%M").to_string() },
    }).unwrap();
    let id = snap.reminders[0].reminder.id.clone();
    exchange(&a, &b);
    a.svc.tick_scheduler_at(now);
    b.svc.tick_scheduler_at(now);
    let snap = b.svc.snooze_popup(Some(1)).unwrap();
    let deadline = snap.reminders[0].reminder.snoozed_until_ms.unwrap();
    let old = b.wire();
    exchange(&a, &b);
    a.svc.toggle_reminder(&id, false).unwrap();
    b.accept(a.wire());
    a.accept(old);
    for device in [&a, &b] {
        let inner = device.svc.inner.lock().unwrap();
        assert!(inner.persisted.reminders[0].snoozed_until_ms.is_none());
        assert!(devices::due_reminder_snoozes(&inner, deadline + 1).is_empty());
    }
}

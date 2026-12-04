use super::*;
use crate::device_sync::DeviceWireSnapshot;
use crate::domain::{SendContactRequestInput, UpdateProfileInput};
use crate::storage::JsonFileStore;
use crate::sync::{WireContactRequest, CONTACT_INBOX};
use std::path::PathBuf;

type Request = (RoomSubscription, String, Option<WireContactRequest>);

#[derive(Default)]
struct Wire {
    requests: Mutex<Vec<Request>>,
    states: Mutex<Vec<(RoomSubscription, WireStateSnapshot)>>,
    live: Mutex<Vec<WireLiveEvent>>,
    inboxes: Mutex<Vec<String>>,
    devices: Mutex<Option<DeviceWireSnapshot>>,
}
impl SyncTransport for Wire {
    fn reconfigure(&self, _: crate::domain::SyncSettings, _: String, rooms: Vec<RoomSubscription>) {
        *self.inboxes.lock().unwrap() = rooms.into_iter().filter(|r| r.contact_id == CONTACT_INBOX).map(|r| r.room_id).collect();
    }
    fn publish_state(&self, room: RoomSubscription, snapshot: WireStateSnapshot) { self.states.lock().unwrap().push((room, snapshot)); }
    fn publish_live(&self, _: RoomSubscription, event: WireLiveEvent) { self.live.lock().unwrap().push(event); }
    fn publish_devices(&self, _: RoomSubscription, snapshot: DeviceWireSnapshot) { *self.devices.lock().unwrap() = Some(snapshot); }
    fn publish_contact_request(&self, inbox: RoomSubscription, id: String, request: Option<WireContactRequest>) {
        self.requests.lock().unwrap().push((inbox, id, request));
    }
}

struct User { svc: DearPingService, wire: Arc<Wire>, dir: PathBuf }
impl User {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("dearping-request-test-{}", uuid::Uuid::new_v4()));
        let wire = Arc::new(Wire::default());
        let svc = DearPingService::new(Arc::new(JsonFileStore::new(dir.join("state.json"))), wire.clone()).unwrap();
        svc.update_profile(UpdateProfileInput { display_name: name.into(), avatar_id: "boy_sunny".into(), custom_avatar_url: None }).unwrap();
        Self { svc, wire, dir }
    }
    fn code(&self) -> String { self.svc.get_snapshot().profile.friend_code }
    fn ask(&self, other: &User, relation: RelationKind) -> Result<AppStateSnapshot, String> {
        self.svc.send_contact_request(SendContactRequestInput { contact_id: None, name: "对方".into(), relation, friend_code: other.code() })
    }
    fn last_request(&self) -> Request { self.wire.requests.lock().unwrap().last().cloned().unwrap() }
    /// Delivers a publication only if it targets this user's subscribed inbox.
    fn receive(&self, (inbox, id, request): Request) {
        if self.wire.inboxes.lock().unwrap().contains(&inbox.room_id) {
            self.svc.handle_sync_inbound(SyncInbound::ContactRequest { request_id: id, request });
        }
    }
    fn state_for(&self, secret: &str) -> WireStateSnapshot {
        let room = derive_room_keys(secret).unwrap().room_id;
        self.wire.states.lock().unwrap().iter().rev().find(|(r, _)| r.room_id == room).map(|(_, s)| s.clone()).unwrap()
    }
}
impl Drop for User { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }

fn waiting(user: &User) -> Contact {
    user.svc.get_snapshot().contacts.into_iter().find(|c| c.pending_request.is_some()).unwrap()
}

fn withdrawn(request: &Option<WireContactRequest>) -> bool {
    matches!(request, Some(WireContactRequest::Withdrawn { .. }))
}

fn room_id(secret: &str) -> String { derive_room_keys(secret).unwrap().room_id }

fn request_with_metadata(recipient: &User, id: &str, sender_user_id: &str, relation: RelationKind) -> WireContactRequest {
    let metadata = serde_json::to_vec(&serde_json::json!({
        "sender_user_id": sender_user_id, "sender_name": "Sender", "sender_avatar_id": "boy_sunny",
        "sender_custom_avatar_url": null, "relation": relation, "sent_at_ms": Utc::now().timestamp_millis(),
    })).unwrap();
    let (_, sealed) = crate::friend_crypto::create_request(&recipient.code(), id, &metadata).unwrap();
    WireContactRequest::Request { sealed }
}

#[test]
fn request_is_approved_once_and_both_sides_pair_without_typing_a_shared_code() {
    let a = User::new("甲"); let b = User::new("乙");
    a.ask(&b, RelationKind::Partner).unwrap();
    let mine = waiting(&a);
    assert!(!mine.pairing_secret.is_empty() && !mine.avatar_synced);

    b.receive(a.last_request());
    let seen = b.svc.get_snapshot();
    assert_eq!(seen.contact_requests.len(), 1);
    assert_eq!(seen.contact_requests[0].sender_name, "甲");
    let notice = b.svc.get_active_popup().unwrap();
    assert_eq!(notice.source_kind, PopupSourceKind::ContactRequest);
    assert_eq!(notice.relation, Some(RelationKind::Partner));

    let request_id = seen.contact_requests[0].id.clone();
    let accepted = b.svc.accept_contact_request(&request_id).unwrap();
    assert!(accepted.contact_requests.is_empty() && accepted.active_popup.is_none());
    // The untouched default partner becomes the new contact, keeping its id.
    let theirs = accepted.contacts.iter().find(|c| c.pairing_secret == mine.pairing_secret).unwrap();
    assert_eq!((theirs.id.as_str(), theirs.name.as_str()), ("partner-default", "甲"));
    assert!(accepted.contacts.iter().all(|c| c.name != "TA"));
    assert!(withdrawn(&b.last_request().2), "the handled request leaves an authenticated terminal marker");

    let approved_state = b.state_for(&mine.pairing_secret);
    assert!(approved_state.contact_approval.is_some());
    let mut ordinary_state = approved_state.clone();
    ordinary_state.contact_approval = None;
    a.svc.handle_sync_inbound(SyncInbound::StateSnapshot { room_id: room_id(&mine.pairing_secret), contact_id: mine.id.clone(), snapshot: ordinary_state });
    assert!(waiting(&a).pending_request.is_some(), "ordinary room state cannot approve a request");
    assert!(a.svc.get_active_popup().is_none());

    a.svc.handle_sync_inbound(SyncInbound::StateSnapshot { room_id: room_id(&mine.pairing_secret), contact_id: mine.id.clone(), snapshot: approved_state });
    let paired = a.svc.get_snapshot().contacts.into_iter().find(|c| c.id == mine.id).unwrap();
    assert!(paired.pending_request.is_none() && paired.avatar_synced);
    let notice = a.svc.get_active_popup().unwrap();
    assert_eq!(notice.source_kind, PopupSourceKind::ContactAccepted);
    let (_, cleared, request) = a.last_request();
    assert_eq!((cleared, withdrawn(&request)), (request_id, true));

    let history = a.svc.get_snapshot().history.len();
    a.svc.acknowledge_popup().unwrap();
    assert!(a.svc.get_active_popup().is_none());
    assert_eq!(a.svc.get_snapshot().history.len(), history, "notices leave no history rows");
    // A later state is ordinary sync, not a second approval.
    a.svc.handle_sync_inbound(SyncInbound::StateSnapshot { room_id: room_id(&mine.pairing_secret), contact_id: mine.id, snapshot: b.state_for(&waiting_secret(&b)) });
    assert!(a.svc.get_active_popup().is_none());
}

#[test]
fn accepting_the_same_request_on_two_devices_preserves_one_recipient() {
    let sender = User::new("Sender");
    let first = User::new("First computer");
    let second = User::new("Second computer");
    let code = first.svc.create_my_device_code("A".into()).unwrap();
    second.svc.join_my_devices(code, "B".into()).unwrap();
    let exchange = || {
        for _ in 0..4 {
            for (from, to) in [(&first, &second), (&second, &first)] {
                let snapshot = from.wire.devices.lock().unwrap().clone().unwrap();
                to.svc.handle_sync_inbound(SyncInbound::DeviceSnapshot(snapshot));
                to.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
            }
        }
    };
    exchange();
    sender.ask(&first, RelationKind::Friend).unwrap();
    let request = sender.last_request();
    let id = request.1.clone();
    first.receive(request.clone());
    second.receive(request);
    first.svc.accept_contact_request(&id).unwrap();
    second.svc.accept_contact_request(&id).unwrap();
    exchange();
    let synced_contacts = |recipient: &User| recipient.svc.get_snapshot().contacts.into_iter()
        .filter(|contact| !contact.pairing_secret.is_empty()).map(|contact| contact.id).collect::<Vec<_>>();
    let contacts = synced_contacts(&first);
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts, synced_contacts(&second));
}

#[test]
fn an_approved_retained_page_can_precede_primary_contact_state() {
    let sender = User::new("Still pending");
    let peer = User::new("Already approved");
    sender.ask(&peer, RelationKind::Friend).unwrap();
    let pending = waiting(&sender);
    let request = sender.last_request();
    let id = request.1.clone();
    peer.receive(request);
    let accepted = peer.svc.accept_contact_request(&id).unwrap();
    let peer_contact = accepted.contacts.iter().find(|contact| contact.pairing_secret == pending.pairing_secret).unwrap();
    peer.svc.send_instant_ping(SendInstantPingInput {
        content: "Arrives through a retained page".into(), target_contact_id: peer_contact.id.clone(), ..Default::default()
    }).unwrap();
    let primary = peer.state_for(&pending.pairing_secret);
    let mut page = primary.clone();
    page.backlog_only = true;
    let deliver = |snapshot| sender.svc.handle_sync_inbound(SyncInbound::StateSnapshot {
        room_id: room_id(&pending.pairing_secret), contact_id: pending.id.clone(), snapshot,
    });
    deliver(page);
    assert!(waiting(&sender).pending_request.is_some());
    assert_eq!(sender.svc.get_snapshot().instant_pings.len(), 1);
    deliver(primary);
    let state = sender.svc.get_snapshot();
    assert!(state.contacts.iter().find(|contact| contact.id == pending.id).unwrap().pending_request.is_none());
    assert_eq!(state.instant_pings.len(), 1);
}

fn waiting_secret(user: &User) -> String {
    user.svc.get_snapshot().contacts.into_iter().find(|c| c.id == "partner-default").unwrap().pairing_secret
}

#[test]
fn ignored_or_withdrawn_requests_do_not_come_back() {
    let a = User::new("甲"); let b = User::new("乙");
    a.ask(&b, RelationKind::Friend).unwrap();
    let sent = a.last_request();
    b.receive(sent.clone());
    let id = sent.1.clone();
    b.svc.ignore_contact_request(&id).unwrap();
    assert!(b.svc.get_snapshot().contact_requests.is_empty() && b.svc.get_active_popup().is_none());
    // The sender replays its retained request after a reconnect.
    b.receive(sent.clone());
    assert!(b.svc.get_snapshot().contact_requests.is_empty());
    assert!(withdrawn(&b.last_request().2), "a replay retains the authenticated terminal marker");

    let c = User::new("丙");
    c.ask(&b, RelationKind::Family).unwrap();
    b.receive(c.last_request());
    assert_eq!(b.svc.get_snapshot().contact_requests.len(), 1);
    let contact = waiting(&c);
    c.svc.delete_contact(&contact.id).unwrap();
    let withdrawn = c.last_request();
    assert!(matches!(withdrawn.2, Some(WireContactRequest::Withdrawn { .. })));
    b.receive(withdrawn);
    assert!(b.svc.get_snapshot().contact_requests.is_empty() && b.svc.get_active_popup().is_none());
}

#[test]
fn invalid_requests_are_rejected_on_both_sides() {
    let a = User::new("甲"); let b = User::new("乙");
    let own = a.svc.send_contact_request(SendContactRequestInput { contact_id: None, name: "我".into(), relation: RelationKind::Friend, friend_code: a.code().to_lowercase() });
    assert_eq!(own.unwrap_err(), "own_friend_code");
    let bad = a.svc.send_contact_request(SendContactRequestInput { contact_id: None, name: "乙".into(), relation: RelationKind::Friend, friend_code: "DPF-1234".into() });
    assert_eq!(bad.unwrap_err(), "invalid_friend_code");
    a.ask(&b, RelationKind::Friend).unwrap();
    assert_eq!(a.ask(&b, RelationKind::Friend).unwrap_err(), "friend_request_pending");

    // Wrong inbox, self relation and the user's own requests never appear.
    let (inbox, id, _) = a.last_request();
    let forged = request_with_metadata(&b, "invalid-self-relation", "other-user", RelationKind::SelfUser);
    b.receive((inbox.clone(), "invalid-self-relation".into(), Some(forged)));
    let own_device = request_with_metadata(&b, "from-myself", &b.svc.get_snapshot().device_sync.user_id, RelationKind::Friend);
    b.receive((inbox, "from-myself".into(), Some(own_device)));
    a.receive(a.last_request());
    assert!(b.svc.get_snapshot().contact_requests.is_empty());
    assert!(a.svc.get_snapshot().contact_requests.is_empty());
    assert!(!id.is_empty());
}

#[test]
fn public_inbox_rejects_invalid_sender_identifiers_and_oversized_metadata() {
    let recipient = User::new("Recipient");
    let inbox = contact_requests::inbox_room(&recipient.code()).unwrap();
    for (index, sender) in [String::new(), " ".into(), "sender/user".into(), "x".repeat(65)].iter().enumerate() {
        let id = format!("invalid-sender-{index}");
        let request = request_with_metadata(&recipient, &id, sender, RelationKind::Friend);
        recipient.receive((inbox.clone(), id, Some(request)));
    }
    let metadata = serde_json::to_vec(&serde_json::json!({
        "sender_user_id":"other-user", "sender_name":"Sender", "sender_avatar_id":"boy_sunny",
        "sender_custom_avatar_url":null, "relation":"friend", "sent_at_ms":1,
        "future_padding":"x".repeat(600 * 1024),
    })).unwrap();
    let (_, sealed) = crate::friend_crypto::create_request(&recipient.code(), "large-metadata", &metadata).unwrap();
    recipient.receive((inbox, "large-metadata".into(), Some(WireContactRequest::Request { sealed })));
    assert!(recipient.svc.get_snapshot().contact_requests.is_empty());
    assert!(recipient.svc.get_active_popup().is_none());
}

#[test]
fn public_inbox_still_accepts_the_maximum_supported_custom_avatar() {
    let recipient = User::new("Recipient");
    let prefix = "data:image/png;base64,";
    let avatar = format!("{prefix}{}", "A".repeat((512 * 1024 - prefix.len()) / 4 * 4));
    let metadata = serde_json::to_vec(&serde_json::json!({
        "sender_user_id":"other-user", "sender_name":"Sender", "sender_avatar_id":"boy_sunny",
        "sender_custom_avatar_url":avatar, "relation":"friend", "sent_at_ms":1,
    })).unwrap();
    let (_, sealed) = crate::friend_crypto::create_request(&recipient.code(), "large-valid-avatar", &metadata).unwrap();
    recipient.receive((contact_requests::inbox_room(&recipient.code()).unwrap(), "large-valid-avatar".into(), Some(WireContactRequest::Request { sealed })));
    let state = recipient.svc.get_snapshot();
    assert_eq!(state.contact_requests.len(), 1);
    assert_eq!(state.contact_requests[0].sender_custom_avatar_url.as_ref().unwrap().len(), avatar.len());
}

#[test]
fn resending_to_a_corrected_code_withdraws_the_old_copy() {
    let a = User::new("甲"); let b = User::new("乙"); let c = User::new("丙");
    a.ask(&b, RelationKind::Friend).unwrap();
    let first = a.last_request();
    let contact = waiting(&a);
    a.svc.send_contact_request(SendContactRequestInput { contact_id: Some(contact.id.clone()), name: "丙".into(), relation: RelationKind::Friend, friend_code: c.code() }).unwrap();
    let requests = a.wire.requests.lock().unwrap().clone();
    assert!(requests.iter().any(|(_, id, r)| *id == first.1 && withdrawn(r)), "old request withdrawn");
    let resent = waiting(&a);
    assert_eq!(resent.id, contact.id);
    assert_ne!(resent.pairing_secret, contact.pairing_secret, "new recipients require new request-bound room keys");
}

#[test]
fn friend_code_reset_moves_the_inbox_and_keeps_received_requests() {
    let a = User::new("甲"); let b = User::new("乙");
    a.ask(&b, RelationKind::Friend).unwrap();
    let request = a.last_request();
    b.receive(request.clone());
    let old = b.code();
    b.svc.reset_friend_code().unwrap();
    assert_ne!(b.code(), old);
    assert_eq!(b.svc.get_snapshot().contact_requests.len(), 1);
    assert!(!b.wire.inboxes.lock().unwrap().contains(&request.0.room_id), "old code no longer reaches this user");
}

fn exchange_own_devices(a:&User,b:&User){
    for _ in 0..5 {
        let wire=a.wire.devices.lock().unwrap().clone().unwrap();b.svc.handle_sync_inbound(SyncInbound::DeviceSnapshot(wire));
        let wire=b.wire.devices.lock().unwrap().clone().unwrap();a.svc.handle_sync_inbound(SyncInbound::DeviceSnapshot(wire));
        a.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);b.svc.handle_sync_inbound(SyncInbound::DeviceSyncCaughtUp);
    }
}

#[test]
fn own_devices_subscribe_to_the_shared_friend_inbox_and_share_ignored_terminals(){
    let a=User::new("Sender");let b=User::new("Receiver");let b2=User::new("Receiver second computer");
    let code=b.svc.create_my_device_code("B".into()).unwrap();b2.svc.join_my_devices(code,"B2".into()).unwrap();exchange_own_devices(&b,&b2);
    assert_eq!(b.code(),b2.code());
    let inbox=crate::crypto::derive_friend_inbox_keys(&b.code()).unwrap().room_id;
    assert!(b2.wire.inboxes.lock().unwrap().contains(&inbox));
    a.ask(&b,RelationKind::Friend).unwrap();let sent=a.last_request();b.receive(sent.clone());b2.receive(sent.clone());
    b.svc.ignore_contact_request(&sent.1).unwrap();exchange_own_devices(&b,&b2);
    assert!(b2.svc.get_snapshot().contact_requests.is_empty());assert!(b2.svc.get_active_popup().is_none());
    b2.receive(sent);assert!(b2.svc.get_snapshot().contact_requests.is_empty());
}

#[test]
fn ignoring_a_request_after_code_reset_clears_its_original_inbox(){
    let a=User::new("Sender");let b=User::new("Receiver");a.ask(&b,RelationKind::Friend).unwrap();
    let sent=a.last_request();b.receive(sent.clone());b.svc.reset_friend_code().unwrap();
    b.svc.ignore_contact_request(&sent.1).unwrap();let cleared=b.last_request();
    assert_eq!(cleared.0.room_id,sent.0.room_id);assert!(withdrawn(&cleared.2));
}

#[test]
fn request_accept_ignore_and_reset_failures_preserve_the_pending_notice(){
    struct BrokenStore(PersistedState);
    impl crate::storage::StateStore for BrokenStore{
        fn load(&self)->Result<PersistedState,crate::storage::StorageError>{Ok(self.0.clone())}
        fn save(&self,_:&PersistedState)->Result<(),crate::storage::StorageError>{Err(crate::storage::StorageError::Io(std::io::Error::other("disk full")))}
    }
    let a=User::new("Sender");let mut b=User::new("Receiver");a.ask(&b,RelationKind::Friend).unwrap();let sent=a.last_request();b.receive(sent.clone());
    let before=b.svc.inner.lock().unwrap().persisted.clone();b.svc.store=Arc::new(BrokenStore(before.clone()));
    let publications = b.wire.requests.lock().unwrap().len();
    let states = b.wire.states.lock().unwrap().len();
    assert!(b.svc.accept_contact_request(&sent.1).is_err());assert!(b.svc.ignore_contact_request(&sent.1).is_err());assert!(b.svc.reset_friend_code().is_err());
    assert_eq!(b.code(),before.profile.friend_code);assert_eq!(b.svc.get_snapshot().contact_requests.len(),1);
    assert_eq!(b.svc.get_active_popup().unwrap().id,sent.1);assert!(b.svc.inner.lock().unwrap().persisted.request_withdrawals.is_empty());
    assert_eq!(b.wire.requests.lock().unwrap().len(), publications);
    assert_eq!(b.wire.states.lock().unwrap().len(), states, "failed approval must never publish authorization");
}

#[test]
fn request_wire_contains_no_room_secret_or_persisted_sender_private_key() {
    let a = User::new("Sender"); let b = User::new("Receiver");
    a.ask(&b, RelationKind::Friend).unwrap();
    let persisted = a.svc.inner.lock().unwrap().persisted.clone();
    let contact = persisted.contacts.iter().find(|c| c.pending_request.is_some()).unwrap();
    let secure = contact.pending_request.as_ref().unwrap().secure.as_ref().unwrap();
    let publication = serde_json::to_string(&a.last_request().2).unwrap();
    assert!(!publication.contains(&contact.pairing_secret));
    assert!(!publication.contains(&secure.ephemeral_secret));
    assert!(!publication.contains("pairing_secret"));
    assert!(!publication.contains("Sender"), "request metadata is also confidential");
    assert!(a.svc.get_snapshot().contacts.iter().filter_map(|c| c.pending_request.as_ref()).all(|p| p.secure.is_none()), "UI snapshots never expose sender private material");
}

#[test]
fn invalid_sealed_request_inputs_and_unproved_removal_do_not_change_pending_requests() {
    let a = User::new("Sender"); let b = User::new("Receiver");
    a.ask(&b, RelationKind::Friend).unwrap();
    let sent = a.last_request();
    b.receive((sent.0.clone(), "different-request-id".into(), sent.2.clone()));
    let mut damaged = sent.clone();
    if let Some(WireContactRequest::Request { sealed }) = &mut damaged.2 { sealed.payload = "invalid-ciphertext".into(); }
    b.receive(damaged);
    assert!(b.svc.get_snapshot().contact_requests.is_empty());
    assert!(b.svc.get_active_popup().is_none());
    b.receive(sent.clone());
    assert_eq!(b.svc.get_snapshot().contact_requests.len(), 1);
    b.receive((sent.0, sent.1.clone(), None));
    assert_eq!(b.svc.get_snapshot().contact_requests[0].id, sent.1);
    assert!(b.svc.get_active_popup().is_some(), "legacy removal has no request-bound authorization");
}

#[test]
fn accepting_with_a_remark_names_the_contact_and_blank_keeps_the_requester_name() {
    let a = User::new("我"); let c = User::new("Sender C"); let b = User::new("Receiver");
    a.ask(&b, RelationKind::Partner).unwrap(); c.ask(&b, RelationKind::Friend).unwrap();
    let (from_a, from_c) = (waiting(&a), waiting(&c));
    b.receive(a.last_request()); b.receive(c.last_request());
    b.svc.accept_contact_request_as(&a.last_request().1, Some("  宝宝  ")).unwrap();
    let accepted = b.svc.accept_contact_request_as(&c.last_request().1, Some("   ")).unwrap();
    let contact = |secret: &str| accepted.contacts.iter().find(|x| x.pairing_secret == secret).unwrap();
    assert_eq!(contact(&from_a.pairing_secret).name, "宝宝");
    assert!(contact(&from_a.pairing_secret).name_is_remark);
    assert_eq!(contact(&from_c.pairing_secret).name, "Sender C");
    assert!(!contact(&from_c.pairing_secret).name_is_remark);
}

#[test]
fn friend_request_and_notifications_use_nickname_when_remark_is_empty() {
    let a = User::new("小甲");
    let b = User::new("小乙");
    a.svc.send_contact_request(SendContactRequestInput {
        contact_id: None, name: " ".into(), relation: RelationKind::Friend, friend_code: b.code(),
    }).unwrap();
    let pending = waiting(&a);
    assert!(!pending.name_is_remark);
    b.receive(a.last_request());
    let request = b.svc.get_active_popup().unwrap();
    assert_eq!(request.sender_name, "小甲");

    let accepted = b.svc.accept_contact_request_as(&request.id, Some("老友")).unwrap();
    let friend = accepted.contacts.iter().find(|c| c.pairing_secret == pending.pairing_secret).unwrap().clone();
    let room = room_id(&friend.pairing_secret);
    a.svc.handle_sync_inbound(SyncInbound::StateSnapshot {
        contact_id: pending.id.clone(), room_id: room.clone(), snapshot: b.state_for(&friend.pairing_secret),
    });
    assert_eq!(a.svc.get_active_popup().unwrap().sender_name, "小乙");
    a.svc.acknowledge_popup().unwrap();

    let deliver_to_b = || b.svc.handle_sync_inbound(SyncInbound::StateSnapshot {
        contact_id: friend.id.clone(), room_id: room.clone(), snapshot: a.state_for(&friend.pairing_secret),
    });
    let send_from_a = |content: &str| {
        a.svc.send_instant_ping(SendInstantPingInput {
            content: content.into(), target_contact_id: pending.id.clone(), ..Default::default()
        }).unwrap();
        deliver_to_b();
    };
    let confirm_on_b = |expected_peer_name: &str| {
        let id = b.svc.get_active_popup().unwrap().id;
        b.svc.acknowledge_popup().unwrap();
        let receipt = b.wire.live.lock().unwrap().iter().find(|event| {
            matches!(event, WireLiveEvent::Ack { ref_id, .. } if ref_id == &id)
        }).unwrap().clone();
        a.svc.handle_sync_inbound(SyncInbound::LiveEvent {
            contact_id: pending.id.clone(), room_id: room.clone(), event: receipt,
        });
        let state = a.svc.get_snapshot();
        assert!(state.history.iter().any(|entry|
            entry.ref_id == id && entry.status == HistoryStatus::Acknowledged && entry.peer_name == expected_peer_name));
    };
    a.svc.update_profile(UpdateProfileInput {
        display_name: "新昵称".into(), avatar_id: "boy_sunny".into(), custom_avatar_url: None,
    }).unwrap();
    send_from_a("第一条");
    assert_eq!(b.svc.get_active_popup().unwrap().sender_name, "老友");
    confirm_on_b("小乙");

    b.svc.patch_preferences(PreferencesPatch { dnd_enabled: Some(true), ..Default::default() }).unwrap();
    send_from_a("第二条");
    assert!(b.svc.get_active_popup().is_none());
    b.svc.upsert_contact(UpsertContactInput {
        id: Some(friend.id.clone()), name: "   ".into(), relation: friend.relation,
        avatar_id: friend.avatar_id, custom_avatar_url: None, pairing_secret: friend.pairing_secret.clone(),
    }).unwrap();
    b.svc.patch_preferences(PreferencesPatch { dnd_enabled: Some(false), ..Default::default() }).unwrap();
    let popup = b.svc.get_active_popup().unwrap();
    assert_eq!((popup.message.as_str(), popup.sender_name.as_str()), ("第二条", "新昵称"));
    a.svc.upsert_contact(UpsertContactInput {
        id: Some(pending.id.clone()), name: "小伙伴".into(), relation: pending.relation,
        avatar_id: pending.avatar_id, custom_avatar_url: None, pairing_secret: pending.pairing_secret.clone(),
    }).unwrap();
    confirm_on_b("小伙伴");
    let stored = JsonFileStore::new(b.dir.join("state.json")).load().unwrap();
    let saved = stored.contacts.iter().find(|c| c.id == friend.id).unwrap();
    assert!(!saved.name_is_remark);
    assert_eq!(saved.name, "新昵称");
    assert_eq!(saved.pairing_secret, friend.pairing_secret);
}

#[test]
fn a_repeated_current_nickname_sets_a_new_barrier_against_delayed_names() {
    let mut contact = PersistedState::new_default().contacts.pop().unwrap();
    contact.set_remark("");
    assert!(contact.remember_nickname("当前昵称", 100));
    assert!(!contact.remember_nickname("当前昵称", 300));
    assert!(!contact.remember_nickname("延迟的旧昵称", 200));
    assert_eq!(contact.name, "当前昵称");
}

#[test]
fn a_future_peer_clock_does_not_block_normal_nickname_updates_after_it_is_fixed() {
    let mut state = PersistedState::new_default();
    let contact_id = "partner-default";
    let contact = state.contacts.iter_mut().find(|contact| contact.id == contact_id).unwrap();
    contact.set_remark("");
    contact.remember_nickname("Old saved nickname", i64::MAX);
    remember_contact_nickname(&mut state, contact_id, "Current nickname", 20, 30);
    remember_contact_nickname(&mut state, contact_id, "Misdated nickname", i64::MAX, 31);
    assert_eq!(contact_label(&state, contact_id, "Fallback"), "Current nickname");
    remember_contact_nickname(&mut state, contact_id, "Latest nickname", 40, 41);
    assert_eq!(contact_label(&state, contact_id, "Fallback"), "Latest nickname");
}

#[test]
fn legacy_contact_names_remain_remarks_and_local_contacts_still_need_names() {
    let raw = serde_json::json!({
        "id": "old-friend", "name": "原来的备注", "relation": "friend", "avatar_id": "boy_sunny",
    });
    let old: Contact = serde_json::from_value(raw).unwrap();
    assert!(old.name_is_remark);
    assert_eq!(old.name, "原来的备注");
    assert!(old.peer_nickname.is_none());

    let user = User::new("小甲");
    for id in [None, Some("partner-default".to_string())] {
        assert!(user.svc.upsert_contact(UpsertContactInput {
            id, name: " ".into(), relation: RelationKind::Partner,
            avatar_id: "boy_sunny".into(), custom_avatar_url: None, pairing_secret: String::new(),
        }).is_err());
    }
}

#[test]
fn approval_for_another_request_cannot_approve_a_pending_contact() {
    let a = User::new("Sender A"); let c = User::new("Sender C"); let b = User::new("Receiver");
    a.ask(&b, RelationKind::Friend).unwrap(); c.ask(&b, RelationKind::Friend).unwrap();
    let mine = waiting(&a); let other = waiting(&c);
    b.receive(a.last_request()); b.receive(c.last_request());
    b.svc.accept_contact_request(&c.last_request().1).unwrap();
    let wrong_approval = b.state_for(&other.pairing_secret);
    a.svc.handle_sync_inbound(SyncInbound::StateSnapshot { room_id: room_id(&mine.pairing_secret), contact_id: mine.id.clone(), snapshot: wrong_approval });
    assert_eq!(waiting(&a).id, mine.id);
    assert!(!waiting(&a).avatar_synced);
    assert!(a.svc.get_active_popup().is_none());
}

#[test]
fn pending_request_and_approval_survive_sender_restart_and_receiver_code_reset() {
    let mut a = User::new("Sender"); let b = User::new("Receiver");
    a.ask(&b, RelationKind::Partner).unwrap();
    let mine = waiting(&a); let sent = a.last_request();
    b.receive(sent.clone()); b.svc.reset_friend_code().unwrap();
    a.svc = DearPingService::new(Arc::new(JsonFileStore::new(a.dir.join("state.json"))), a.wire.clone()).unwrap();
    assert_eq!(waiting(&a).pairing_secret, mine.pairing_secret);
    b.svc.accept_contact_request(&sent.1).unwrap();
    a.svc.handle_sync_inbound(SyncInbound::StateSnapshot { room_id: room_id(&mine.pairing_secret), contact_id: mine.id.clone(), snapshot: b.state_for(&mine.pairing_secret) });
    let paired = a.svc.get_snapshot().contacts.into_iter().find(|c| c.id == mine.id).unwrap();
    assert!(paired.pending_request.is_none() && paired.avatar_synced);
}

#[test]
fn cleared_and_replaced_contacts_reject_old_room_state_and_profile_events() {
    let a = User::new("Sender"); let b = User::new("Receiver");
    a.ask(&b, RelationKind::Partner).unwrap(); let mine = waiting(&a);
    b.receive(a.last_request()); b.svc.accept_contact_request(&a.last_request().1).unwrap();
    let mut old = b.state_for(&mine.pairing_secret);
    old.sender_avatar_id = "cat_peach".into(); old.sender_dnd_enabled = true;
    old.recent_pings.push(WireInstantPing { id: "old-room-message".into(), content: "Must stay in the old room".into(), created_at_ms: Utc::now().timestamp_millis(), reply_to_id: None, reply_to_message: None });
    for replacement_secret in ["", "replacement-contact-room"] {
        {
            let mut inner = a.svc.inner.lock().unwrap();
            let contact = inner.persisted.contacts.iter_mut().find(|c| c.id == mine.id).unwrap();
            contact.pairing_secret = replacement_secret.into(); contact.pending_request = None; contact.request_approval = None;
            contact.avatar_id = "boy_sunny".into(); contact.avatar_synced = false; contact.remote_dnd_enabled = false;
            a.svc.save_inner(&mut inner).unwrap();
        }
        let before = serde_json::to_value(a.svc.get_snapshot()).unwrap();
        a.svc.handle_sync_inbound(SyncInbound::StateSnapshot { room_id: room_id(&mine.pairing_secret), contact_id: mine.id.clone(), snapshot: old.clone() });
        a.svc.handle_sync_inbound(SyncInbound::LiveEvent { room_id: room_id(&mine.pairing_secret), contact_id: mine.id.clone(),
            event: WireLiveEvent::ProfileUpdated { sender_user_id: old.sender_user_id.clone(), sender_device_id: old.sender_device_id.clone(),
                sender_name: old.sender_name.clone(), sender_avatar_id: old.sender_avatar_id.clone(), sender_custom_avatar_url: None, sender_animated_avatar_url: None,
                sender_dnd_enabled: true, updated_at_ms: Utc::now().timestamp_millis() } });
        assert_eq!(serde_json::to_value(a.svc.get_snapshot()).unwrap(), before, "old room packets cannot restore cleared status or affect a replacement pairing");
        assert!(a.svc.get_active_popup().is_none());
    }
}

#[test]
fn legacy_request_and_acceptance_notices_are_not_recovered_after_restart() {
    let a = User::new("Sender"); let mut b = User::new("Receiver");
    a.ask(&b, RelationKind::Partner).unwrap(); b.receive(a.last_request());
    let mut legacy = b.svc.inner.lock().unwrap().persisted.clone();
    let request = legacy.contact_requests.first_mut().unwrap();
    request.secure = None; request.original_request = None; request.pairing_secret = "DP-REQ-LEGACY-NOTICE".into();
    let request_id = request.id.clone();
    let contact = legacy.contacts.iter_mut().find(|c| c.id == "partner-default").unwrap();
    contact.name = "Remembered friend".into(); contact.pairing_secret = "DP-REQ-LEGACY-CONFIRMED".into();
    legacy.history.push(HistoryEntry { id: "kept-history".into(), ref_id: "old-message".into(), title: "Remembered message".into(),
        peer_name: "Remembered friend".into(), direction: MessageDirection::Incoming, kind: HistoryKind::Instant,
        status: HistoryStatus::Acknowledged, timestamp_ms: 1, detail: "Stored before migration".into() });
    let notice = b.svc.get_active_popup().unwrap();
    for kind in [PopupSourceKind::ContactRequest, PopupSourceKind::ContactAccepted] {
        let mut stored = legacy.clone(); let mut open = notice.clone();
        open.source_kind = kind; open.origin_contact_id = Some("partner-default".into());
        stored.open_notification = Some(open); stored.pending_popups.clear();
        b.svc.store.save(&stored).unwrap();
        b.svc = DearPingService::new(Arc::new(JsonFileStore::new(b.dir.join("state.json"))), b.wire.clone()).unwrap();
        b.svc.tick_scheduler();
        let migrated = b.svc.get_snapshot();
        assert!(migrated.contact_requests.is_empty() && migrated.active_popup.is_none());
        let contact = migrated.contacts.iter().find(|c| c.id == "partner-default").unwrap();
        assert_eq!(contact.name, "Remembered friend"); assert!(contact.pairing_secret.is_empty());
        assert_eq!(migrated.history.iter().filter(|h| h.id == "kept-history").count(), 1);
        let inner = b.svc.inner.lock().unwrap();
        assert!(inner.persisted.open_notification.is_none());
        assert!(inner.persisted.pending_popups.iter().all(|p| p.id != request_id));
        assert!(inner.persisted.handled_contact_requests.contains(&request_id));
    }
}

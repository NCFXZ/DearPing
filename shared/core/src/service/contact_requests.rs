//! Secure friend requests. Public codes contain only the recipient public key.
//! Each immutable request has fresh ephemeral credentials; approval and withdrawal
//! are authenticated against that exact request. No room secret crosses the inbox.
use super::*;
use crate::crypto::{derive_friend_inbox_keys, normalize_friend_code};
use crate::domain::{OutgoingContactRequest, SendContactRequestInput, StoredContactRequest, StoredRequestControl, MAX_NAME_CHARS};
use crate::friend_crypto::{self, ControlKind, Identity};
use crate::sync::{WireContactRequest, CONTACT_INBOX};
use serde::{Deserialize, Serialize};

const MAX_PENDING_REQUESTS: usize = 50;
// A supported custom avatar is at most 512 KiB including its base64 prefix.
// Leave room for profile fields, without persisting megabytes of ignored JSON.
const MAX_REQUEST_METADATA_BYTES: usize = 512 * 1024 + 4096;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RequestMetadata {
    sender_user_id: String,
    sender_name: String,
    sender_avatar_id: String,
    sender_custom_avatar_url: Option<String>,
    /// GIF avatar; see `validation::split_animated_avatar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sender_animated_avatar_url: Option<String>,
    relation: RelationKind,
    sent_at_ms: i64,
}

pub(super) fn inbox_room(code: &str) -> Option<RoomSubscription> {
    let keys = derive_friend_inbox_keys(code).ok()?;
    Some(RoomSubscription { contact_id: CONTACT_INBOX.into(), room_id: keys.room_id, enc_key: keys.enc_key })
}

fn remember_handled(state: &mut PersistedState, id: &str) {
    if !state.handled_contact_requests.iter().any(|h| h == id) { state.handled_contact_requests.push(id.to_string()); }
}

pub(super) fn initialize_secure_identity(state: &mut PersistedState) {
    let identity = Identity::from_secret_hex(&state.friend_identity_secret).ok()
        .filter(|i| normalize_friend_code(&state.profile.friend_code).as_deref() == Some(i.friend_code().as_str()))
        .unwrap_or_else(Identity::generate);
    state.profile.friend_code = identity.friend_code();
    state.friend_identity_secret = identity.secret_hex();
    // Retire every legacy request key already sent through a shared-code inbox.
    // Keep names, IDs and history so the existing editor can send a fresh request.
    let mut handled = Vec::new();
    for c in &mut state.contacts {
        let valid_pending = c.pending_request.as_ref().map_or(true, |p| p.secure.as_ref()
            .and_then(|s| friend_crypto::restore_outgoing(&p.request_id, s).ok())
            .map_or(false, |k| k.room_secret == c.pairing_secret));
        if c.pairing_secret.starts_with("DP-REQ-") || !valid_pending {
            if let Ok(keys) = derive_room_keys(&c.pairing_secret) { state.revoked_pairings.insert(keys.room_id, c.pairing_secret.clone()); }
            if let Some(p) = c.pending_request.take() { handled.push(p.request_id); }
            c.pairing_secret.clear(); c.request_approval = None; c.avatar_synced = false;
        }
    }
    state.contact_requests.retain(|r| {
        let valid = r.secure.is_some() && r.original_request.is_some() && r.pairing_secret.starts_with("DP-SEC2-");
        if !valid { handled.push(r.id.clone()); }
        valid
    });
    for id in handled { remember_handled(state, &id); }
    let valid_notice = |p: &PopupPayload| match p.source_kind {
        PopupSourceKind::ContactRequest => state.contact_requests.iter().any(|r| r.id == p.id),
        PopupSourceKind::ContactAccepted => p.origin_contact_id.as_ref().map_or(false, |id| state.contacts.iter().any(|c| c.id == *id && !c.pairing_secret.is_empty())),
        _ => true,
    };
    state.pending_popups.retain(&valid_notice);
    if state.open_notification.as_ref().map_or(false, |p| !valid_notice(p)) { state.open_notification = None; }
    state.request_withdrawals.clear(); // v1 unauthenticated removal messages are no longer published.
}

pub(super) fn prune_handled_requests(state: &mut PersistedState) {
    let secrets: HashSet<String> = state.contacts.iter().filter(|c| !c.is_self).map(|c| c.pairing_secret.clone()).collect();
    let mut handled = Vec::new();
    state.contact_requests.retain(|r| {
        let revoked = derive_room_keys(&r.pairing_secret).map_or(true, |k| state.revoked_pairings.contains_key(&k.room_id));
        let keep = r.secure.is_some() && r.original_request.is_some() && !secrets.contains(&r.pairing_secret) && !revoked && !state.handled_contact_requests.contains(&r.id);
        if !keep { handled.push(r.id.clone()); }
        keep
    });
    for id in handled { remember_handled(state, &id); }
}

fn outgoing_control(pending: &OutgoingContactRequest) -> Option<StoredRequestControl> {
    let secure = pending.secure.as_ref()?;
    let credentials = friend_crypto::restore_outgoing(&pending.request_id, secure).ok()?;
    Some(StoredRequestControl { friend_code: pending.friend_code.clone(), request: secure.wire.clone(),
        control: friend_crypto::create_control(&credentials, ControlKind::Withdrawn).ok()? })
}

pub(super) fn remember_withdrawal(state: &mut PersistedState, contact: &Contact) {
    if let Some(pending) = &contact.pending_request {
        if let Some(control) = outgoing_control(pending) { state.secure_request_controls.insert(pending.request_id.clone(), control); }
    }
}

fn received_control(req: &StoredContactRequest) -> Result<StoredRequestControl, String> {
    let credentials = req.secure.as_ref().ok_or("friend_request_not_found")?;
    let request = req.original_request.clone().ok_or("friend_request_not_found")?;
    Ok(StoredRequestControl { friend_code: req.inbox_friend_code.clone(), request,
        control: friend_crypto::create_control(credentials, ControlKind::Withdrawn).map_err(|_| "friend_request_not_found")? })
}

fn request_notice(req: &StoredContactRequest, auto_expand: bool) -> PopupPayload {
    PopupPayload { id: req.id.clone(), occurrence_key: None, source_kind: PopupSourceKind::ContactRequest,
        header_label: "好友请求".into(), message: format!("{} 想添加你", req.sender_name),
        avatar_id: req.sender_avatar_id.clone(), custom_avatar_url: req.sender_custom_avatar_url.clone(),
        sender_name: req.sender_name.clone(), created_at_ms: req.received_at_ms, is_snooze_followup: false,
        origin_contact_id: None, auto_expand, is_preview: false, is_default_preview: false, queued_remaining: 0, is_daily_reminder: false,
        relation: Some(req.relation.clone()), reply_to_message: None }
}

fn close_request_notice(inner: &mut InnerState, request_id: &str, now_ms: i64) -> (bool, Option<PopupPayload>) {
    let is_it = |p: &PopupPayload| p.source_kind == PopupSourceKind::ContactRequest && p.id == request_id;
    inner.persisted.pending_popups.retain(|p| !is_it(p));
    let closed = inner.active_popup.as_ref().map_or(false, |p| is_it(p));
    if closed { inner.active_popup = None; }
    let next = if closed { pop_next_pending_popup(inner, now_ms) } else { None };
    (closed, next)
}

impl DearPingService {
    fn emit_notice_change(&self, closed: bool, next: Option<PopupPayload>) {
        if let Some(popup) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup)); }
        else if closed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
    }

    pub(super) fn publish_pending_contact_requests(&self) {
        let outgoing: Vec<_> = {
            let mut inner = self.inner.lock().unwrap();
            if inner.persisted.device_sync.removed { return; }
            use sha2::Digest;
            let pending: Vec<_> = inner.persisted.contacts.iter().filter_map(|c| c.pending_request.as_ref()).collect();
            let bytes = serde_json::to_vec(&(&inner.persisted.profile.device_id, pending, &inner.persisted.secure_request_controls)).unwrap();
            let digest = hex::encode(sha2::Sha256::digest(bytes));
            if inner.last_requests_published.as_ref() == Some(&digest) { return; }
            inner.last_requests_published = Some(digest);
            let mut result = Vec::new();
            for (id, c) in &inner.persisted.secure_request_controls {
                if let Some(inbox) = inbox_room(&c.friend_code) { result.push((inbox, id.clone(), WireContactRequest::Withdrawn { request: c.request.clone(), control: c.control.clone() })); }
            }
            for c in &inner.persisted.contacts {
                if let Some(p) = &c.pending_request {
                    if inner.persisted.handled_contact_requests.contains(&p.request_id) || inner.persisted.secure_request_controls.contains_key(&p.request_id) { continue; }
                    if let (Some(inbox), Some(s)) = (inbox_room(&p.friend_code), p.secure.as_ref()) {
                        result.push((inbox, p.request_id.clone(), WireContactRequest::Request { sealed: s.wire.clone() }));
                    }
                }
            }
            result
        };
        for (inbox, id, request) in outgoing { self.transport.publish_contact_request(inbox, id, Some(request)); }
    }

    pub fn send_contact_request(&self, input: SendContactRequestInput) -> Result<AppStateSnapshot, String> {
        let remark = input.name.trim();
        if remark.chars().count() > MAX_NAME_CHARS || input.relation == RelationKind::SelfUser { return Err("invalid_relation".into()); }
        let code = normalize_friend_code(&input.friend_code).ok_or("invalid_friend_code")?;
        let now_ms = Utc::now().timestamp_millis();
        let snapshot = {
            let mut guard = self.inner.lock().unwrap();
            if code == guard.persisted.profile.friend_code { return Err("own_friend_code".into()); }
            if guard.persisted.contacts.iter().any(|c| c.pending_request.as_ref().map_or(false, |p| p.friend_code == code) && input.contact_id.as_deref() != Some(c.id.as_str())) { return Err("friend_request_pending".into()); }
            let checkpoint = guard.clone();
            let request_id = uuid::Uuid::new_v4().to_string();
            let (sender_custom_avatar_url, sender_animated_avatar_url) =
                crate::validation::split_animated_avatar(&guard.persisted.profile.custom_avatar_url);
            let metadata = RequestMetadata { sender_user_id: guard.persisted.device_sync.user_id.clone(),
                sender_name: guard.persisted.profile.display_name.clone(), sender_avatar_id: guard.persisted.profile.avatar_id.clone(),
                sender_custom_avatar_url, sender_animated_avatar_url, relation: input.relation.clone(), sent_at_ms: now_ms };
            let plain = serde_json::to_vec(&metadata).map_err(|_| "invalid_friend_code")?;
            let (secure, _) = friend_crypto::create_request(&code, &request_id, &plain).map_err(|_| "invalid_friend_code")?;
            let credentials = friend_crypto::restore_outgoing(&request_id, &secure).map_err(|_| "invalid_friend_code")?;
            let pending = OutgoingContactRequest { request_id, friend_code: code, sent_at_ms: now_ms, secure: Some(secure) };
            match input.contact_id.filter(|id| !id.trim().is_empty()) {
                Some(id) => {
                    let old = guard.persisted.contacts.iter().find(|c| c.id == id && !c.is_self).cloned().ok_or("未找到对应的提醒对象")?;
                    if !old.pairing_secret.is_empty() && old.pending_request.is_none() { return Err("pairing_change_requires_unpair".into()); }
                    remember_withdrawal(&mut guard.persisted, &old);
                    if let Ok(keys) = derive_room_keys(&old.pairing_secret) { guard.persisted.revoked_pairings.insert(keys.room_id, old.pairing_secret.clone()); }
                    let c = guard.persisted.contacts.iter_mut().find(|c| c.id == id).unwrap();
                    c.peer_nickname = None;
                    c.set_remark(remark);
                    c.relation = input.relation; c.pairing_secret = credentials.room_secret;
                    c.pending_request = Some(pending); c.request_approval = None; c.avatar_synced = false;
                }
                None => guard.persisted.contacts.push(Contact { id: uuid::Uuid::new_v4().to_string(),
                    name: if remark.is_empty() { UNKNOWN_PEER_NAME } else { remark }.to_string(),
                    name_is_remark: !remark.is_empty(), peer_nickname: None,
                    avatar_id: default_avatar_for_relation(&input.relation).into(), relation: input.relation, custom_avatar_url: None,
                    pairing_secret: credentials.room_secret, is_self: false, remote_dnd_enabled: false, avatar_synced: false,
                    pending_request: Some(pending), request_approval: None }),
            }
            self.save_transaction(&mut guard, checkpoint)?;
            build_snapshot(&guard)
        };
        self.reconfigure_sync_transport(); self.publish_pending_contact_requests();
        self.emit_state_changed(snapshot.clone()); Ok(snapshot)
    }

    pub fn accept_contact_request(&self, request_id: &str) -> Result<AppStateSnapshot, String> {
        self.accept_contact_request_as(request_id, None)
    }

    /// A new contact starts with the requester's nickname. A provided remark overrides it.
    /// On an existing contact, an omitted remark preserves the user's current choice.
    pub fn accept_contact_request_as(&self, request_id: &str, remark: Option<&str>) -> Result<AppStateSnapshot, String> {
        let now_ms = Utc::now().timestamp_millis();
        let remark = remark.map(|name| name.trim().chars().take(MAX_NAME_CHARS).collect::<String>());
        let (snapshot, contact_id, closed, next) = {
            let mut guard = self.inner.lock().unwrap();
            let req = guard.persisted.contact_requests.iter().find(|r| r.id == request_id).cloned().ok_or("friend_request_not_found")?;
            let credentials = req.secure.as_ref().ok_or("friend_request_not_found")?;
            let approval = friend_crypto::create_control(credentials, ControlKind::Approved).map_err(|_| "friend_request_not_found")?;
            let removal = received_control(&req)?;
            let checkpoint = guard.clone();
            guard.persisted.contact_requests.retain(|r| r.id != request_id);
            remember_handled(&mut guard.persisted, request_id);
            guard.persisted.secure_request_controls.insert(request_id.to_string(), removal);
            let existing = guard.persisted.contacts.iter().find(|c| !c.is_self && c.pairing_secret == req.pairing_secret).map(|c| c.id.clone());
            let (contact_id, adopted_default) = if let Some(id) = existing { (id, false) } else if let Some(c) = guard.persisted.contacts.iter_mut().find(|c| c.id == "partner-default" && req.relation == RelationKind::Partner && c.pairing_secret.is_empty() && c.pending_request.is_none()) {
                if c.name == UNKNOWN_PEER_NAME { c.set_remark(""); }
                c.avatar_id = req.sender_avatar_id.clone(); c.custom_avatar_url = req.sender_custom_avatar_url.clone();
                c.pairing_secret = req.pairing_secret.clone(); c.avatar_synced = false;
                (c.id.clone(), true)
            } else {
                let id = format!("friend-{}", req.id);
                guard.persisted.contacts.push(Contact { id: id.clone(), name: req.sender_name.clone(),
                    name_is_remark: false, peer_nickname: None, relation: req.relation.clone(),
                    avatar_id: req.sender_avatar_id.clone(), custom_avatar_url: req.sender_custom_avatar_url.clone(), pairing_secret: req.pairing_secret.clone(),
                    is_self: false, remote_dnd_enabled: false, avatar_synced: false, pending_request: None, request_approval: None });
                (id, false)
            };
            let contact = guard.persisted.contacts.iter_mut().find(|c| c.id == contact_id).unwrap();
            contact.request_approval = Some(approval);
            contact.remember_nickname(&req.sender_name, 0);
            if let Some(remark) = &remark { contact.set_remark(remark); }
            let name = contact.name.clone();
            if adopted_default {
                for r in guard.persisted.reminders.iter_mut().filter(|r| r.target_contact_id == contact_id) {
                    r.target_name = name.clone();
                }
            }
            relabel_incoming(&mut guard.persisted, &contact_id, &name);
            let (closed, next) = close_request_notice(&mut guard, request_id, now_ms);
            self.save_transaction(&mut guard, checkpoint)?;
            (build_snapshot(&guard), contact_id, closed, next)
        };
        self.reconfigure_sync_transport(); self.publish_room_state_by_id(&contact_id); self.publish_pending_contact_requests();
        self.emit_notice_change(closed, next); self.emit_state_changed(snapshot.clone()); Ok(snapshot)
    }

    pub fn ignore_contact_request(&self, request_id: &str) -> Result<AppStateSnapshot, String> {
        let now_ms = Utc::now().timestamp_millis();
        let (snapshot, closed, next) = {
            let mut guard = self.inner.lock().unwrap();
            let req = guard.persisted.contact_requests.iter().find(|r| r.id == request_id).cloned().ok_or("friend_request_not_found")?;
            let removal = received_control(&req)?;
            let checkpoint = guard.clone();
            guard.persisted.contact_requests.retain(|r| r.id != request_id);
            guard.persisted.secure_request_controls.insert(request_id.to_string(), removal);
            remember_handled(&mut guard.persisted, request_id);
            let (closed, next) = close_request_notice(&mut guard, request_id, now_ms);
            self.save_transaction(&mut guard, checkpoint)?;
            (build_snapshot(&guard), closed, next)
        };
        self.publish_pending_contact_requests(); self.emit_notice_change(closed, next); self.emit_state_changed(snapshot.clone()); Ok(snapshot)
    }

    pub fn reset_friend_code(&self) -> Result<AppStateSnapshot, String> {
        let snapshot = {
            let mut guard = self.inner.lock().unwrap(); let checkpoint = guard.clone();
            let identity = Identity::generate(); guard.persisted.profile.friend_code = identity.friend_code();
            guard.persisted.friend_identity_secret = identity.secret_hex();
            self.save_transaction(&mut guard, checkpoint)?; build_snapshot(&guard)
        };
        self.reconfigure_sync_transport(); self.emit_state_changed(snapshot.clone()); Ok(snapshot)
    }

    pub(super) fn handle_contact_request(&self, request_id: String, request: Option<WireContactRequest>) {
        let Some(request) = request else { return; }; // A public-code marker is not authorization.
        let now_ms = Utc::now().timestamp_millis();
        let result = {
            let mut guard = self.inner.lock().unwrap();
            if guard.persisted.device_sync.removed { return; }
            match request {
                WireContactRequest::Withdrawn { request, control } => {
                    if guard.persisted.handled_contact_requests.contains(&request_id) { return; }
                    let credentials = if let Some(old) = guard.persisted.contact_requests.iter().find(|r| r.id == request_id) {
                        if old.original_request.as_ref() != Some(&request) { return; }
                        old.secure.clone()
                    } else {
                        Identity::from_secret_hex(&guard.persisted.friend_identity_secret).ok().and_then(|i| friend_crypto::open_request(&i, &request_id, &request).ok().map(|(_, k)| k))
                    };
                    let Some(credentials) = credentials else { return; };
                    if friend_crypto::open_control(&credentials, &control).ok() != Some(ControlKind::Withdrawn) { return; }
                    let checkpoint = guard.clone();
                    guard.persisted.contact_requests.retain(|r| r.id != request_id); remember_handled(&mut guard.persisted, &request_id);
                    let (closed, next) = close_request_notice(&mut guard, &request_id, now_ms);
                    if self.save_transaction(&mut guard, checkpoint).is_err() { return; }
                    (build_snapshot(&guard), closed, None, next)
                }
                WireContactRequest::Request { sealed } => {
                    if guard.persisted.contact_requests.iter().any(|r| r.id == request_id) { return; }
                    if guard.persisted.handled_contact_requests.contains(&request_id) { return; }
                    if guard.persisted.contact_requests.len() >= MAX_PENDING_REQUESTS ||
                        sealed.payload.len() > (MAX_REQUEST_METADATA_BYTES + 16).div_ceil(3) * 4 { return; }
                    let Ok(identity) = Identity::from_secret_hex(&guard.persisted.friend_identity_secret) else { return; };
                    let Ok((plain, credentials)) = friend_crypto::open_request(&identity, &request_id, &sealed) else { return; };
                    if plain.len() > MAX_REQUEST_METADATA_BYTES { return; }
                    let Ok(mut w) = serde_json::from_slice::<RequestMetadata>(&plain) else { return; };
                    w.sender_custom_avatar_url = crate::validation::join_animated_avatar(w.sender_custom_avatar_url.take(), w.sender_animated_avatar_url.take());
                    let name: String = w.sender_name.trim().chars().take(MAX_NAME_CHARS).collect();
                    let valid = !name.is_empty() && w.relation != RelationKind::SelfUser && w.sender_user_id != guard.persisted.device_sync.user_id &&
                        (1..=64).contains(&w.sender_user_id.len()) && w.sender_user_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') &&
                        !w.sender_avatar_id.trim().is_empty() && w.sender_avatar_id.len() <= 64 && crate::validation::valid_custom_avatar(&w.sender_custom_avatar_url) &&
                        derive_room_keys(&credentials.room_secret).map_or(false, |k| !guard.persisted.revoked_pairings.contains_key(&k.room_id));
                    if !valid { return; }
                    let checkpoint = guard.clone();
                    let req = StoredContactRequest { id: request_id, sender_user_id: w.sender_user_id, sender_name: name,
                        sender_avatar_id: w.sender_avatar_id, sender_custom_avatar_url: w.sender_custom_avatar_url, relation: w.relation,
                        pairing_secret: credentials.room_secret.clone(), received_at_ms: now_ms, inbox_friend_code: identity.friend_code(),
                        secure: Some(credentials), original_request: Some(sealed) };
                    let notice = request_notice(&req, guard.persisted.preferences.auto_expand_popup);
                    guard.persisted.contact_requests.push(req); let emitted = enqueue_popup(&mut guard, notice);
                    if self.save_transaction(&mut guard, checkpoint).is_err() { return; }
                    (build_snapshot(&guard), false, emitted, None)
                }
            }
        };
        let (snapshot, closed, emitted, next) = result;
        if let Some(popup) = emitted { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup)); }
        self.emit_notice_change(closed, next); self.emit_state_changed(snapshot);
    }

    pub(super) fn withdraw_contact_request(&self, _contact: &Contact) { self.publish_pending_contact_requests(); }
}

pub(super) fn validates_approval(contact: &Contact, approval: Option<&friend_crypto::SealedControlWire>) -> bool {
    if contact.pairing_secret.trim().is_empty() { return false; }
    let Some(pending) = contact.pending_request.as_ref() else { return true; };
    let Some(secure) = pending.secure.as_ref() else { return false; };
    let Some(approval) = approval else { return false; };
    friend_crypto::restore_outgoing(&pending.request_id, secure).ok().filter(|k| k.room_secret == contact.pairing_secret)
        .and_then(|k| friend_crypto::open_control(&k, approval).ok()) == Some(ControlKind::Approved)
}

pub(super) fn mark_request_accepted(inner: &mut InnerState, contact_id: &str, peer_name: &str, avatar_id: &str, custom_avatar_url: &Option<String>, approval: Option<&friend_crypto::SealedControlWire>, now_ms: i64)
    -> Option<(PopupPayload, OutgoingContactRequest)> {
    let contact = inner.persisted.contacts.iter().find(|c| c.id == contact_id && !c.is_self)?.clone();
    if !validates_approval(&contact, approval) { return None; }
    let pending = contact.pending_request.clone()?;
    remember_withdrawal(&mut inner.persisted, &contact);
    let contact = inner.persisted.contacts.iter_mut().find(|c| c.id == contact_id)?;
    contact.pending_request = None;
    let name = if contact.name.trim().is_empty() { peer_name.to_string() } else { contact.name.clone() };
    let notice = PopupPayload { id: pending.request_id.clone(), occurrence_key: None, source_kind: PopupSourceKind::ContactAccepted,
        header_label: "好友请求".into(), message: format!("{name} 已同意你的请求"), avatar_id: avatar_id.to_string(),
        custom_avatar_url: custom_avatar_url.clone(), sender_name: name, created_at_ms: now_ms, is_snooze_followup: false,
        origin_contact_id: Some(contact_id.to_string()), auto_expand: inner.persisted.preferences.auto_expand_popup,
        is_preview: false, is_default_preview: false, queued_remaining: 0, is_daily_reminder: false, relation: Some(contact.relation.clone()), reply_to_message: None };
    Some((notice, pending))
}

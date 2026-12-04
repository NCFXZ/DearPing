pub mod mqtt;
pub const REVOKED_PAIRING_PREFIX: &str = "__revoked_pairing__:";
/// Pseudo contact id of this user's friend-request inbox (derived from the friend code).
pub const CONTACT_INBOX: &str = "__friend_inbox__";

use crate::domain::{ScheduleRule, SyncSettings, SyncStatusInfo};
use crate::friend_crypto::{SealedControlWire, SealedRequestWire};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct RoomSubscription {
    pub contact_id: String,
    pub room_id: String,
    pub enc_key: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireReminder {
    pub id: String,
    pub title: String,
    pub schedule: ScheduleRule,
    pub enabled: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WireInstantPing {
    pub id: String,
    pub content: String,
    pub created_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireStateSnapshot {
    #[serde(default)]
    pub sender_user_id: Option<String>,
    /// A peer must verify this approval before treating a pending request as accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_approval: Option<SealedControlWire>,
    #[serde(default)]
    pub notification_receipts: Vec<crate::device_sync::NotificationReceipt>,
    #[serde(default)]
    pub reminder_versions: std::collections::BTreeMap<String, crate::device_sync::RecordVersion>,
    #[serde(default)]
    pub deleted_reminders: std::collections::BTreeMap<String, crate::device_sync::RecordVersion>,
    pub sender_device_id: String,
    pub sender_name: String,
    pub sender_avatar_id: String,
    #[serde(default)]
    pub sender_custom_avatar_url: Option<String>,
    /// GIF avatar; `sender_custom_avatar_url` then stays empty for peers without GIF support.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_animated_avatar_url: Option<String>,
    #[serde(default)]
    pub sender_dnd_enabled: bool,
    pub reminders: Vec<WireReminder>,
    pub recent_pings: Vec<WireInstantPing>,
    pub updated_at_ms: i64,
    /// The MQTT adapter publishes overflow on separate retained topics. Legacy
    /// contact-state JSON keeps the original fields and newest message window.
    #[serde(skip)]
    pub backlog_pages: Vec<Vec<WireInstantPing>>,
    /// Set by the receiving adapter based on the authenticated MQTT topic.
    #[serde(skip)]
    pub backlog_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WireLiveEvent {
    InstantPing {
        #[serde(default)]
        sender_user_id: Option<String>,
        sender_device_id: String,
        sender_name: String,
        sender_avatar_id: String,
        #[serde(default)]
        sender_custom_avatar_url: Option<String>,
        /// GIF avatar; `sender_custom_avatar_url` then stays empty for peers without GIF support.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender_animated_avatar_url: Option<String>,
        ping: WireInstantPing,
    },
    ProfileUpdated {
        #[serde(default)]
        sender_user_id: Option<String>,
        sender_device_id: String,
        sender_name: String,
        sender_avatar_id: String,
        #[serde(default)]
        sender_custom_avatar_url: Option<String>,
        /// GIF avatar; `sender_custom_avatar_url` then stays empty for peers without GIF support.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender_animated_avatar_url: Option<String>,
        #[serde(default)]
        sender_dnd_enabled: bool,
        updated_at_ms: i64,
    },
    Ack {
        #[serde(default)]
        sender_user_id: Option<String>,
        ref_id: String,
        #[serde(default)]
        source_kind: Option<crate::domain::PopupSourceKind>,
        #[serde(default)]
        occurrence_key: Option<String>,
        responder_name: String,
        timestamp_ms: i64,
    },
    Snooze {
        #[serde(default)]
        sender_user_id: Option<String>,
        ref_id: String,
        #[serde(default)]
        source_kind: Option<crate::domain::PopupSourceKind>,
        #[serde(default)]
        occurrence_key: Option<String>,
        responder_name: String,
        snoozed_until_ms: i64,
        /// Original user choice, preserved even when delivery is delayed. Older peers omit it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snooze_minutes: Option<i64>,
    },
}

impl WireStateSnapshot {
    /// Folds a received GIF avatar into `sender_custom_avatar_url`.
    pub fn with_animated_avatar(mut self) -> Self {
        self.sender_custom_avatar_url = crate::validation::join_animated_avatar(
            self.sender_custom_avatar_url.take(), self.sender_animated_avatar_url.take());
        self
    }
}

impl WireLiveEvent {
    /// Folds a received GIF avatar into `sender_custom_avatar_url`.
    pub fn with_animated_avatar(mut self) -> Self {
        if let WireLiveEvent::InstantPing { sender_custom_avatar_url, sender_animated_avatar_url, .. }
            | WireLiveEvent::ProfileUpdated { sender_custom_avatar_url, sender_animated_avatar_url, .. } = &mut self
        {
            *sender_custom_avatar_url = crate::validation::join_animated_avatar(
                sender_custom_avatar_url.take(), sender_animated_avatar_url.take());
        }
        self
    }
}

/// Only sealed data may travel through the publicly discoverable friend inbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WireContactRequest {
    Request { sealed: SealedRequestWire },
    /// Kept retained so offline devices can verify the signed removal as well.
    Withdrawn { request: SealedRequestWire, control: SealedControlWire },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "request", rename_all = "snake_case")]
pub enum WireInboxMessage {
    Request(WireContactRequest),
    /// Legacy code-key-only removal. It carries no proof and must never affect local requests.
    Withdrawn,
}

#[derive(Debug, Clone)]
pub enum SyncInbound {
    /// Secure removal is represented by `Some(WireContactRequest::Withdrawn { .. })`.
    /// `None` is reserved for legacy transport implementations and is not authenticated.
    ContactRequest { request_id: String, request: Option<WireContactRequest> },
    ContactSyncStarted,
    ContactCaughtUp { room_id: String },
    PairingRevoked { room_id: String },
    DeviceSnapshot(crate::device_sync::DeviceWireSnapshot),
    DeviceSyncStarted,
    DeviceSyncCaughtUp,
    StateSnapshot {
        contact_id: String,
        /// Authenticated transport context, checked again against the current pairing.
        room_id: String,
        snapshot: WireStateSnapshot,
    },
    LiveEvent {
        contact_id: String,
        /// Authenticated transport context, checked again against the current pairing.
        room_id: String,
        event: WireLiveEvent,
    },
    StatusChanged(SyncStatusInfo),
}

/// Decoupled transport abstraction so business logic does not depend on MQTT or any specific relay.
pub trait SyncTransport: Send + Sync {
    fn contact_preflight_enabled(&self) -> bool { false }
    fn activate_contact(&self, _room_id: String) {}
    fn authorize_devices(&self, _device_id: String) {}
    /// Release data subscriptions only after the service has checked device membership.
    fn activate_sync(&self, _device_id: String) {}
    fn publish_devices(&self, _room: RoomSubscription, _snapshot: crate::device_sync::DeviceWireSnapshot) {}
    fn reconfigure(
        &self,
        settings: SyncSettings,
        device_id: String,
        rooms: Vec<RoomSubscription>,
    );
    fn publish_state(&self, room: RoomSubscription, snapshot: WireStateSnapshot);
    fn publish_live(&self, room: RoomSubscription, event: WireLiveEvent);
    /// Retained sealed request or authenticated control in someone's inbox.
    /// `None` only clears an old retained packet and provides no authentication.
    fn publish_contact_request(&self, _inbox: RoomSubscription, _request_id: String, _request: Option<WireContactRequest>) {}
}

/// No-op transport useful for local-only mode and deterministic unit tests.
pub struct NoopSyncTransport;

impl SyncTransport for NoopSyncTransport {
    fn reconfigure(&self, _settings: SyncSettings, _device_id: String, _rooms: Vec<RoomSubscription>) {}
    fn publish_state(&self, _room: RoomSubscription, _snapshot: WireStateSnapshot) {}
    fn publish_live(&self, _room: RoomSubscription, _event: WireLiveEvent) {}
}

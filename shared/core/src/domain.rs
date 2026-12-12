use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    SelfUser,
    Partner,
    Family,
    Friend,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MessageDirection {
    SelfOnly,
    Outgoing,
    Incoming,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleRule {
    Daily {
        /// 24-hour times in "HH:MM" format (local timezone), sorted ascending.
        times: Vec<String>,
    },
    Once {
        /// Date in "YYYY-MM-DD" format (local timezone).
        date: String,
        /// Time in "HH:MM" format (local timezone).
        time: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AppLanguage {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "en")]
    En,
}

fn default_true() -> bool {
    true
}

fn default_quick_send_shortcut() -> String {
    crate::shortcut::DEFAULT_QUICK_SEND_SHORTCUT.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppPreferences {
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub language: AppLanguage,
    #[serde(default)]
    pub dnd_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_expand_popup: bool,
    #[serde(default = "default_true")]
    pub hide_popup_when_screen_sharing: bool,
    #[serde(default = "default_true")]
    pub auto_download_updates: bool,
    #[serde(default = "default_quick_send_shortcut")]
    pub quick_send_shortcut: String,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
            language: AppLanguage::Auto,
            dnd_enabled: false,
            auto_expand_popup: true,
            hide_popup_when_screen_sharing: true,
            auto_download_updates: true,
            quick_send_shortcut: default_quick_send_shortcut(),
        }
    }
}

/// A settings interaction changes only its own fields. Applying this under the
/// service lock preserves preferences received from another device meanwhile.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PreferencesPatch {
    pub theme_mode: Option<ThemeMode>,
    pub language: Option<AppLanguage>,
    pub dnd_enabled: Option<bool>,
    pub auto_expand_popup: Option<bool>,
    pub hide_popup_when_screen_sharing: Option<bool>,
    pub auto_download_updates: Option<bool>,
    pub quick_send_shortcut: Option<String>,
}

impl From<AppPreferences> for PreferencesPatch {
    fn from(value: AppPreferences) -> Self {
        Self {
            theme_mode: Some(value.theme_mode), language: Some(value.language),
            dnd_enabled: Some(value.dnd_enabled), auto_expand_popup: Some(value.auto_expand_popup),
            hide_popup_when_screen_sharing: Some(value.hide_popup_when_screen_sharing),
            auto_download_updates: Some(value.auto_download_updates),
            quick_send_shortcut: Some(value.quick_send_shortcut),
        }
    }
}

impl PreferencesPatch {
    pub(crate) fn apply(self, target: &mut AppPreferences) {
        if let Some(value) = self.theme_mode { target.theme_mode = value; }
        if let Some(value) = self.language { target.language = value; }
        if let Some(value) = self.dnd_enabled { target.dnd_enabled = value; }
        if let Some(value) = self.auto_expand_popup { target.auto_expand_popup = value; }
        if let Some(value) = self.hide_popup_when_screen_sharing { target.hide_popup_when_screen_sharing = value; }
        if let Some(value) = self.auto_download_updates { target.auto_download_updates = value; }
        if let Some(value) = self.quick_send_shortcut { target.quick_send_shortcut = value; }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    ReadyToInstall,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateStatusInfo {
    pub state: UpdateState,
    pub current_version: String,
    #[serde(default)]
    pub latest_version: Option<String>,
    #[serde(default)]
    pub release_notes: Option<String>,
    #[serde(default)]
    pub release_url: Option<String>,
    #[serde(default)]
    pub asset_name: Option<String>,
    #[serde(default)]
    pub asset_download_url: Option<String>,
    #[serde(default)]
    pub downloaded_path: Option<String>,
    #[serde(default)]
    pub downloaded_bytes: u64,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    #[serde(default)]
    pub last_checked_ms: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
}

impl UpdateStatusInfo {
    pub fn idle(current_version: impl Into<String>) -> Self {
        Self {
            state: UpdateState::Idle,
            current_version: current_version.into(),
            latest_version: None,
            release_notes: None,
            release_url: None,
            asset_name: None,
            asset_download_url: None,
            downloaded_path: None,
            downloaded_bytes: 0,
            total_bytes: None,
            last_checked_ms: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub device_id: String,
    pub display_name: String,
    pub avatar_id: String,
    #[serde(default)]
    pub custom_avatar_url: Option<String>,
    /// Personal code others enter to send a friend request. Shared by this user's devices;
    /// it only addresses an encrypted inbox and never grants access to existing rooms.
    #[serde(default)]
    pub friend_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    /// Effective display name for list, notification and history labels.
    pub name: String,
    /// Older data only saved the name. Preserve it as a remark until the user clears it.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub name_is_remark: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_nickname: Option<PeerNickname>,
    pub relation: RelationKind,
    pub avatar_id: String,
    #[serde(default)]
    pub custom_avatar_url: Option<String>,
    /// Shared pairing secret used for E2EE key derivation. Empty for self or unpaired contacts.
    #[serde(default)]
    pub pairing_secret: String,
    #[serde(default)]
    pub is_self: bool,
    /// Reflects whether this peer currently has Do-Not-Disturb enabled (synced live over E2EE).
    #[serde(default)]
    pub remote_dnd_enabled: bool,
    /// True once the peer has synced their own avatar/profile over E2EE.
    #[serde(default)]
    pub avatar_synced: bool,
    /// Set while a friend request sent to this person waits for their approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_request: Option<OutgoingContactRequest>,
    /// Explicit approval bound to a secure friend request; ordinary room state is not approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_approval: Option<crate::friend_crypto::SealedControlWire>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerNickname {
    pub name: String,
    pub updated_at_ms: i64,
}

pub(crate) const MAX_NAME_CHARS: usize = 40;
pub(crate) const UNKNOWN_PEER_NAME: &str = "TA";

fn is_true(value: &bool) -> bool {
    *value
}

impl Contact {
    pub(crate) fn set_remark(&mut self, remark: &str) {
        self.name_is_remark = !remark.is_empty();
        self.name = if self.name_is_remark {
            remark.to_string()
        } else {
            self.peer_nickname.as_ref().map_or(UNKNOWN_PEER_NAME, |nickname| &nickname.name).to_string()
        };
    }

    pub(crate) fn remember_nickname(&mut self, name: &str, updated_at_ms: i64) -> bool {
        let name: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
        if name.is_empty() || self.peer_nickname.as_ref().is_some_and(|known| known.updated_at_ms > updated_at_ms) {
            return false;
        }
        let label_changed = !self.name_is_remark && self.name != name;
        if label_changed {
            self.name = name.clone();
        }
        self.peer_nickname = Some(PeerNickname { name, updated_at_ms });
        label_changed
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OutgoingContactRequest {
    pub request_id: String,
    /// The other person's friend code, kept to resend or withdraw the request.
    pub friend_code: String,
    pub sent_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secure: Option<crate::friend_crypto::StoredOutgoing>,
}

/// A friend request received in this user's inbox. The room secret stays in the core.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredContactRequest {
    pub id: String,
    pub sender_user_id: String,
    pub sender_name: String,
    pub sender_avatar_id: String,
    #[serde(default)]
    pub sender_custom_avatar_url: Option<String>,
    /// The relationship as the receiver will see it (mirrors the sender's choice).
    pub relation: RelationKind,
    pub pairing_secret: String,
    pub received_at_ms: i64,
    #[serde(default)]
    pub inbox_friend_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secure: Option<crate::friend_crypto::Credentials>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_request: Option<crate::friend_crypto::SealedRequestWire>,
}

/// Durable request controls shared only through the same user's encrypted device room.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRequestControl {
    pub friend_code: String,
    pub request: crate::friend_crypto::SealedRequestWire,
    pub control: crate::friend_crypto::SealedControlWire,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContactRequestView {
    pub id: String,
    pub sender_name: String,
    pub sender_avatar_id: String,
    #[serde(default)]
    pub sender_custom_avatar_url: Option<String>,
    pub relation: RelationKind,
    pub received_at_ms: i64,
}

impl From<&StoredContactRequest> for ContactRequestView {
    fn from(v: &StoredContactRequest) -> Self {
        Self { id: v.id.clone(), sender_name: v.sender_name.clone(), sender_avatar_id: v.sender_avatar_id.clone(),
            sender_custom_avatar_url: v.sender_custom_avatar_url.clone(), relation: v.relation.clone(), received_at_ms: v.received_at_ms }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub sender_device_id: String,
    pub sender_name: String,
    pub sender_avatar_id: String,
    #[serde(default)]
    pub sender_custom_avatar_url: Option<String>,
    pub target_contact_id: String,
    pub target_name: String,
    pub direction: MessageDirection,
    pub schedule: ScheduleRule,
    pub enabled: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    /// Prevents double-firing within the same minute slot (e.g. "2026-12-01 11:00").
    #[serde(default)]
    pub last_fired_slot: Option<String>,
    /// Epoch milliseconds when a "稍后 10 分钟" snooze should re-trigger.
    #[serde(default)]
    pub snoozed_until_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstantPing {
    pub id: String,
    pub content: String,
    pub sender_device_id: String,
    pub sender_name: String,
    pub sender_avatar_id: String,
    #[serde(default)]
    pub sender_custom_avatar_url: Option<String>,
    pub target_contact_id: String,
    pub target_name: String,
    pub direction: MessageDirection,
    pub created_at_ms: i64,
    #[serde(default)]
    pub acknowledged_at_ms: Option<i64>,
    #[serde(default)]
    pub snoozed_until_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryKind {
    Daily,
    Once,
    Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryStatus {
    Scheduled,
    Sent,
    Delivered,
    Snoozed,
    Acknowledged,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub ref_id: String,
    pub title: String,
    pub peer_name: String,
    pub direction: MessageDirection,
    pub kind: HistoryKind,
    pub status: HistoryStatus,
    pub timestamp_ms: i64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PopupSourceKind {
    ScheduledReminder,
    InstantPing,
    /// Someone asked to pair; `id` is the request id. Local only: no receipts, history or peer acks.
    ContactRequest,
    /// The person a request was sent to approved it; `id` is the request id. Local only.
    ContactAccepted,
    /// A newer version can be downloaded; `message` is that version. Local runtime only.
    UpdateAvailable,
    /// A downloaded version is ready to install; `message` is that version. Local runtime only.
    UpdateReady,
}

impl PopupSourceKind {
    /// Friend-request notifications are local to this computer and never synchronized as receipts.
    pub fn is_contact_notice(&self) -> bool {
        matches!(self, Self::ContactRequest | Self::ContactAccepted)
    }

    /// Update notices follow the running updater and are never written to disk.
    pub fn is_update_notice(&self) -> bool {
        matches!(self, Self::UpdateAvailable | Self::UpdateReady)
    }

    /// Notices that never create receipts, history rows or peer acknowledgements.
    pub fn is_local_notice(&self) -> bool {
        self.is_contact_notice() || self.is_update_notice()
    }
}

/// The user asked to hear about this version again after `remind_at_ms`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateReminder {
    pub version: String,
    pub remind_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PopupPayload {
    pub id: String,
    #[serde(default)]
    pub occurrence_key: Option<String>,
    pub source_kind: PopupSourceKind,
    /// e.g. "定时提醒" or "来自 do"
    pub header_label: String,
    pub message: String,
    pub avatar_id: String,
    #[serde(default)]
    pub custom_avatar_url: Option<String>,
    pub sender_name: String,
    pub created_at_ms: i64,
    #[serde(default)]
    pub is_snooze_followup: bool,
    #[serde(default)]
    pub origin_contact_id: Option<String>,
    /// When false, Dynamic Island opens in compact pill state until clicked.
    #[serde(default)]
    pub auto_expand: bool,
    /// True for manual previews; these never create receipts or enter the unread queue.
    #[serde(default)]
    pub is_preview: bool,
    /// Translate the built-in sample while preserving a user's own reminder text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default_preview: bool,
    /// Number of additional missed/queued popups waiting after this one (0 when queue has only this item).
    #[serde(default)]
    pub queued_remaining: usize,
    /// True when this popup originated from a Daily recurring schedule (subject to stale-queue expiry).
    #[serde(default)]
    pub is_daily_reminder: bool,
    /// Friend-request notices: the relationship the request proposes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation: Option<RelationKind>,
    /// When this notification is a reply to an earlier message, holds the quoted original message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationRef {
    pub id: String,
    #[serde(default)]
    pub occurrence_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSettings {
    pub enabled: bool,
    pub broker_host: String,
    pub broker_port: u16,
    pub use_tls: bool,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            broker_host: "broker.emqx.io".to_string(),
            broker_port: 8883,
            use_tls: true,
            username: None,
            password: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncConnectionState {
    Disabled,
    Idle,
    Connecting,
    Connected,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncStatusInfo {
    pub state: SyncConnectionState,
    pub paired_rooms: usize,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_sync_ms: Option<i64>,
}

impl Default for SyncStatusInfo {
    fn default() -> Self {
        Self {
            state: SyncConnectionState::Idle,
            paired_rooms: 0,
            last_error: None,
            last_sync_ms: None,
        }
    }
}

/// Small local queue entry for an unread one-time occurrence beyond the popup limit.
/// Its title, sender and avatar are read from the reminder when it is presented.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeferredReminder {
    pub reminder_id: String,
    pub occurrence: String,
    pub created_at_ms: i64,
    pub is_snooze_followup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedState {
    pub schema_version: u32,
    pub profile: UserProfile,
    /// Private half of profile.friend_code, kept outside the UI-facing profile.
    #[serde(default)]
    pub friend_identity_secret: String,
    pub contacts: Vec<Contact>,
    pub reminders: Vec<Reminder>,
    pub instant_pings: Vec<InstantPing>,
    pub history: Vec<HistoryEntry>,
    pub sync_settings: SyncSettings,
    #[serde(default = "default_true")]
    pub autostart_enabled: bool,
    #[serde(default)]
    pub preferences: AppPreferences,
    /// Processed remote ping IDs so retained snapshots never re-popup already handled messages.
    #[serde(default)]
    pub seen_remote_ping_ids: Vec<String>,
    /// FIFO backlog of unread popups deferred during DND, screen-sharing, offline sync, or while another popup is active.
    #[serde(default)]
    pub pending_popups: Vec<PopupPayload>,
    /// Unread pings beyond the visible queue. The message itself remains in instant_pings.
    #[serde(default)]
    pub deferred_overflow_pings: std::collections::BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deferred_once_reminders: Vec<DeferredReminder>,
    /// Local display recovery only; never shared as another computer's delivery state.
    #[serde(default)]
    pub open_notification: Option<PopupPayload>,
    /// Local only: a deferred update notice and when to show it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_reminder: Option<UpdateReminder>,
    #[serde(default)]
    pub device_sync: crate::device_sync::DeviceSyncState,
    #[serde(default)]
    pub notification_receipts: Vec<crate::device_sync::NotificationReceipt>,
    #[serde(default)]
    pub delivered_snoozes: std::collections::BTreeMap<String, i64>,
    #[serde(default)]
    pub peer_reminder_versions: std::collections::BTreeMap<String, crate::device_sync::RecordVersion>,
    /// Cancellations left in an earlier recipient's room when a reminder moves.
    #[serde(default)]
    pub reminder_scope_tombstones: crate::device_sync::ReminderScopeTombstones,
    /// Permanently invalidated contact rooms and their control-publication credentials.
    #[serde(default)]
    pub revoked_pairings: std::collections::BTreeMap<String, String>,
    /// Friend requests waiting for this user's decision.
    #[serde(default)]
    pub contact_requests: Vec<StoredContactRequest>,
    /// Accepted or ignored request ids, so a resent retained request does not reappear.
    #[serde(default)]
    pub handled_contact_requests: Vec<String>,
    #[serde(default)]
    pub request_withdrawals: std::collections::BTreeMap<String,String>,
    #[serde(default)]
    pub secure_request_controls: std::collections::BTreeMap<String, StoredRequestControl>,
}

impl PersistedState {
    pub fn new_default() -> Self {
        let device_id = uuid::Uuid::new_v4().to_string();
        let friend_identity = crate::friend_crypto::Identity::generate();
        Self {
            schema_version: 1,
            profile: UserProfile {
                device_id,
                display_name: "我".to_string(),
                avatar_id: "girl_warm".to_string(),
                custom_avatar_url: None,
                friend_code: friend_identity.friend_code(),
            },
            friend_identity_secret: friend_identity.secret_hex(),
            contacts: vec![
                Contact {
                    id: "self".to_string(),
                    name: "我".to_string(),
                    name_is_remark: true,
                    peer_nickname: None,
                    relation: RelationKind::SelfUser,
                    avatar_id: "girl_warm".to_string(),
                    custom_avatar_url: None,
                    pairing_secret: String::new(),
                    is_self: true,
                    remote_dnd_enabled: false,
                    avatar_synced: true,
                    pending_request: None,
                    request_approval: None,
                },
                Contact {
                    id: "partner-default".to_string(),
                    name: "TA".to_string(),
                    name_is_remark: true,
                    peer_nickname: None,
                    relation: RelationKind::Partner,
                    avatar_id: "boy_beanie".to_string(),
                    custom_avatar_url: None,
                    pairing_secret: String::new(),
                    is_self: false,
                    remote_dnd_enabled: false,
                    avatar_synced: false,
                    pending_request: None,
                    request_approval: None,
                },
            ],
            reminders: Vec::new(),
            instant_pings: Vec::new(),
            history: Vec::new(),
            sync_settings: SyncSettings::default(),
            autostart_enabled: true,
            preferences: AppPreferences::default(),
            seen_remote_ping_ids: Vec::new(),
            pending_popups: Vec::new(),
            deferred_overflow_pings: Default::default(),
            deferred_once_reminders: Vec::new(),
            open_notification: None,
            update_reminder: None,
            device_sync: crate::device_sync::DeviceSyncState::default(),
            notification_receipts: Vec::new(),
            delivered_snoozes: std::collections::BTreeMap::new(),
            peer_reminder_versions: std::collections::BTreeMap::new(),
            reminder_scope_tombstones: Default::default(),
            revoked_pairings: std::collections::BTreeMap::new(),
            contact_requests: Vec::new(),
            handled_contact_requests: Vec::new(),
            request_withdrawals: std::collections::BTreeMap::new(),
            secure_request_controls: std::collections::BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReminderView {
    #[serde(flatten)]
    pub reminder: Reminder,
    pub next_trigger_label: Option<String>,
    pub next_trigger_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppStateSnapshot {
    pub device_sync: crate::device_sync::DeviceSyncView,
    pub profile: UserProfile,
    pub contacts: Vec<Contact>,
    #[serde(default)]
    pub recipient_tokens: std::collections::BTreeMap<String, String>,
    pub reminders: Vec<ReminderView>,
    pub instant_pings: Vec<InstantPing>,
    pub history: Vec<HistoryEntry>,
    pub sync_settings: SyncSettings,
    pub sync_status: SyncStatusInfo,
    pub autostart_enabled: bool,
    pub preferences: AppPreferences,
    pub app_version: String,
    pub update_status: UpdateStatusInfo,
    pub active_popup: Option<PopupPayload>,
    pub timezone_label: String,
    #[serde(default)]
    pub contact_requests: Vec<ContactRequestView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateReminderInput {
    pub title: String,
    pub target_contact_id: String,
    pub schedule: ScheduleRule,
}

/// 编辑已有的（自己创建的）提醒：内容、对象与时间规则整体替换。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateReminderInput {
    pub id: String,
    pub title: String,
    pub target_contact_id: String,
    pub schedule: ScheduleRule,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchReminderInput {
    pub id: String,
    pub title: Option<String>,
    pub target_contact_id: Option<String>,
    pub schedule: Option<ScheduleRule>,
    pub expected_target_contact_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SendInstantPingInput {
    pub content: String,
    pub target_contact_id: String,
    #[serde(default)]
    pub reply_to_id: Option<String>,
    #[serde(default)]
    pub reply_to_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertContactInput {
    pub id: Option<String>,
    pub name: String,
    pub relation: RelationKind,
    #[serde(default)]
    pub avatar_id: String,
    #[serde(default)]
    pub custom_avatar_url: Option<String>,
    #[serde(default)]
    pub pairing_secret: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchContactInput {
    pub id: String,
    pub name: Option<String>,
    pub relation: Option<RelationKind>,
}

/// Sends a friend request to the person who owns `friend_code`. `contact_id` reuses an unpaired contact.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendContactRequestInput {
    #[serde(default)]
    pub contact_id: Option<String>,
    #[serde(default)]
    pub name: String,
    pub relation: RelationKind,
    pub friend_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProfileInput {
    pub display_name: String,
    pub avatar_id: String,
    #[serde(default)]
    pub custom_avatar_url: Option<String>,
}

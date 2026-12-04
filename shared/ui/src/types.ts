export type RelationKind = "self_user" | "partner" | "family" | "friend";

export interface PopupInputRect { left: number; top: number; width: number; height: number }
export interface PopupInputFrame extends PopupInputRect { top_radius: number; bottom_radius: number; rounded: boolean }
export interface PopupInputRegion { frame: PopupInputFrame | null; menu: PopupInputRect | null }

export type MessageDirection = "self_only" | "outgoing" | "incoming";

export type ScheduleRule =
  | { type: "daily"; times: string[] }
  | { type: "once"; date: string; time: string };

export type ThemeMode = "system" | "light" | "dark";

export type AppLanguage = "auto" | "zh-CN" | "zh-TW" | "en";
export type ResolvedLanguage = "zh-CN" | "zh-TW" | "en";

export interface AppPreferences {
  theme_mode: ThemeMode;
  language: AppLanguage;
  dnd_enabled: boolean;
  auto_expand_popup: boolean;
  hide_popup_when_screen_sharing: boolean;
  auto_download_updates: boolean;
  quick_send_shortcut: string;
}

export type UpdateState =
  | "idle"
  | "checking"
  | "up_to_date"
  | "available"
  | "downloading"
  | "ready_to_install"
  | "error";

export interface UpdateStatusInfo {
  state: UpdateState;
  current_version: string;
  latest_version?: string | null;
  release_notes?: string | null;
  release_url?: string | null;
  asset_name?: string | null;
  asset_download_url?: string | null;
  downloaded_path?: string | null;
  downloaded_bytes: number;
  total_bytes?: number | null;
  last_checked_ms?: number | null;
  error?: string | null;
}

export interface UserProfile {
  device_id: string;
  display_name: string;
  avatar_id: string;
  custom_avatar_url?: string | null;
  /** 我的好友码：对方输入后向我发送好友请求 */
  friend_code: string;
}

export interface Contact {
  id: string;
  name: string;
  /** Older saved contacts used name as the remark. */
  name_is_remark?: boolean;
  peer_nickname?: { name: string; updated_at_ms: number } | null;
  relation: RelationKind;
  avatar_id: string;
  custom_avatar_url?: string | null;
  pairing_secret: string;
  /** Pairing eligibility from snapshots that omit room secrets. */
  is_paired?: boolean;
  is_self: boolean;
  remote_dnd_enabled: boolean;
  avatar_synced: boolean;
  /** 已向对方发送好友请求、等待对方同意 */
  pending_request?: OutgoingContactRequest | null;
}

export interface OutgoingContactRequest {
  request_id: string;
  friend_code: string;
  sent_at_ms: number;
}

/** 收到的好友请求（等待我同意） */
export interface ContactRequestView {
  id: string;
  sender_name: string;
  sender_avatar_id: string;
  sender_custom_avatar_url?: string | null;
  relation: RelationKind;
  received_at_ms: number;
}

export interface SendContactRequestInput {
  contact_id?: string | null;
  name: string;
  relation: RelationKind;
  friend_code: string;
}

export interface ReminderView {
  id: string;
  title: string;
  sender_device_id: string;
  sender_name: string;
  sender_avatar_id: string;
  sender_custom_avatar_url?: string | null;
  target_contact_id: string;
  target_name: string;
  direction: MessageDirection;
  schedule: ScheduleRule;
  enabled: boolean;
  created_at_ms: number;
  updated_at_ms: number;
  last_fired_slot?: string | null;
  snoozed_until_ms?: number | null;
  next_trigger_label?: string | null;
  next_trigger_ms?: number | null;
}

export interface InstantPing {
  id: string;
  content: string;
  sender_device_id: string;
  sender_name: string;
  sender_avatar_id: string;
  sender_custom_avatar_url?: string | null;
  target_contact_id: string;
  target_name: string;
  direction: MessageDirection;
  created_at_ms: number;
  acknowledged_at_ms?: number | null;
  snoozed_until_ms?: number | null;
  reply_to_id?: string | null;
  reply_to_message?: string | null;
}

export type HistoryKind = "daily" | "once" | "instant";
export type HistoryStatus =
  | "scheduled"
  | "sent"
  | "delivered"
  | "snoozed"
  | "acknowledged";

export interface HistoryEntry {
  id: string;
  ref_id: string;
  title: string;
  peer_name: string;
  direction: MessageDirection;
  kind: HistoryKind;
  status: HistoryStatus;
  timestamp_ms: number;
  detail: string;
}

export type PopupSourceKind =
  | "scheduled_reminder"
  | "instant_ping"
  /** 好友请求：灵动岛提供「稍后」与「同意」 */
  | "contact_request"
  /** 对方已同意我的好友请求 */
  | "contact_accepted"
  /** 发现新版本：message 为版本号，灵动岛提供「N 天后提醒我」与「下载」 */
  | "update_available"
  /** 新版本已下载：message 为版本号，灵动岛提供「N 天后提醒我」与「安装」 */
  | "update_ready";

/** Native geometry in logical points; the UI does not infer cutouts from Mac model names. */
export type PopupShape = "plain" | "notch" | "capsule";
export interface PopupPointer {
  x: number;
  y: number;
  inside_window: boolean;
}

export interface PopupLayout {
  shape: PopupShape;
  /** Hardware safe area in logical points for a notch or floating camera capsule. */
  top_inset: number;
  camera_width: number;
  camera_height: number;
  camera_top: number;
}

export interface PopupPayload {
  occurrence_key?: string | null;
  id: string;
  source_kind: PopupSourceKind;
  header_label: string;
  message: string;
  avatar_id: string;
  custom_avatar_url?: string | null;
  sender_name: string;
  created_at_ms: number;
  is_snooze_followup: boolean;
  origin_contact_id?: string | null;
  auto_expand: boolean;
  is_preview?: boolean;
  is_default_preview?: boolean;
  queued_remaining?: number;
  is_daily_reminder?: boolean;
  /** 好友请求通知：请求的关系 */
  relation?: RelationKind | null;
  /** 回复原消息内容（若本条为回复） */
  reply_to_message?: string | null;
}

export interface SyncSettings {
  enabled: boolean;
  broker_host: string;
  broker_port: number;
  use_tls: boolean;
  username?: string | null;
  password?: string | null;
}

export type SyncConnectionState =
  | "disabled"
  | "idle"
  | "connecting"
  | "connected"
  | "error";

export interface SyncStatusInfo {
  state: SyncConnectionState;
  paired_rooms: number;
  last_error?: string | null;
  last_sync_ms?: number | null;
}

export interface AppStateSnapshot {
  device_sync: DeviceSyncView;
  profile: UserProfile;
  contacts: Contact[];
  /** Present on snapshots that withhold room secrets. */
  paired_contact_ids?: string[];
  recipient_tokens?: Record<string, string>;
  reminders: ReminderView[];
  instant_pings: InstantPing[];
  history: HistoryEntry[];
  sync_settings: SyncSettings;
  sync_status: SyncStatusInfo;
  autostart_enabled: boolean;
  preferences: AppPreferences;
  app_version: string;
  update_status: UpdateStatusInfo;
  active_popup?: PopupPayload | null;
  timezone_label: string;
  /** 收到、等待我处理的好友请求（新到旧） */
  contact_requests: ContactRequestView[];
}

export interface DeviceSyncView {
  removed: boolean;
  enabled: boolean;
  user_id: string;
  device_name: string;
  devices: { id: string; name: string; updated_at_ms: number }[];
  ready: boolean;
  joining: boolean;
}

export interface NotificationRef { id: string; occurrence_key?: string | null; }

export interface CreateReminderInput {
  title: string;
  target_contact_id: string;
  schedule: ScheduleRule;
}

/** 编辑自己创建的提醒：内容、对象与时间规则整体替换（对应 Rust `UpdateReminderInput`）。 */
export interface UpdateReminderInput {
  id: string;
  title: string;
  target_contact_id: string;
  schedule: ScheduleRule;
}

export interface PatchReminderInput {
  id: string;
  expected_target_contact_id: string;
  title?: string;
  target_contact_id?: string;
  schedule?: ScheduleRule;
}

export interface SendInstantPingInput {
  content: string;
  target_contact_id: string;
  reply_to_id?: string | null;
  reply_to_message?: string | null;
}

export interface UpsertContactInput {
  id?: string | null;
  name: string;
  relation: RelationKind;
  avatar_id: string;
  custom_avatar_url?: string | null;
  pairing_secret: string;
}

export interface PatchContactInput {
  id: string;
  name?: string;
  relation?: RelationKind;
}

export interface UpdateProfileInput {
  display_name: string;
  avatar_id: string;
  custom_avatar_url?: string | null;
}

export interface BannerToast {
  title: string;
  subtitle?: string;
  actionLabel?: string;
  /** 「去配对」类操作要打开的对象编辑页 */
  actionContactId?: string;
  /** 默认 success；error 时改用错误样式，不显示绿色对勾图标 */
  variant?: "success" | "error";
}

export type WindowBackdrop = "none" | "acrylic" | "vibrancy";

/** System look & feel reported by the native shell (see shared/core PlatformAdapter). */
export interface SystemAppearance {
  /** Optional native shell identifier; older hosts keep the established shell styles. */
  platform?: string;
  accent_color?: string | null;
  accent_color_light?: string | null;
  accent_color_dark?: string | null;
  window_backdrop: WindowBackdrop;
  reduce_transparency: boolean;
  native_window_frame: boolean;
  /** Capture exclusion is separate from detecting sharing and pausing popup delivery. */
  popup_capture_supported?: boolean | null;
  /** Missing preserves the existing switch; false means sharing cannot pause delivery. */
  screen_share_suppression_supported?: boolean;
  /** A bare macOS debug executable cannot register a bundle as a login item. */
  autostart_supported?: boolean;
  /** Whether the native host supports registering a system-wide quick-send shortcut. */
  global_shortcut_supported?: boolean;
}

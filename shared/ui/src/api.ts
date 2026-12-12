import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { version as previewVersion } from "../package.json";
import { withDeviceLab } from "./dev/deviceLabApi";
import type {
  AppPreferences,
  AppStateSnapshot,
  NotificationRef,
  CreateReminderInput,
  PatchContactInput,
  PatchReminderInput,
  PopupPayload,
  PopupLayout,
  PopupPointer,
  PopupInputRegion,
  RelationKind,
  ScheduleRule,
  SendContactRequestInput,
  SendInstantPingInput,
  SyncSettings,
  SystemAppearance,
  UpdateProfileInput,
  UpdateReminderInput,
  UpsertContactInput,
} from "./types";
import { normalizePopupLayout, previewPopupLayout } from "./utils/popupLayout";
import { onceTimeHasPassed } from "./utils/scheduleDefaults";
import { canQuickSendTo } from "./utils/quickSend";
import { DEFAULT_QUICK_SEND_SHORTCUT } from "./utils/shortcut";

export const EVENT_STATE_CHANGED = "dearping://state";
export const EVENT_POPUP_TRIGGERED = "dearping://popup";
export const EVENT_POPUP_DISMISSED = "dearping://popup-dismiss";
export const EVENT_POPUP_LAYOUT = "dearping://popup-layout";
export const EVENT_POPUP_POINTER = "dearping://popup-pointer";
export const EVENT_POPUP_CLICK = "dearping://popup-click";
export const EVENT_POPUP_COLLAPSE = "dearping://popup-collapse";
export const EVENT_POPUP_QUICK_SEND = "dearping://popup-quick-send";
export const EVENT_PREPARE_QUIT = "dearping://prepare-quit";
export const EVENT_OPEN_SETTINGS = "dearping://open-settings";
export const EVENT_POPOVER_VISIBILITY = "dearping://popover-visibility";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const PREVIEW_AUTO_EXPAND_KEY = "dearping_preview_auto_expand";
const PREVIEW_AUTOSTART_KEY = "dearping_preview_autostart";
const PREVIEW_LANGUAGE_KEY = "dearping_preview_language";
const PREVIEW_SHORTCUT_KEY = "dearping_preview_quick_send_shortcut";

function readPreviewShortcut(): string {
  try {
    const raw = window.localStorage.getItem(PREVIEW_SHORTCUT_KEY);
    if (typeof raw === "string") return raw;
  } catch {
    // ignore storage errors
  }
  return DEFAULT_QUICK_SEND_SHORTCUT;
}

function readPreviewBoolean(key: string, fallback: boolean): boolean {
  try {
    const raw = window.localStorage.getItem(key);
    if (raw === "true") return true;
    if (raw === "false") return false;
  } catch {
    // ignore storage errors in restricted contexts
  }
  return fallback;
}

function defaultAvatarForRelation(relation: RelationKind): string {
  switch (relation) {
    case "partner":
      return "boy_beanie";
    case "family":
      return "family_elder";
    case "friend":
      return "bestie_star";
    default:
      return "girl_warm";
  }
}

function readPreviewLanguage(): AppPreferences["language"] {
  try {
    const v = window.localStorage.getItem(PREVIEW_LANGUAGE_KEY);
    if (v === "zh-CN" || v === "zh-TW" || v === "en" || v === "auto") return v;
  } catch {
    // ignore storage errors
  }
  return "auto";
}

let previewDeviceCode = "";
let previewUpdateHash: string | undefined;
const mockState: AppStateSnapshot = {
  device_sync: { enabled: false, user_id: "preview-dev", device_name: "浏览器预览", devices: [], ready: false, joining: false, removed: false },
  profile: {
    device_id: "preview-dev",
    display_name: "CR",
    avatar_id: "girl_warm",
    custom_avatar_url: null,
    friend_code: "DPF2-" + "8A90F72C6BE4213D".repeat(4),
  },
  contacts: [
    {
      id: "self",
      name: "CR",
      relation: "self_user",
      avatar_id: "girl_warm",
      custom_avatar_url: null,
      pairing_secret: "",
      is_self: true,
      remote_dnd_enabled: false,
      avatar_synced: true,
    },
    {
      id: "partner-default",
      name: "老公",
      relation: "partner",
      avatar_id: "boy_beanie",
      custom_avatar_url: null,
      pairing_secret: "",
      is_self: false,
      remote_dnd_enabled: true,
      avatar_synced: true,
    },
    {
      id: "family-mom",
      name: "妈妈",
      peer_nickname: { name: "妈妈", updated_at_ms: 0 },
      relation: "family",
      avatar_id: "family_elder",
      custom_avatar_url: null,
      pairing_secret: "DP-MOM-2026-HOME",
      is_self: false,
      remote_dnd_enabled: false,
      avatar_synced: true,
    },
    {
      id: "friend-yu",
      name: "小宇",
      peer_nickname: { name: "小宇", updated_at_ms: 0 },
      relation: "friend",
      avatar_id: "bestie_star",
      custom_avatar_url: null,
      pairing_secret: "DP-FRD-2026-YUYU",
      is_self: false,
      remote_dnd_enabled: false,
      avatar_synced: true,
    },
  ],
  reminders: [],
  instant_pings: [],
  history: [],
  sync_settings: {
    enabled: true,
    broker_host: "broker.emqx.io",
    broker_port: 8883,
    use_tls: true,
    username: null,
    password: null,
  },
  sync_status: {
    state: "idle",
    paired_rooms: 0,
  },
  autostart_enabled: readPreviewBoolean(PREVIEW_AUTOSTART_KEY, true),
  preferences: {
    theme_mode: "system",
    language: readPreviewLanguage(),
    dnd_enabled: false,
    auto_expand_popup: readPreviewBoolean(PREVIEW_AUTO_EXPAND_KEY, true),
    hide_popup_when_screen_sharing: true,
    auto_download_updates: true,
    quick_send_shortcut: readPreviewShortcut(),
  },
  app_version: previewVersion,
  update_status: {
    state: "idle",
    current_version: previewVersion,
    latest_version: null,
    release_notes: null,
    release_url: "https://github.com/NCFXZ/DearPing/releases/latest",
    asset_name: null,
    asset_download_url: null,
    downloaded_path: null,
    downloaded_bytes: 0,
    total_bytes: null,
    last_checked_ms: null,
    error: null,
  },
  active_popup: null,
  timezone_label: "中国标准时间",
  // 网页预览：一条待处理的好友请求，用于查看红点与请求卡片
  contact_requests: [
    {
      id: "preview-request-1",
      sender_name: "阿杰",
      sender_avatar_id: "boy_sunny",
      sender_custom_avatar_url: null,
      relation: "friend",
      received_at_ms: Date.now() - 5 * 60 * 1000,
    },
  ],
};

function previewFriendCode(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  bytes[31] &= 0x7f;
  return "DPF2-" + Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("").toUpperCase();
}

/** 预览接受完整的 DPF2 地址，统一大小写及分隔符。 */
function normalizePreviewFriendCode(raw: string): string | null {
  const compact = raw.replace(/[\s-]/g, "").toUpperCase();
  return /^DPF2[0-9A-F]{64}$/.test(compact) ? "DPF2-" + compact.slice(4) : null;
}

const previewStateListeners = new Set<(state: AppStateSnapshot) => void>();
const previewPopupTriggerListeners = new Set<(payload: PopupPayload) => void>();
export interface QuickSendState { revision: number; open: boolean }

function readPairingFlags(state: AppStateSnapshot): AppStateSnapshot {
  if (!state.paired_contact_ids) return state;
  const pairedIds = new Set(state.paired_contact_ids);
  return { ...state, contacts: state.contacts.map(contact => ({ ...contact, is_paired: pairedIds.has(contact.id) })) };
}

const previewQuickSendListeners = new Set<(state: QuickSendState) => void>();
const quickSendDemo = typeof window !== "undefined" && window.location.hash.includes("demo=quick-send");
let previewQuickSendState: QuickSendState = { revision: quickSendDemo ? 1 : 0, open: quickSendDemo };
const previewPopupQueue: PopupPayload[] = [];

/** 与后端 scheduler::format_trigger_label 同格式：今天 / 明天 / M月D日 + HH:mm（界面层再本地化） */
function previewOnceTriggerLabel(date: string, time: string): string {
  const [y, m, d] = date.split("-").map(Number);
  const target = new Date(y, (m || 1) - 1, d || 1);
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const days = Math.round((target.getTime() - today.getTime()) / 86_400_000);
  if (days === 0) return `今天 ${time}`;
  if (days === 1) return `明天 ${time}`;
  return `${target.getMonth() + 1}月${target.getDate()}日 ${time}`;
}

function emitPreviewState(): AppStateSnapshot {
  const snap = structuredClone(mockState);
  previewStateListeners.forEach((cb) => cb(snap));
  return snap;
}

function buildPreviewPopupFromHash(): PopupPayload {
  const hash = typeof window !== "undefined" ? window.location.hash : "";
  const now = Date.now();
  const autoExpand = readPreviewBoolean(PREVIEW_AUTO_EXPAND_KEY, true);

  // 好友请求 / 已同意通知（与发送端 contact_request / contact_accepted 一致）
  if (hash.includes("demo=request") || hash.includes("demo=accepted")) {
    const request = hash.includes("demo=request");
    const sender = mockState.contact_requests[0];
    return {
      id: request ? sender?.id ?? "preview-request-1" : "demo-accepted",
      source_kind: request ? "contact_request" : "contact_accepted",
      header_label: "好友请求",
      message: "",
      avatar_id: sender?.sender_avatar_id ?? "boy_sunny",
      sender_name: sender?.sender_name ?? "阿杰",
      created_at_ms: now,
      is_snooze_followup: false,
      auto_expand: autoExpand,
      is_preview: true,
      queued_remaining: 0,
      relation: sender?.relation ?? "friend",
    };
  }

  if (hash.includes("demo=reply-long")) {
    return {
      id: "demo-reply-long",
      source_kind: "instant_ping",
      header_label: "回复 今天降温很厉害，出门记得把围巾戴上，晚上加班别太晚，我已经把你最喜欢的玉米排骨汤炖好了",
      reply_to_message: "今天降温很厉害，出门记得把围巾戴上，晚上加班别太晚，我已经把你最喜欢的玉米排骨汤炖好了",
      message: "收到啦，已经戴上围巾了，马上就回家喝汤~",
      avatar_id: "boy_beanie",
      sender_name: "老公",
      created_at_ms: now - 30_000,
      is_snooze_followup: false,
      origin_contact_id: "family-mom",
      auto_expand: true,
      is_preview: true,
      queued_remaining: 0,
    };
  }

  if (hash.includes("demo=reply")) {
    return {
      id: "demo-reply",
      source_kind: "instant_ping",
      header_label: "回复 记得喝水！",
      reply_to_message: "记得喝水！",
      message: "好哒，这就去倒一杯温水~",
      avatar_id: "boy_beanie",
      sender_name: "老公",
      created_at_ms: now - 15_000,
      is_snooze_followup: false,
      origin_contact_id: "family-mom",
      auto_expand: true,
      is_preview: true,
      queued_remaining: 0,
    };
  }

  if (hash.includes("demo=long")) {
    return {
      id: "demo-long",
      source_kind: "instant_ping",
      header_label: "来自 老公",
      message:
        "今天降温很厉害，出门记得把围巾戴上，晚上加班别太晚，我已经把你最喜欢的玉米排骨汤炖好了，回来就能趁热喝呀！还有别忘了带钥匙和充电器，到楼下提前给我发消息我下楼接你~",
      avatar_id: "boy_beanie",
      sender_name: "老公",
      created_at_ms: now - 12 * 60_000,
      is_snooze_followup: false,
      origin_contact_id: "family-mom",
      auto_expand: true,
      is_preview: true,
      queued_remaining: 0,
    };
  }

  if (hash.includes("demo=queue")) {
    previewPopupQueue.length = 0;
    previewPopupQueue.push(
      {
        id: "demo-q-2",
        source_kind: "instant_ping",
        header_label: "来自 老公",
        message: "起床了吗？我把早餐留在餐桌上了，热两分钟就能吃。",
        avatar_id: "boy_beanie",
        sender_name: "老公",
        created_at_ms: now - 2 * 3_600_000,
        is_snooze_followup: false,
        auto_expand: true,
        is_preview: true,
        queued_remaining: 1,
      },
      {
        id: "demo-q-3",
        source_kind: "instant_ping",
        header_label: "来自 妈妈",
        message: "周末回家吃饭呀，做了你爱吃的红烧肉！",
        avatar_id: "family_elder",
        sender_name: "妈妈",
        created_at_ms: now - 15_000,
        is_snooze_followup: false,
        auto_expand: true,
        is_preview: true,
        queued_remaining: 0,
      }
    );
    return {
      id: "demo-q-1",
      source_kind: "instant_ping",
      header_label: "来自 老公",
      message: "昨晚看你开了请勿打扰就没打扰你，早点休息晚安啦~",
      avatar_id: "boy_beanie",
      sender_name: "老公",
      created_at_ms: now - 24 * 3_600_000,
      is_snooze_followup: false,
      auto_expand: true,
      is_preview: true,
      queued_remaining: 2,
    };
  }

  return {
    id: "demo",
    source_kind: "instant_ping",
    header_label: "来自 老公",
    message: "记得喝水！",
    avatar_id: "boy_beanie",
    sender_name: "老公",
    created_at_ms: now - 2 * 60_000,
    is_snooze_followup: false,
    origin_contact_id: "family-mom",
    auto_expand: autoExpand,
    is_preview: true,
    is_default_preview: true,
    queued_remaining: 0,
  };
}

if (typeof window !== "undefined" && !isTauriRuntime()) {
  (
    window as unknown as {
      __dearpingPreviewSetUpdateState?: (
        patch: Partial<AppStateSnapshot["update_status"]>
      ) => void;
    }
  ).__dearpingPreviewSetUpdateState = (patch) => {
    mockState.update_status = { ...mockState.update_status, ...patch };
    emitPreviewState();
  };
}

const baseApi = {
  async getPendingSettingsRequest(): Promise<number> {
    return isTauriRuntime() ? invoke<number>("get_pending_settings_request") : 0;
  },

  async acknowledgeSettingsRequest(revision: number): Promise<void> {
    if (isTauriRuntime()) await invoke("acknowledge_settings_request", { revision });
  },

  async onOpenSettings(cb: (revision: number) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<number>(EVENT_OPEN_SETTINGS, event => cb(event.payload));
  },

  async createMyDeviceCode(deviceName: string): Promise<string> {
    if (!isTauriRuntime()) {
      const bytes = crypto.getRandomValues(new Uint8Array(16));
      const hex = Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("").toUpperCase();
      const code = previewDeviceCode ||= `DP-MY-${hex.match(/.{4}/g)!.join("-")}`;
      mockState.device_sync = { ...mockState.device_sync, enabled: true, device_name: deviceName.trim(), ready: true,
        devices: [{ id: mockState.profile.device_id, name: deviceName.trim(), updated_at_ms: Date.now() }] };
      emitPreviewState(); return code;
    }
    return invoke<string>("create_my_device_code", { deviceName });
  },
  async joinMyDevices(code: string, deviceName: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) throw "device_preview_link";
    return invoke<AppStateSnapshot>("join_my_devices", { code, deviceName });
  },
  async renameMyDevice(deviceName: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.device_sync.device_name = deviceName.trim();
      mockState.device_sync.devices = mockState.device_sync.devices.map(d => d.id === mockState.profile.device_id ? { ...d, name: deviceName.trim() } : d);
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("rename_my_device", { deviceName });
  },
  async removeMyDevice(deviceId: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      if (deviceId === mockState.profile.device_id) throw "cannot_remove_current_device";
      mockState.device_sync.devices = mockState.device_sync.devices.filter(d => d.id !== deviceId);
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("remove_my_device", { deviceId });
  },
  async getSystemAppearance(): Promise<SystemAppearance> {
    if (!isTauriRuntime()) {
      return {
        window_backdrop: "acrylic",
        reduce_transparency: false,
        native_window_frame: false,
      };
    }
    return invoke<SystemAppearance>("get_system_appearance");
  },

  async getAppState(): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const hash = typeof window !== "undefined" ? window.location.hash : "";
      if (hash.includes("demo=quick-send") && !mockState.instant_pings.some((p) => p.id === "demo-qs-last-out")) {
        const now = Date.now();
        mockState.instant_pings.unshift({
          id: "demo-qs-last-out",
          content: "晚上想吃什么呀？",
          sender_device_id: mockState.profile.device_id,
          sender_name: mockState.profile.display_name,
          sender_avatar_id: mockState.profile.avatar_id,
          sender_custom_avatar_url: mockState.profile.custom_avatar_url,
          target_contact_id: "family-mom",
          target_name: "妈妈",
          direction: "outgoing",
          created_at_ms: now - 10 * 60_000,
        });
      }
      if (hash.includes("demo=history") && !mockState.history.some((h) => h.id === "demo-hist-in-1")) {
        const now = Date.now();
        mockState.instant_pings.unshift(
          {
            id: "demo-ping-in-1",
            content: "晚上回家吃饭呀，做了你爱吃的红烧肉！",
            sender_device_id: "peer-mom",
            sender_name: "妈妈",
            sender_avatar_id: "family_elder",
            sender_custom_avatar_url: null,
            target_contact_id: "family-mom",
            target_name: mockState.profile.display_name,
            direction: "incoming",
            created_at_ms: now - 5 * 60_000,
            acknowledged_at_ms: now - 4 * 60_000,
          },
          {
            id: "demo-ping-out-1",
            content: "记得按时吃午饭~",
            sender_device_id: mockState.profile.device_id,
            sender_name: mockState.profile.display_name,
            sender_avatar_id: mockState.profile.avatar_id,
            sender_custom_avatar_url: mockState.profile.custom_avatar_url,
            target_contact_id: "family-mom",
            target_name: "妈妈",
            direction: "outgoing",
            created_at_ms: now - 30 * 60_000,
          }
        );
        mockState.history.unshift(
          {
            id: "demo-hist-in-1",
            ref_id: "demo-ping-in-1",
            title: "晚上回家吃饭呀，做了你爱吃的红烧肉！",
            peer_name: "妈妈",
            direction: "incoming",
            kind: "instant",
            status: "acknowledged",
            timestamp_ms: now - 4 * 60_000,
            detail: "已点击「知道啦」",
          },
          {
            id: "demo-hist-out-1",
            ref_id: "demo-ping-out-1",
            title: "记得按时吃午饭~",
            peer_name: "妈妈",
            direction: "outgoing",
            kind: "instant",
            status: "sent",
            timestamp_ms: now - 30 * 60_000,
            detail: "立即发送给 妈妈",
          }
        );
      }
      if (hash === previewUpdateHash) return structuredClone(mockState);
      previewUpdateHash = hash;
      if (hash.includes("update-demo=downloading")) {
        mockState.update_status = {
          ...mockState.update_status,
          state: "downloading",
          latest_version: "0.2.0",
          downloaded_bytes: 6400,
          total_bytes: 10000,
          error: null,
        };
      } else if (hash.includes("update-demo=ready")) {
        mockState.update_status = {
          ...mockState.update_status,
          state: "ready_to_install",
          latest_version: "0.2.0",
          downloaded_bytes: 10000,
          total_bytes: 10000,
          error: null,
        };
      } else if (hash.includes("update-demo=error")) {
        mockState.update_status = {
          ...mockState.update_status,
          state: "error",
          error: "Network timeout",
        };
      } else if (hash === "" || hash === "#") {
        if (mockState.update_status.state !== "up_to_date" && mockState.update_status.state !== "checking") {
          mockState.update_status = {
            ...mockState.update_status,
            state: "idle",
            error: null,
          };
        }
      }
      return structuredClone(mockState);
    }
    return readPairingFlags(await invoke<AppStateSnapshot>("get_app_state"));
  },

  async getActivePopup(): Promise<PopupPayload | null> {
    if (!isTauriRuntime()) {
      const hash = typeof window !== "undefined" ? window.location.hash : "";
      if (hash.includes("demo=quick-send")) return mockState.active_popup ?? null;
      return mockState.active_popup ?? buildPreviewPopupFromHash();
    }
    return invoke<PopupPayload | null>("get_active_popup");
  },

  async setPopupInputRegion(region: PopupInputRegion): Promise<void> {
    if (isTauriRuntime()) await invoke("set_popup_input_region", { region });
  },

  async setPopupFocusable(focusable: boolean): Promise<void> {
    if (isTauriRuntime()) await invoke("set_popup_focusable", { focusable });
  },

  async getQuickSendOpen(): Promise<QuickSendState> {
    if (!isTauriRuntime()) return previewQuickSendState;
    return invoke<QuickSendState>("get_quick_send_open");
  },

  async closeQuickSend(revision: number): Promise<void> {
    if (!isTauriRuntime()) {
      if (previewQuickSendState.open && previewQuickSendState.revision === revision) {
        previewQuickSendState = { revision: revision + 1, open: false };
      }
      return;
    }
    await invoke("close_quick_send", { revision });
  },

  async triggerQuickSend(): Promise<void> {
    if (!isTauriRuntime()) {
      previewQuickSendState = {
        revision: previewQuickSendState.revision + 1,
        open: !previewQuickSendState.open,
      };
      previewQuickSendListeners.forEach((cb) => cb(previewQuickSendState));
      return;
    }
    await invoke("trigger_quick_send");
  },

  async setShortcutRecording(recording: boolean): Promise<void> {
    if (isTauriRuntime()) await invoke("set_shortcut_recording", { recording });
  },

  async onPopupQuickSend(cb: (state: QuickSendState) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) {
      previewQuickSendListeners.add(cb);
      return () => {
        previewQuickSendListeners.delete(cb);
      };
    }
    return listen<QuickSendState>(EVENT_POPUP_QUICK_SEND, (event) => cb(event.payload));
  },

  async getPopupLayout(): Promise<PopupLayout> {
    if (!isTauriRuntime()) return previewPopupLayout(window.location.search, import.meta.env.DEV);
    return normalizePopupLayout(await invoke<PopupLayout>("popup_layout"));
  },

  async onPopupClick(cb: (pointer: PopupPointer) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<PopupPointer>(EVENT_POPUP_CLICK, event => cb(event.payload));
  },

  async onPopupPointer(cb: (pointer: PopupPointer) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<PopupPointer>(EVENT_POPUP_POINTER, event => cb(event.payload));
  },

  async onPopupLayoutChanged(cb: (layout: PopupLayout) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<PopupLayout>(EVENT_POPUP_LAYOUT, event => cb(normalizePopupLayout(event.payload)));
  },

  async onPopupPrepare(cb: (ticket: number) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<number>("dearping://popup-prepare", event => cb(event.payload), { target: "popup" });
  },

  async popupFrameReady(ticket: number): Promise<void> {
    if (isTauriRuntime()) await invoke("popup_frame_ready", { ticket });
  },

  async createReminder(input: CreateReminderInput, expectedRecipient?: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const contact =
        mockState.contacts.find((c) => c.id === input.target_contact_id) ??
        mockState.contacts[0];
      const now = Date.now();
      if (input.schedule.type === "once" && onceTimeHasPassed(input.schedule.date, input.schedule.time, now)) throw "once_time_in_past";
      mockState.reminders.unshift({
        id: `preview-rem-${now}`,
        title: input.title.trim(),
        sender_device_id: mockState.profile.device_id,
        sender_name: mockState.profile.display_name,
        sender_avatar_id: mockState.profile.avatar_id,
        sender_custom_avatar_url: mockState.profile.custom_avatar_url,
        target_contact_id: contact.id,
        target_name: contact.name,
        direction: contact.is_self ? "self_only" : "outgoing",
        schedule: input.schedule,
        enabled: true,
        created_at_ms: now,
        updated_at_ms: now,
        next_trigger_label:
          input.schedule.type === "daily"
            ? `今天 ${input.schedule.times[0] ?? "11:00"}`
            : previewOnceTriggerLabel(input.schedule.date, input.schedule.time),
      });
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("create_reminder", { input, expectedRecipient });
  },

  async updateReminder(input: UpdateReminderInput): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const rem = mockState.reminders.find((r) => r.id === input.id);
      if (!rem) throw "提醒不存在";
      return baseApi.patchReminder({ ...input, expected_target_contact_id: rem.target_contact_id });
    }
    return invoke<AppStateSnapshot>("update_reminder", { input });
  },

  async patchReminder(input: PatchReminderInput, expectedRecipient?: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const rem = mockState.reminders.find((r) => r.id === input.id);
      if (!rem) throw "提醒不存在";
      if (rem.direction === "incoming") throw "对方设置的提醒不能修改";
      if (rem.target_contact_id !== input.expected_target_contact_id) throw "reminder_recipient_changed";
      const contact = mockState.contacts.find(c => c.id === (input.target_contact_id ?? rem.target_contact_id));
      if (!contact) throw "未找到对应的提醒对象";
      const proposed = input.schedule ?? rem.schedule;
      const schedule: ScheduleRule =
        proposed.type === "daily"
          ? {
              type: "daily",
              times: Array.from(new Set(proposed.times)).sort(),
            }
          : proposed;
      const scheduleChanged = JSON.stringify(rem.schedule) !== JSON.stringify(schedule);
      if (scheduleChanged && schedule.type === "once" && onceTimeHasPassed(schedule.date, schedule.time)) throw "once_time_in_past";
      const timingChanged = rem.target_contact_id !== contact.id || scheduleChanged;
      Object.assign(rem, {
        title: input.title?.trim() ?? rem.title,
        target_contact_id: contact.id,
        target_name: contact.name,
        direction: contact.is_self ? "self_only" : "outgoing",
        schedule,
        updated_at_ms: Date.now(),
        enabled: rem.enabled || (scheduleChanged && rem.schedule.type === "once" &&
          (rem.last_fired_slot != null || onceTimeHasPassed(rem.schedule.date, rem.schedule.time))),
        last_fired_slot: timingChanged ? null : rem.last_fired_slot,
        snoozed_until_ms: timingChanged ? null : rem.snoozed_until_ms,
        next_trigger_label: !timingChanged ? rem.next_trigger_label :
          schedule.type === "daily"
            ? `今天 ${schedule.times[0] ?? "11:00"}`
            : previewOnceTriggerLabel(schedule.date, schedule.time),
      });
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("patch_reminder", { input, expectedRecipient });
  },

  async toggleReminder(reminderId: string, enabled: boolean): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const rem = mockState.reminders.find((r) => r.id === reminderId);
      if (rem) {
        const { schedule } = rem;
        if (enabled && schedule.type === "once" && (rem.last_fired_slot === `${schedule.date} ${schedule.time}` ||
          onceTimeHasPassed(schedule.date, schedule.time))) throw "once_time_in_past";
        rem.enabled = enabled;
        if (!enabled) rem.snoozed_until_ms = null;
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("toggle_reminder", { reminderId, enabled });
  },

  async deleteReminder(reminderId: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.reminders = mockState.reminders.filter((r) => r.id !== reminderId);
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("delete_reminder", { reminderId });
  },

  async deleteHistory(id: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.history = mockState.history.filter(entry => entry.id !== id);
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("delete_history", { id });
  },

  async sendInstantPing(input: SendInstantPingInput, expectedRecipient?: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const contact =
        mockState.contacts.find((c) => c.id === input.target_contact_id) ??
        mockState.contacts[0];
      const now = Date.now();
      const replyToMessage = input.reply_to_message?.trim() || null;
      const replyToId = input.reply_to_id?.trim() || null;
      mockState.instant_pings.unshift({
        id: `preview-ping-${now}`,
        content: input.content.trim(),
        sender_device_id: mockState.profile.device_id,
        sender_name: mockState.profile.display_name,
        sender_avatar_id: mockState.profile.avatar_id,
        sender_custom_avatar_url: mockState.profile.custom_avatar_url,
        target_contact_id: contact.id,
        target_name: contact.name,
        direction: contact.is_self ? "self_only" : "outgoing",
        created_at_ms: now,
        reply_to_id: replyToId,
        reply_to_message: replyToMessage,
      });
      // 与 Rust 端一致：发出即时消息时写入一条「已发送」记录（ref_id = 消息 id）
      mockState.history.unshift({
        id: `preview-hist-${now}`,
        ref_id: `preview-ping-${now}`,
        title: input.content.trim(),
        peer_name: contact.name,
        direction: contact.is_self ? "self_only" : "outgoing",
        kind: "instant",
        status: "sent",
        timestamp_ms: now,
        detail: replyToMessage ? `回复 ${contact.name}` : `立即发送给 ${contact.name}`,
      });
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("send_instant_ping", { input, expectedRecipient });
  },

  async sendQuickPing(input: SendInstantPingInput, revision: number, expectedRecipient?: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      if (!previewQuickSendState.open || previewQuickSendState.revision !== revision) {
        throw "Quick send session is no longer open";
      }
      if (!canQuickSendTo(mockState.contacts.find((contact) => contact.id === input.target_contact_id))) {
        throw "quick_send_recipient_unavailable";
      }
      return baseApi.sendInstantPing(input);
    }
    return invoke<AppStateSnapshot>("send_quick_ping", { input, revision, expectedRecipient });
  },

  async updateProfile(input: UpdateProfileInput): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.profile.display_name = input.display_name.trim();
      mockState.profile.avatar_id = input.avatar_id;
      mockState.profile.custom_avatar_url = input.custom_avatar_url ?? null;
      const selfContact = mockState.contacts.find((c) => c.is_self);
      if (selfContact) {
        selfContact.name = mockState.profile.display_name;
        selfContact.avatar_id = input.avatar_id;
        selfContact.custom_avatar_url = input.custom_avatar_url ?? null;
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("update_profile", { input });
  },

  async upsertContact(input: UpsertContactInput): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const name = input.name.trim();
      if (input.id) {
        const existing = mockState.contacts.find((c) => c.id === input.id);
        if (existing) {
          existing.name_is_remark = Boolean(name);
          existing.name = name || existing.peer_nickname?.name || "TA";
          existing.relation = input.relation;
          existing.pairing_secret = input.pairing_secret.trim();
        }
      } else {
        mockState.contacts.push({
          id: `preview-contact-${Date.now()}`,
          name,
          relation: input.relation,
          avatar_id: input.avatar_id || defaultAvatarForRelation(input.relation),
          custom_avatar_url: null,
          pairing_secret: input.pairing_secret.trim(),
          is_self: false,
          remote_dnd_enabled: false,
          avatar_synced: false,
        });
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("upsert_contact", { input });
  },

  async patchContact(input: PatchContactInput): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const contact = mockState.contacts.find(c => c.id === input.id && !c.is_self);
      if (!contact) throw "未找到对应的提醒对象";
      if (input.name !== undefined) {
        const name = input.name.trim();
        contact.name_is_remark = Boolean(name);
        contact.name = name || contact.peer_nickname?.name || "TA";
      }
      if (input.relation !== undefined) contact.relation = input.relation;
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("patch_contact", { input });
  },

  async deleteContact(contactId: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.contacts = mockState.contacts.filter(
        (c) => c.is_self || c.id !== contactId
      );
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("delete_contact", { contactId });
  },

  async sendContactRequest(input: SendContactRequestInput): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const code = normalizePreviewFriendCode(input.friend_code);
      if (!code) throw "invalid_friend_code";
      if (code === mockState.profile.friend_code) throw "own_friend_code";
      const pending = { request_id: `preview-out-${Date.now()}`, friend_code: code, sent_at_ms: Date.now() };
      const existing = input.contact_id ? mockState.contacts.find((c) => c.id === input.contact_id) : undefined;
      const name = input.name.trim();
      if (existing) {
        existing.name_is_remark = Boolean(name);
        existing.name = name || existing.peer_nickname?.name || "TA";
        existing.relation = input.relation;
        existing.pairing_secret ||= `DP-REQ-PREVIEW-${Date.now()}`;
        existing.pending_request = pending;
        existing.avatar_synced = false;
      } else {
        mockState.contacts.push({
          id: `preview-contact-${Date.now()}`,
          name: name || "TA",
          name_is_remark: Boolean(name),
          relation: input.relation,
          avatar_id: defaultAvatarForRelation(input.relation),
          custom_avatar_url: null,
          pairing_secret: `DP-REQ-PREVIEW-${Date.now()}`,
          is_self: false,
          remote_dnd_enabled: false,
          avatar_synced: false,
          pending_request: pending,
        });
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("send_contact_request", { input });
  },

  /** `name` is the remark for the new contact; blank keeps the requester's own name. */
  async acceptContactRequest(requestId: string, name?: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const req = mockState.contact_requests.find((r) => r.id === requestId);
      if (!req) throw "friend_request_not_found";
      const remark = name?.trim();
      mockState.contact_requests = mockState.contact_requests.filter((r) => r.id !== requestId);
      mockState.contacts.push({
        id: `preview-contact-${Date.now()}`,
        name: remark || req.sender_name,
        name_is_remark: Boolean(remark),
        peer_nickname: { name: req.sender_name, updated_at_ms: 0 },
        relation: req.relation,
        avatar_id: req.sender_avatar_id,
        custom_avatar_url: req.sender_custom_avatar_url ?? null,
        pairing_secret: `DP-REQ-PREVIEW-${Date.now()}`,
        is_self: false,
        remote_dnd_enabled: false,
        avatar_synced: true,
      });
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("accept_contact_request", { requestId, name: name ?? null });
  },

  async ignoreContactRequest(requestId: string): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.contact_requests = mockState.contact_requests.filter((r) => r.id !== requestId);
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("ignore_contact_request", { requestId });
  },

  async resetFriendCode(): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.profile.friend_code = previewFriendCode();
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("reset_friend_code");
  },

  async generatePairingCode(): Promise<string> {
    if (!isTauriRuntime()) return "DP-DEMO-2026-LOVE";
    return invoke<string>("generate_pairing_code");
  },

  async updateSyncSettings(settings: SyncSettings): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.sync_settings = structuredClone(settings);
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("update_sync_settings", { settings });
  },

  async getSyncSettings(): Promise<SyncSettings> {
    if (!isTauriRuntime()) return structuredClone(mockState.sync_settings);
    return invoke<SyncSettings>("get_sync_settings");
  },

  async setAutostartEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.autostart_enabled = enabled;
      try {
        window.localStorage.setItem(PREVIEW_AUTOSTART_KEY, String(enabled));
      } catch {
        // ignore storage errors
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("set_autostart_enabled", { enabled });
  },

  async updatePreferences(preferences: AppPreferences): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.preferences = structuredClone(preferences);
      const selfContact = mockState.contacts.find((c) => c.is_self);
      if (selfContact) {
        selfContact.remote_dnd_enabled = preferences.dnd_enabled;
      }
      try {
        window.localStorage.setItem(
          PREVIEW_AUTO_EXPAND_KEY,
          String(preferences.auto_expand_popup)
        );
        window.localStorage.setItem(PREVIEW_LANGUAGE_KEY, preferences.language);
        window.localStorage.setItem(PREVIEW_SHORTCUT_KEY, preferences.quick_send_shortcut ?? "");
      } catch {
        // ignore storage errors
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("update_preferences", { preferences });
  },

  async patchPreferences(patch: Partial<AppPreferences>): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) return baseApi.updatePreferences({ ...mockState.preferences, ...patch });
    return invoke<AppStateSnapshot>("patch_preferences", { patch });
  },

  async checkForUpdates(): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.update_status = {
        ...mockState.update_status,
        state: "checking",
        error: null,
      };
      const checkingSnap = emitPreviewState();
      window.setTimeout(() => {
        mockState.update_status = {
          ...mockState.update_status,
          state: "up_to_date",
          latest_version: mockState.app_version,
          last_checked_ms: Date.now(),
          error: null,
        };
        emitPreviewState();
      }, 650);
      return checkingSnap;
    }
    return invoke<AppStateSnapshot>("check_for_updates");
  },

  async downloadUpdate(): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      mockState.update_status = {
        ...mockState.update_status,
        state: "ready_to_install",
      };
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("download_update");
  },

  async installUpdate(): Promise<void> {
    if (!isTauriRuntime()) {
      window.open(
        mockState.update_status.release_url ??
          "https://github.com/NCFXZ/DearPing/releases/latest",
        "_blank",
        "noopener,noreferrer"
      );
      return;
    }
    await invoke("install_update");
  },

  async previewPopup(reminderId?: string): Promise<PopupPayload> {
    if (!isTauriRuntime()) {
      const payload: PopupPayload = {
        id: `demo-preview-${Date.now()}`,
        source_kind: "instant_ping",
        header_label: `来自 ${mockState.profile.display_name}`,
        message: "记得喝水！",
        avatar_id: mockState.profile.avatar_id,
        custom_avatar_url: mockState.profile.custom_avatar_url ?? null,
        sender_name: mockState.profile.display_name,
        created_at_ms: Date.now(),
        is_snooze_followup: false,
        auto_expand: mockState.preferences.auto_expand_popup,
        is_preview: true,
        is_default_preview: true,
        queued_remaining: 0,
      };
      mockState.active_popup = payload;
      if (!window.location.hash.startsWith("#popup")) {
        window.location.hash = "#popup";
      } else {
        previewPopupTriggerListeners.forEach((cb) => cb(payload));
      }
      return payload;
    }
    return invoke<PopupPayload>("preview_popup", { reminderId: reminderId ?? null });
  },

  async presentNextPendingPopup(expected: NotificationRef): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    return invoke<boolean>("present_next_pending_popup", { expected });
  },

  async notifyPopupAnimationFinished(quitToken: number | null = null): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke("popup_animation_finished", { quitToken });
  },

  async acknowledgePopup(expected?: NotificationRef): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const next = previewPopupQueue.shift() ?? null;
      mockState.active_popup = next;
      if (next) {
        previewPopupTriggerListeners.forEach((cb) => cb(next));
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("acknowledge_popup", { expected: expected ?? null });
  },

  /** 灵动岛更新提醒：accept 下载或安装；remindDays（1/3/5/7）到期后再提醒这个版本。 */
  async resolveUpdateNotice(expected: NotificationRef, choice: { accept: true } | { remindDays: number }): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const next = previewPopupQueue.shift() ?? null;
      mockState.active_popup = next;
      if (next) {
        previewPopupTriggerListeners.forEach((cb) => cb(next));
      }
      return emitPreviewState();
    }
    const accept = "accept" in choice;
    return invoke<AppStateSnapshot>("resolve_update_notice", {
      expected,
      accept,
      remindDays: accept ? null : choice.remindDays,
    });
  },

  async snoozePopup(minutes = 10, expected?: NotificationRef): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const next = previewPopupQueue.shift() ?? null;
      mockState.active_popup = next;
      if (next) {
        previewPopupTriggerListeners.forEach((cb) => cb(next));
      }
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("snooze_popup", { minutes, expected: expected ?? null });
  },

  async replyPopup(content: string, expected?: NotificationRef): Promise<AppStateSnapshot> {
    if (!isTauriRuntime()) {
      const trimmed = content.trim();
      if (!trimmed) throw "请输入想说的话";
      const current = mockState.active_popup ?? buildPreviewPopupFromHash();
      const orig = current.message.replace(/\s+/g, " ").trim().slice(0, 200);
      const now = Date.now();
      const replyPayload: PopupPayload = {
        id: `preview-reply-${now}`,
        source_kind: "instant_ping",
        header_label: orig ? `回复 ${orig}` : `来自 ${mockState.profile.display_name}`,
        reply_to_message: orig || null,
        message: trimmed,
        avatar_id: mockState.profile.avatar_id,
        custom_avatar_url: mockState.profile.custom_avatar_url ?? null,
        sender_name: mockState.profile.display_name,
        created_at_ms: now,
        is_snooze_followup: false,
        origin_contact_id: "self",
        auto_expand: true,
        is_preview: true,
        queued_remaining: previewPopupQueue.length,
      };
      mockState.active_popup = replyPayload;
      previewPopupTriggerListeners.forEach((cb) => cb(replyPayload));
      return emitPreviewState();
    }
    return invoke<AppStateSnapshot>("reply_popup", { content, expected: expected ?? null });
  },

  async setPopoverPinned(pinned: boolean): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke("set_popover_pinned", { pinned });
  },

  async hidePopover(): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke("hide_popover");
  },

  async quitApp(): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke("quit_app");
  },

  async onStateChanged(cb: (state: AppStateSnapshot) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) {
      previewStateListeners.add(cb);
      return () => {
        previewStateListeners.delete(cb);
      };
    }
    return listen<AppStateSnapshot>(EVENT_STATE_CHANGED, (event) => cb(readPairingFlags(event.payload)));
  },

  async onPopupTriggered(cb: (payload: PopupPayload) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) {
      previewPopupTriggerListeners.add(cb);
      return () => {
        previewPopupTriggerListeners.delete(cb);
      };
    }
    return listen<PopupPayload>(EVENT_POPUP_TRIGGERED, (event) => cb(event.payload));
  },

  async onPopupDismissed(cb: () => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen(EVENT_POPUP_DISMISSED, () => cb());
  },

  async onPopupCollapseRequested(cb: () => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen(EVENT_POPUP_COLLAPSE, () => cb());
  },

  async onPrepareQuit(cb: (token: number) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<number>(EVENT_PREPARE_QUIT, event => cb(event.payload));
  },

  async onPopoverVisibility(cb: (visible: boolean) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<boolean>(EVENT_POPOVER_VISIBILITY, (e) => cb(Boolean(e.payload)));
  },
};

export const api = import.meta.env.DEV ? withDeviceLab(baseApi) : baseApi;

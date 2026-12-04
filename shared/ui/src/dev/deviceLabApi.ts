import type { AppStateSnapshot, PopupPayload } from "../types";

export const DEVICE_LAB_URL = "http://127.0.0.1:1430";
export async function labRequest<T>(device: string, command: string, args: unknown = {}): Promise<T> {
  const response = await fetch(`${DEVICE_LAB_URL}/${device}/${command}`, {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(args),
  });
  const result = await response.json();
  if (!result.ok) throw result.error;
  return result.value as T;
}

/** The browser lab calls the same Rust service as the desktop app, through a loopback-only development host. */
export function withDeviceLab<T extends object>(base: T): T {
  const device = new URLSearchParams(window.location.search).get("device-lab");
  if (device !== "a" && device !== "b" && device !== "c" && device !== "d") return base;
  const states = new Set<(state: AppStateSnapshot) => void>();
  const popups = new Set<(popup: PopupPayload) => void>();
  const dismissals = new Set<() => void>();
  let popupJSON = "";
  let polling = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const deliver = (state: AppStateSnapshot) => {
    states.forEach(cb => cb(state));
    const next = state.active_popup ? JSON.stringify(state.active_popup) : "";
    if (next !== popupJSON) {
      popupJSON = next;
      if (state.active_popup) popups.forEach(cb => cb(state.active_popup!));
      else dismissals.forEach(cb => cb());
    }
  };
  const poll = async () => {
    if (polling) return;
    polling = true;
    try { deliver(await labRequest<AppStateSnapshot>(device, "get_app_state")); }
    catch { /* The lab page displays host connection errors. */ }
    finally {
      polling = false;
      if (states.size || popups.size || dismissals.size) timer = setTimeout(() => void poll(), 250);
    }
  };
  const subscribe = <V,>(set: Set<(value: V) => void>, cb: (value: V) => void) => {
    set.add(cb); if (!polling && !timer) void poll();
    return Promise.resolve(() => { set.delete(cb); if (!states.size && !popups.size && !dismissals.size) { clearTimeout(timer); timer = undefined; } });
  };
  const mappings: Record<string, [string, string[]]> = {
    getAppState: ["get_app_state", []], getActivePopup: ["get_active_popup", []],
    createMyDeviceCode: ["create_my_device_code", ["deviceName"]], joinMyDevices: ["join_my_devices", ["code", "deviceName"]],
    renameMyDevice: ["rename_my_device", ["deviceName"]], removeMyDevice: ["remove_my_device", ["deviceId"]], sendInstantPing: ["send_instant_ping", ["input"]],
    sendQuickPing: ["send_quick_ping", ["input"]],
    createReminder: ["create_reminder", ["input"]], toggleReminder: ["toggle_reminder", ["id", "enabled"]],
    updateReminder: ["update_reminder", ["input"]], patchReminder: ["patch_reminder", ["input"]], deleteReminder: ["delete_reminder", ["id"]],
    deleteHistory: ["delete_history", ["id"]],
    updateProfile: ["update_profile", ["input"]], upsertContact: ["upsert_contact", ["input"]], patchContact: ["patch_contact", ["input"]], deleteContact: ["delete_contact", ["id"]],
    generatePairingCode: ["generate_pairing_code", []],
    sendContactRequest: ["send_contact_request", ["input"]], acceptContactRequest: ["accept_contact_request", ["requestId", "name"]],
    ignoreContactRequest: ["ignore_contact_request", ["requestId"]], resetFriendCode: ["reset_friend_code", []], updatePreferences: ["update_preferences", ["preferences"]],
    patchPreferences: ["patch_preferences", ["patch"]],
    setAutostartEnabled: ["set_autostart_enabled", ["enabled"]], previewPopup: ["preview_popup", ["reminderId"]],
    acknowledgePopup: ["acknowledge_popup", ["expected"]], snoozePopup: ["snooze_popup", ["minutes", "expected"]],
    replyPopup: ["reply_popup", ["content", "expected"]],
  };
  return new Proxy(base, { get(target, key, receiver) {
    if (key === "getSyncSettings") return async () => (await labRequest<AppStateSnapshot>(device, "get_app_state")).sync_settings;
    if (key === "onStateChanged") return (cb: (s: AppStateSnapshot) => void) => subscribe(states, cb);
    if (key === "onPopupTriggered") return (cb: (p: PopupPayload) => void) => subscribe(popups, cb);
    if (key === "onPopupDismissed") return (cb: () => void) => subscribe(dismissals, cb);
    const map = mappings[String(key)];
    if (map) return async (...values: unknown[]) => {
      const result = await labRequest(device, map[0], Object.fromEntries(map[1].map((k, i) => [k, values[i] ?? null])));
      if (result && typeof result === "object" && "profile" in result) deliver(result as AppStateSnapshot);
      return result;
    };
    return Reflect.get(target, key, receiver);
  } });
}

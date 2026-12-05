export const DEFAULT_QUICK_SEND_SHORTCUT = "Control+Shift+Space";

export interface ParsedShortcut {
  control: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  key: string;
}

const FUNCTION_KEYS = new Set([
  "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
]);

const CODE_TO_KEY: Record<string, string> = {
  Space: "Space",
  Tab: "Tab",
  Enter: "Enter",
  Backspace: "Backspace",
  Delete: "Delete",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Minus: "Minus",
  Equal: "Equal",
  BracketLeft: "BracketLeft",
  BracketRight: "BracketRight",
  Backslash: "Backslash",
  Semicolon: "Semicolon",
  Quote: "Quote",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
  Backquote: "Backquote",
};

for (let i = 0; i < 26; i++) {
  const ch = String.fromCharCode(65 + i);
  CODE_TO_KEY[`Key${ch}`] = ch;
}
for (let i = 0; i <= 9; i++) {
  CODE_TO_KEY[`Digit${i}`] = String(i);
}
for (let i = 1; i <= 12; i++) {
  CODE_TO_KEY[`F${i}`] = `F${i}`;
}

const KEY_ALIASES: Record<string, string> = {
  space: "Space",
  spacebar: "Space",
  tab: "Tab",
  enter: "Enter",
  return: "Enter",
  backspace: "Backspace",
  delete: "Delete",
  up: "Up",
  arrowup: "Up",
  down: "Down",
  arrowdown: "Down",
  left: "Left",
  arrowleft: "Left",
  right: "Right",
  arrowright: "Right",
  minus: "Minus",
  "-": "Minus",
  equal: "Equal",
  "=": "Equal",
  bracketleft: "BracketLeft",
  "[": "BracketLeft",
  bracketright: "BracketRight",
  "]": "BracketRight",
  backslash: "Backslash",
  "\\": "Backslash",
  semicolon: "Semicolon",
  ";": "Semicolon",
  quote: "Quote",
  "'": "Quote",
  comma: "Comma",
  ",": "Comma",
  period: "Period",
  ".": "Period",
  slash: "Slash",
  "/": "Slash",
  backquote: "Backquote",
  "`": "Backquote",
};

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight",
]);

const MODIFIER_KEYS = new Set(["Control", "Alt", "Shift", "Meta", "OS"]);

export function isMacPlatform(): boolean {
  if (typeof document !== "undefined") {
    const plat = document.documentElement.dataset.platform;
    if (plat === "macos") return true;
    if (plat === "windows" || plat === "linux") return false;
  }
  if (typeof navigator !== "undefined") {
    return /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent || "");
  }
  return false;
}

function parseCanonicalKey(token: string): string | null {
  const trimmed = token.trim();
  if (!trimmed) return null;
  const codeKey = ownKey(CODE_TO_KEY, trimmed);
  if (codeKey) return codeKey;
  const upper = trimmed.toUpperCase();
  if (/^[A-Z0-9]$/.test(upper) || FUNCTION_KEYS.has(upper)) return upper;
  return ownKey(KEY_ALIASES, trimmed.toLowerCase()) ?? null;
}

function ownKey(keys: Record<string, string>, token: string): string | undefined {
  return Object.prototype.hasOwnProperty.call(keys, token) ? keys[token] : undefined;
}

export function parseShortcutString(raw: string | null | undefined): ParsedShortcut | null {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) return null;

  let control = false;
  let alt = false;
  let shift = false;
  let meta = false;
  let key: string | null = null;

  for (const part of trimmed.split("+")) {
    const token = part.trim();
    if (!token) return null;
    switch (token.toLowerCase()) {
      case "ctrl":
      case "control":
        control = true;
        break;
      case "alt":
      case "option":
      case "opt":
        alt = true;
        break;
      case "shift":
        shift = true;
        break;
      case "meta":
      case "cmd":
      case "command":
      case "super":
      case "win":
        meta = true;
        break;
      default: {
        if (key !== null) return null;
        const parsedKey = parseCanonicalKey(token);
        if (!parsedKey) return null;
        key = parsedKey;
      }
    }
  }

  if (!key) return null;
  if (!FUNCTION_KEYS.has(key) && !control && !alt && !meta) return null;
  return { control, alt, shift, meta, key };
}

export function serializeShortcut(parsed: ParsedShortcut): string {
  const parts: string[] = [];
  if (parsed.control) parts.push("Control");
  if (parsed.alt) parts.push("Alt");
  if (parsed.shift) parts.push("Shift");
  if (parsed.meta) parts.push("Meta");
  parts.push(parsed.key);
  return parts.join("+");
}

function displayKeyLabel(key: string, mac: boolean, windowsSpaceLabel: string): string {
  switch (key) {
    case "Space":
      return mac ? "Space" : windowsSpaceLabel;
    case "Tab":
      return mac ? "⇥" : "Tab";
    case "Enter":
      return mac ? "↩" : "Enter";
    case "Backspace":
      return mac ? "⌫" : "Backspace";
    case "Delete":
      return mac ? "⌦" : "Del";
    case "Up":
      return "↑";
    case "Down":
      return "↓";
    case "Left":
      return "←";
    case "Right":
      return "→";
    case "Minus":
      return "-";
    case "Equal":
      return "=";
    case "BracketLeft":
      return "[";
    case "BracketRight":
      return "]";
    case "Backslash":
      return "\\";
    case "Semicolon":
      return ";";
    case "Quote":
      return "'";
    case "Comma":
      return ",";
    case "Period":
      return ".";
    case "Slash":
      return "/";
    case "Backquote":
      return "`";
    default:
      return key;
  }
}

export function formatModifierParts(
  mods: { control: boolean; alt: boolean; shift: boolean; meta: boolean },
  mac: boolean = isMacPlatform()
): string[] {
  const parts: string[] = [];
  if (mac) {
    // Apple HIG order: ⌃ ⌥ ⇧ ⌘
    if (mods.control) parts.push("⌃");
    if (mods.alt) parts.push("⌥");
    if (mods.shift) parts.push("⇧");
    if (mods.meta) parts.push("⌘");
  } else {
    if (mods.control) parts.push("Ctrl");
    if (mods.alt) parts.push("Alt");
    if (mods.shift) parts.push("Shift");
    if (mods.meta) parts.push("Win");
  }
  return parts;
}

export function formatShortcutParts(
  raw: string | null | undefined,
  mac: boolean = isMacPlatform(),
  windowsSpaceLabel = "Space"
): string[] {
  const parsed = parseShortcutString(raw);
  if (!parsed) return [];
  return [...formatModifierParts(parsed, mac), displayKeyLabel(parsed.key, mac, windowsSpaceLabel)];
}

export function formatShortcutCompact(
  raw: string | null | undefined,
  mac: boolean = isMacPlatform(),
  windowsSpaceLabel = "Space"
): string {
  return formatShortcutParts(raw, mac, windowsSpaceLabel).join(mac ? " " : " + ");
}

export type ShortcutCaptureResult =
  | { kind: "cancel" }
  | { kind: "clear" }
  | { kind: "modifier-only"; parts: string[] }
  | { kind: "unsupported-keypad" }
  | { kind: "invalid" }
  | { kind: "shortcut"; canonical: string };

export interface ShortcutKeyLike {
  key: string;
  code?: string;
  location?: number;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

export function captureShortcutEvent(
  event: ShortcutKeyLike,
  mac: boolean = isMacPlatform()
): ShortcutCaptureResult {
  const hasAnyModifier = event.ctrlKey || event.altKey || event.shiftKey || event.metaKey;

  // The native shortcuts register physical keys. A keypad key must not be
  // silently stored as a similar-looking key on the main keyboard.
  if (event.location === 3 || event.code?.startsWith("Numpad")) return { kind: "unsupported-keypad" };

  if (!hasAnyModifier && event.key === "Escape") {
    return { kind: "cancel" };
  }
  if (!hasAnyModifier && (event.key === "Backspace" || event.key === "Delete")) {
    return { kind: "clear" };
  }

  const mods = {
    control: event.ctrlKey,
    alt: event.altKey,
    shift: event.shiftKey,
    meta: event.metaKey,
  };

  if (
    (event.code && MODIFIER_CODES.has(event.code)) ||
    MODIFIER_KEYS.has(event.key)
  ) {
    return { kind: "modifier-only", parts: formatModifierParts(mods, mac) };
  }

  const mainKey =
    (event.code ? ownKey(CODE_TO_KEY, event.code) : undefined) ??
    parseCanonicalKey(event.key);
  if (!mainKey) {
    return { kind: "invalid" };
  }

  if (!FUNCTION_KEYS.has(mainKey) && !mods.control && !mods.alt && !mods.meta) {
    return { kind: "invalid" };
  }

  return {
    kind: "shortcut",
    canonical: serializeShortcut({ ...mods, key: mainKey }),
  };
}

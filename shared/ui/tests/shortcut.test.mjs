import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_QUICK_SEND_SHORTCUT,
  captureShortcutEvent,
  formatShortcutCompact,
  formatShortcutParts,
  parseShortcutString,
} from "../src/utils/shortcut.ts";

test("default shortcut uses macOS symbols and separated Windows key names", () => {
  assert.equal(DEFAULT_QUICK_SEND_SHORTCUT, "Control+Shift+Space");
  assert.deepEqual(formatShortcutParts(DEFAULT_QUICK_SEND_SHORTCUT, true), ["⌃", "⇧", "Space"]);
  assert.equal(formatShortcutCompact(DEFAULT_QUICK_SEND_SHORTCUT, true), "⌃ ⇧ Space");
  assert.deepEqual(formatShortcutParts(DEFAULT_QUICK_SEND_SHORTCUT, false), ["Ctrl", "Shift", "Space"]);
  assert.equal(formatShortcutCompact(DEFAULT_QUICK_SEND_SHORTCUT, false), "Ctrl + Shift + Space");
  assert.equal(formatShortcutCompact(DEFAULT_QUICK_SEND_SHORTCUT, false, "空格"), "Ctrl + Shift + 空格");
  assert.equal(formatShortcutCompact(DEFAULT_QUICK_SEND_SHORTCUT, true, "空格"), "⌃ ⇧ Space");
  assert.equal(formatShortcutCompact("Control+Alt+Shift+Meta+F8", false), "Ctrl + Alt + Shift + Win + F8");
});

test("Shift+Meta+R renders in exact macOS ⇧ ⌘ R style", () => {
  assert.deepEqual(formatShortcutParts("Cmd+Shift+R", true), ["⇧", "⌘", "R"]);
  assert.deepEqual(formatShortcutParts("Control+Alt+Shift+Meta+K", true), ["⌃", "⌥", "⇧", "⌘", "K"]);
  assert.equal(parseShortcutString("Shift+A"), null);
  assert.equal(parseShortcutString(""), null);
});

test("captureShortcutEvent supports live modifier hold, valid combos, cancel, clear, and invalid rejection", () => {
  assert.deepEqual(
    captureShortcutEvent({ key: "Control", code: "ControlLeft", ctrlKey: true, altKey: false, shiftKey: true, metaKey: false }, true),
    { kind: "modifier-only", parts: ["⌃", "⇧"] }
  );
  assert.deepEqual(
    captureShortcutEvent({ key: " ", code: "Space", ctrlKey: true, altKey: false, shiftKey: true, metaKey: false }, true),
    { kind: "shortcut", canonical: "Control+Shift+Space" }
  );
  // Option+R on macOS produces ® as key; physical code KeyR must still capture cleanly.
  assert.deepEqual(
    captureShortcutEvent({ key: "®", code: "KeyR", ctrlKey: false, altKey: true, shiftKey: false, metaKey: true }, true),
    { kind: "shortcut", canonical: "Alt+Meta+R" }
  );
  assert.deepEqual(
    captureShortcutEvent({ key: "Escape", code: "Escape", ctrlKey: false, altKey: false, shiftKey: false, metaKey: false }, true),
    { kind: "cancel" }
  );
  assert.deepEqual(
    captureShortcutEvent({ key: "Backspace", code: "Backspace", ctrlKey: false, altKey: false, shiftKey: false, metaKey: false }, true),
    { kind: "clear" }
  );
  assert.deepEqual(
    captureShortcutEvent({ key: "A", code: "KeyA", ctrlKey: false, altKey: false, shiftKey: true, metaKey: false }, true),
    { kind: "invalid" }
  );
  assert.deepEqual(
    captureShortcutEvent({ key: "F8", code: "F8", ctrlKey: false, altKey: false, shiftKey: false, metaKey: false }, true),
    { kind: "shortcut", canonical: "F8" }
  );
});

test("keypad shortcuts are rejected instead of binding a different physical key", () => {
  const ctrl = { ctrlKey: true, altKey: false, shiftKey: false, metaKey: false };
  assert.deepEqual(captureShortcutEvent({ key: "1", code: "Numpad1", ...ctrl }, true),
    { kind: "unsupported-keypad" });
  assert.deepEqual(captureShortcutEvent({ key: "Enter", location: 3, ...ctrl }, true),
    { kind: "unsupported-keypad" });
  assert.deepEqual(captureShortcutEvent({ key: "1", code: "Digit1", ...ctrl }, true),
    { kind: "shortcut", canonical: "Control+1" });
});

test("unknown saved keys and keyboard codes cannot become display labels", () => {
  const modifiers = { ctrlKey: true, altKey: false, shiftKey: false, metaKey: false };
  for (const name of ["constructor", "__proto__", "toString"]) {
    assert.deepEqual(formatShortcutParts(`Control+${name}`, true), []);
    assert.deepEqual(captureShortcutEvent({ key: name, code: name, ...modifiers }, true),
      { kind: "invalid" });
  }
});

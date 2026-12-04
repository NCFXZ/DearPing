// Capture the built debug host through its real WebKit / Tauri / core path.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, statSync, rmSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

if (process.platform !== "darwin") throw new Error("Run the native host checks on a Mac.");
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const executable = resolve(root, "macos/src-tauri/target/debug/DearPing");
if (!existsSync(executable)) throw new Error("Build the macOS debug host first.");
const { version } = JSON.parse(readFileSync(resolve(root, "macos/src-tauri/tauri.conf.json"), "utf8"));
const output = process.env.DEARPING_HOST_OUTPUT_DIR
  ? resolve(process.env.DEARPING_HOST_OUTPUT_DIR) : resolve(root, "release-artifacts/macos-flow-review");
const requested = process.argv.slice(2);
if (requested.some(name => !["plain", "notch", "capsule"].includes(name))) throw new Error("Cases must be plain, notch or capsule.");
for (const [name, shape, camera] of [["notch", "auto"], ["plain", "plain"], ["capsule", "capsule", "112,24,8"]]) {
  if (requested.length && !requested.includes(name)) continue;
  const directory = resolve(output, name);
  mkdirSync(directory, { recursive: true });
  const data = mkdtempSync(resolve(directory, "data-"));
  const env = { ...process.env, DEARPING_DATA_DIR: data, DEARPING_DISPLAY_SHAPE: shape,
    DEARPING_NATIVE_SMOKE_DIR: directory, DEARPING_SMOKE_COMPACT: "1" };
  delete env.DEARPING_TEST_CAMERA;
  if (camera) env.DEARPING_TEST_CAMERA = camera;
  const result = spawnSync(executable, [], { cwd: root, env, encoding: "utf8", timeout: 90_000 });
  if (result.error || result.status !== 0) {
    process.stderr.write(result.stderr ?? "");
    throw result.error ?? new Error(`${name}: host exited ${result.status}`);
  }
  const report = JSON.parse(readFileSync(resolve(directory, "native-host.json"), "utf8"));
  if (report.layout?.shape !== name) throw new Error(`${name}: selected screen reported ${report.layout?.shape}; the automatic notch case requires a screen with a real camera safe area`);
  if (report.state?.version !== version) throw new Error(`${name}: expected host version ${version}, got ${report.state?.version}`);
  if (!report.mouse_leave_keeps_expanded || !report.dnd_menu_indicator?.restored) throw new Error(`${name}: incomplete input/menu verification`);
  if (!existsSync(resolve(directory, "full-flow.mp4")) || !report.full_colour_recording?.opaque_background) throw new Error(`${name}: full-colour recording missing`);
  if (name === "notch" && (!(report.local_capture_keeps_same_popup?.frames > 0)
    || report.injected_display_transitions?.length !== 10
    || report.injected_display_transitions.at(-1)?.case !== "all-clear-restores-same-unread")) {
    throw new Error("Incomplete local capture or mirror/remote/DND transition verification");
  }
  const burst = report.ipc_burst;
  if (name === "notch" && env.DEARPING_AUDIT_STRESS && (burst?.sent !== 128 || burst.acknowledged !== 128 || !burst.native_panel_hidden)) {
    throw new Error("The requested IPC stress run did not deliver and acknowledge all 128 messages");
  }
  if (!report.passed || report.flow_motion?.frames < 150 || !(report.flow_motion?.duration_seconds >= 10)
    || !(report.real_hover_held_two_seconds?.seconds >= 2)
    || !existsSync(resolve(directory, "full-flow.gif")) || statSync(resolve(directory, "full-flow.gif")).size === 0) {
    throw new Error(`${name}: incomplete native verification`);
  }
  rmSync(data, { recursive: true, force: true });
  const burstSummary = burst ? ` · ${burst.acknowledged} IPC messages acknowledged` : "";
  console.log(`${name}: passed · ${report.flow_motion.frames} native flow GIF frames${burstSummary} · ${directory}`);
}

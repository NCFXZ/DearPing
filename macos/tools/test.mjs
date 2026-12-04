import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

if (process.platform !== "darwin") throw new Error("Run the macOS test host on a Mac.");
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const args = process.argv.slice(2);
let shape = "auto", profile = "default", rebuild = false;
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--shape") shape = args[++i] ?? "";
  else if (args[i] === "--profile") profile = args[++i] ?? "";
  else if (args[i] === "--rebuild") rebuild = true;
  else throw new Error(`Unknown argument: ${args[i]}`);
}
if (!["auto", "plain", "notch", "capsule"].includes(shape)) throw new Error("Shape must be auto, plain, notch or capsule.");
if (!/^[a-zA-Z0-9_-]{1,48}$/.test(profile)) throw new Error("Profile must contain 1–48 letters, numbers, underscores or hyphens.");
const executable = resolve(root, "macos/src-tauri/target/debug/DearPing");
const data = resolve(root, "release-artifacts/macos-profiles", profile);
mkdirSync(data, { recursive: true });
const env = { ...process.env, DEARPING_DATA_DIR: data, DEARPING_DISPLAY_SHAPE: shape, MACOSX_DEPLOYMENT_TARGET: "13.0" };
function run(command, parameters) {
  const result = spawnSync(command, parameters, { cwd: root, env, stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
if (rebuild || !existsSync(executable)) {
  run("npm", ["--prefix", "shared/ui", "run", "build"]);
  run("cargo", ["build", "--locked", "--manifest-path", "macos/src-tauri/Cargo.toml"]);
}
console.log(`DearPing macOS test · ${shape}\nIsolated data: ${data}\nLeft-click the menu-bar heart to open the panel. Send to yourself to test a notification.`);
run(executable, []);

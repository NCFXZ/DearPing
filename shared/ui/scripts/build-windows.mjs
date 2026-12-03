import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

if (process.platform !== "win32") throw new Error("Build the Windows installer on Windows.");
const cli = fileURLToPath(new URL("../node_modules/@tauri-apps/cli/tauri.js", import.meta.url));
const cwd = fileURLToPath(new URL("../../../windows/", import.meta.url));
const result = spawnSync(process.execPath, [cli, "build", "--bundles", "nsis", ...process.argv.slice(2)], { cwd, stdio: "inherit" });
if (result.error) throw result.error;
process.exit(result.status ?? 1);

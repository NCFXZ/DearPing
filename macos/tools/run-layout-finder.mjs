import { spawnSync } from "node:child_process";

const [script, volume] = process.argv.slice(2);
const result = spawnSync("/usr/bin/osascript", [script, volume], {
  stdio: "inherit",
  timeout: 45_000,
  killSignal: "SIGKILL",
});
if (result.error?.code === "ETIMEDOUT") {
  console.error("Finder did not finish the installer layout within 45 seconds.");
  process.exitCode = 124;
} else if (result.error) {
  throw result.error;
} else {
  process.exitCode = result.status ?? 1;
}

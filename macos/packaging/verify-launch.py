"""Launch a release bundle with a state seeded by the bare debug host.

An empty profile is forbidden: bundled first launch enables the default login item.
Only use a deliberately isolated seed; never pass normal user data.
"""
import hashlib
import json
import os
from pathlib import Path
import stat
import shutil
import subprocess
import sys
import tempfile
import time

if len(sys.argv) != 4:
    raise SystemExit("Usage: verify-launch.py candidate.app output-directory isolated-debug-seed-profile")
root = Path(__file__).resolve().parents[2]
seed = Path(sys.argv[3]).resolve()
seed_state = (seed / "state.json").resolve()
allowed = [root / "release-artifacts", Path(tempfile.gettempdir()).resolve(), Path("/private/tmp")]
if not seed_state.is_file() or not any(seed_state.is_relative_to(path) for path in allowed):
    raise SystemExit("Seed must be an existing isolated debug state.json under release-artifacts or a temporary directory; an empty/normal profile is forbidden")
seed_identity = json.loads(seed_state.read_text())["profile"]["device_id"]
app = Path(sys.argv[1]).resolve()
output = Path(sys.argv[2]).resolve()
output.mkdir(parents=True, exist_ok=True)
executable = app / "Contents/MacOS/DearPing"


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)


with tempfile.TemporaryDirectory(prefix="dearping-release-launch-") as temporary:
    fixture = Path(temporary)
    profile = fixture / "profile"
    profile.mkdir()
    shutil.copy2(seed_state, profile / "state.json")
    if not (profile / "state.json").is_file():
        raise SystemExit("Refusing first-launch release test without preexisting state")
    smoke = fixture / "debug-smoke-must-not-run"
    trace = fixture / "desktop-trace-must-not-run"
    environment = {key: value for key, value in os.environ.items() if not key.startswith("DEARPING_")}
    environment.update(DEARPING_DATA_DIR=str(profile), DEARPING_NATIVE_SMOKE_DIR=str(smoke), DEARPING_DESKTOP_TRACE_DIR=str(trace))
    with (output / "bundle-launch.log").open("w") as log:
        process = subprocess.Popen([str(executable)], env=environment, stdout=log, stderr=subprocess.STDOUT)
        try:
            time.sleep(3)
            lock = profile / ".instance.lock"
            duplicate = subprocess.run([str(executable)], env=environment, capture_output=True, timeout=5)
            time.sleep(7)
            alive = process.poll() is None
            result = {"candidate_only": True, "app": str(app), "executable_sha256": hashlib.sha256(executable.read_bytes()).hexdigest(),
                      "isolated_profile": True, "first_launch": False, "seed_state_sha256": hashlib.sha256(seed_state.read_bytes()).hexdigest(), "startup_registration_branch_skipped": True, "alive_after_seconds": 10 if alive else 0,
                      "lock_created": lock.is_file(), "lock_mode": oct(stat.S_IMODE(lock.stat().st_mode)) if lock.exists() else None,
                      "duplicate_rejected": duplicate.returncode == 0 and b"profile is already in use" in duplicate.stderr}
        finally:
            stop(process)
        restarted = subprocess.Popen([str(executable)], env=environment, stdout=log, stderr=subprocess.STDOUT)
        try:
            time.sleep(3)
            result["restart_alive"] = restarted.poll() is None
            state = profile / "state.json"
            result["same_device_after_restart"] = json.loads(state.read_text())["profile"]["device_id"] == seed_identity
            result["state_owner_only"] = stat.S_IMODE(state.stat().st_mode) == 0o600
        finally:
            stop(restarted)
        result["test_process_stopped"] = process.poll() is not None and restarted.poll() is not None
        result["debug_smoke_ignored"] = not smoke.exists()
        result["desktop_trace_ignored"] = not trace.exists()
        result["passed"] = alive and result["lock_mode"] == "0o600" and all(result[key] for key in (
            "duplicate_rejected", "restart_alive", "same_device_after_restart", "state_owner_only",
            "debug_smoke_ignored", "desktop_trace_ignored", "test_process_stopped"))
        (output / "bundle-launch.json").write_text(json.dumps(result, indent=2) + "\n")
        if not result["passed"]:
            raise SystemExit("Release launch failed; inspect bundle-launch.log")
        print("PASS: release bundle stayed running, rejected the duplicate, and restarted with the same private profile")

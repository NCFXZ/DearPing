"""Exercise the launch guards before Tauri/MQTT starts using temporary profiles."""
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[2]
executable = root / "macos/src-tauri/target/debug/DearPing"
output = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else root / "release-artifacts/full-audit/native"
output.mkdir(parents=True, exist_ok=True)
results = []
with tempfile.TemporaryDirectory(prefix="dearping-native-cli-") as temporary:
    fixture = Path(temporary)
    base_env = {key: value for key, value in os.environb.items() if not key.startswith(b"DEARPING_")}

    def check(name, profile, expected, message, smoke=None, trace=None):
        env = dict(base_env)
        env[b"DEARPING_DATA_DIR"] = os.fsencode(profile)
        if smoke is not None:
            env[b"DEARPING_NATIVE_SMOKE_DIR"] = os.fsencode(smoke)
        if trace is not None:
            env[b"DEARPING_DESKTOP_TRACE_DIR"] = os.fsencode(trace)
        process = subprocess.run([str(executable)], cwd=root, env=env, capture_output=True, timeout=3)
        error = process.stderr.decode("utf-8", errors="replace")
        passed = process.returncode == expected and message in error
        results.append({"case": name, "exit_code": process.returncode, "passed": passed})
        assert passed, (name, process.returncode, error)
        if Path(profile).is_absolute() and Path(profile).is_dir():
            assert not (Path(profile) / "state.json").exists(), "Failure reached the application service"

    regular = fixture / "not-a-directory"
    regular.write_bytes(b"preserved")
    check("profile_is_regular_file", regular, 1, "Create profile directory")
    linked = fixture / "linked-lock"
    linked.mkdir()
    (linked / ".instance.lock").symlink_to(regular)
    check("lock_symlink_rejected", linked, 1, "Open profile lock")
    assert regular.read_bytes() == b"preserved"
    check("relative_profile_rejected", "relative-profile", 101, "must be an absolute path")
    check("relative_smoke_output_rejected", fixture / "isolated-output-case", 101, "output directory must be absolute", "relative-report")
    check("non_utf8_smoke_output_rejected", fixture / "isolated-utf8-case", 101, "output directory must be UTF-8", os.fsencode(fixture) + b"/bad-\xff")
    occupied = fixture / "occupied"
    occupied.mkdir()
    trace = fixture / "trace"
    with (occupied / ".instance.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        check("duplicate_launch_does_not_start_diagnostics", occupied, 0, "profile is already in use", trace=trace)
        assert not trace.exists(), "A rejected launch created a diagnostics directory"
(output / "cli-negative-cases.json").write_text(json.dumps(results, indent=2) + "\n")
print(f"PASS: {len(results)} native CLI guard cases, nonzero IO errors, no service/state creation, target contents preserved")

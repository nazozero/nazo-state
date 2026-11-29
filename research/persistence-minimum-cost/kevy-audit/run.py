#!/usr/bin/env python3
"""Linux fault reproduction; no benchmark and no physical power-cut claim."""
import json
import os
import pathlib
import shutil
import subprocess
import tempfile

root = pathlib.Path(__file__).resolve().parent
exe = root / "target/release/durability-semantics-probe"
subprocess.run(["cc", "-shared", "-fPIC", "-O2", str(root / "fault.c"),
                "-o", str(root / "fault.so"), "-ldl"], check=True)
rows = []
for mode, fault, recovery_mode in [
    ("error", "eio", None),
    ("crosscrash", "exit_after_sync", "recover"),
    ("crash_single", "exit_after_sync", "recover_single"),
]:
    data = pathlib.Path(tempfile.mkdtemp(prefix="kevy-durability-probe-", dir=root))
    env = os.environ.copy()
    env.update(LD_PRELOAD=str(root / "fault.so"), KEVY_PROBE_ARM=str(data / "arm"),
               KEVY_PROBE_FAULT=fault)
    r = subprocess.run([str(exe), mode, str(data)], env=env, text=True, capture_output=True)
    row = {"mode": mode, "exit_code": r.returncode, "stdout": r.stdout, "stderr": r.stderr}
    if recovery_mode:
        assert r.returncode == 86, row
        rec = subprocess.run([str(exe), recovery_mode, str(data)], text=True, capture_output=True)
        row.update(recovery_exit=rec.returncode, recovery_stdout=rec.stdout,
                   recovery_stderr=rec.stderr)
        assert rec.returncode == 0, row
    else:
        assert r.returncode == 0, row
        assert "set_result=Err" in r.stdout and "visible=Some([110, 101, 119])" in r.stdout, row
    rows.append(row)
    shutil.rmtree(data)
(root / "results.json").write_text(json.dumps(rows, indent=2) + "\n")
print(json.dumps(rows, indent=2))

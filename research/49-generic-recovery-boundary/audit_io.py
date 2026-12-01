"""Trace file-descriptor I/O for the same two production representations.

Usage: python3 audit_io.py /absolute/path/to/recovery_cost NEW_ROOT
Requires Linux strace with -yy. Traced timings are excluded from the timing panel.
"""
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

exe, work = map(lambda p: Path(p).resolve(), sys.argv[1:])
work.mkdir()
data = work / "images"
trace = shutil.which("strace")
if trace is None:
    raise SystemExit("strace required for file accounting")
functions = "read,readv,pread64,write,writev,pwrite64,fsync,fdatasync,rename,renameat,renameat2,openat,copy_file_range,sendfile,ftruncate"
outputs = {}
for label, args in (("seed", ["seed", data]), ("history_open", ["timed", data / "history"]), ("compact_open", ["timed", data / "compact"])):
    raw = work / (label + ".strace")
    run = subprocess.run([trace, "-f", "-qq", "-yy", "-s", "8", "-e", "trace=" + functions, "-o", str(raw), exe, *args], capture_output=True, check=True)
    stats = {}
    calls = {}
    phase = "before_checkpoint" if label == "seed" else "reopen"
    for line in raw.read_text().splitlines():
        match = re.search(r"\b([a-z_0-9]+)\((.*)\)\s+=\s+(-?\d+)", line)
        if not match:
            continue
        call, body, result = match.group(1), match.group(2), int(match.group(3))
        if result < 0:
            continue
        if call == "openat" and "checkpoint.tmp>" in line:
            phase = "checkpoint_file"
        if call.startswith("rename") and phase == "checkpoint_file":
            phase = "checkpoint_rename"
            calls["checkpoint_rename"] = calls.get("checkpoint_rename", 0) + 1
        # First fd for ordinary I/O, both fds for fixture-only kernel copying.
        fds = re.findall(r"\d+<([^>]+)>", body)
        if not fds:
            continue
        names = [str(Path(fd).relative_to(data)) if Path(fd).is_absolute() and Path(fd).is_relative_to(data) else None for fd in fds]
        primary = names[0]
        if call in {"copy_file_range", "sendfile"} and any(names):
            key = "fixture_copy." + call
            stats[key] = stats.get(key, 0) + result
        elif primary is not None and call in {"read","readv","pread64","write","writev","pwrite64","fsync","fdatasync","ftruncate"}:
            key = f"{phase}.{primary}.{call}"
            calls[key] = calls.get(key, 0) + 1
            if call in {"read","readv","pread64","write","writev","pwrite64"}:
                stats[key] = stats.get(key, 0) + result
    outputs[label] = {"bytes": stats, "calls": calls}

seed = outputs["seed"]
def bytes_for(label, suffix):
    return sum(v for k, v in outputs[label]["bytes"].items() if k.endswith(suffix))
assert bytes_for("seed", ".compact/checkpoint.tmp.write") == 303006, seed
assert seed["calls"]["checkpoint_file.compact/checkpoint.tmp.fsync"] == 1, seed
assert seed["calls"]["checkpoint_rename.compact.fsync"] == 1, seed
assert bytes_for("history_open", ".history/state.wal.read") == 923272, outputs["history_open"]
assert bytes_for("compact_open", ".compact/state.wal.read") == 303006, outputs["compact_open"]
print(json.dumps(outputs, indent=2, sort_keys=True))

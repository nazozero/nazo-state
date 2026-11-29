#!/usr/bin/env python3
"""Resume the ENOSPC-interrupted fixed native plan without replaying valid rows."""
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
OUT = HERE.parent / "results/native"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    plan = json.loads((OUT / "manifest.json").read_text())["runs"]
    build = json.loads((OUT / "build-receipt.json").read_text())
    raw = (OUT / "runs.jsonl").read_bytes()
    valid = []
    for line in raw.splitlines():
        try:
            row = json.loads(line)
        except json.JSONDecodeError:
            break
        assert row["index"] == len(valid) + 1 and row["returncode"] == 0
        valid.append(row)
    assert len(valid) == 46, "this recovery is bound to the retained interruption"
    archive = gzip.compress(raw, mtime=0)
    (OUT / "interrupted-prefix.jsonl.gz").write_bytes(archive)
    source = build["source_sha256"]
    elf = Path(build["elf"])

    def check():
        assert all(digest((ROOT / p).read_bytes()) == sha for p, sha in source.items())
        assert digest(elf.read_bytes()) == build["elf_sha256"]

    check()
    live = Path("/tmp/nazo42-r8-native-resumed.jsonl")
    with open("/tmp/nazo-state-round5-timing.lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with live.open("x") as stream:
            for row in valid:
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
            stream.flush()
            for index, item in enumerate(plan[len(valid):], len(valid) + 1):
                check()
                argv = [str(elf), item["mode"], item["engine"], item["workload"],
                        str(item["keys"]), "256", "1", str(item["ops"]), item["phase"]]
                result = subprocess.run(argv, cwd=ROOT, text=True, capture_output=True,
                                        preexec_fn=lambda: os.sched_setaffinity(0, {0}), timeout=180)
                row = {"index": index, **item, "argv": argv, "returncode": result.returncode,
                       "stderr": result.stderr, "stdout": result.stdout}
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                stream.flush()
                if result.returncode:
                    raise SystemExit(f"failed {index}: {result.stderr}")
                print(f"{index}/{len(plan)} {item['engine']} {item['workload']} {item['phase']}", flush=True)
    completed = live.read_bytes()
    (OUT / "runs.jsonl.gz").write_bytes(gzip.compress(completed, mtime=0))
    (OUT / "runs.jsonl").unlink()
    (OUT / "receipt.json").write_text(json.dumps({
        "completed_rows": len(plan), "expected_rows": len(plan),
        "runs_sha256": digest(completed), "source_sha256": source,
        "elf_sha256": build["elf_sha256"], "all_children_successful": True,
        "interruption": {"cause": "ENOSPC while flushing child 47 stdout", "valid_rows_retained": 46,
                         "incomplete_row_repeated": 47, "valid_rows_replayed": 0,
                         "interrupted_prefix_sha256": digest(raw),
                         "archive": "interrupted-prefix.jsonl.gz"},
        "resume_controller_sha256": digest(Path(__file__).read_bytes()),
        "scope": "135 complete valid rows plus one retained truncated observation; no slow-run retry"
    }, indent=2) + "\n")


if __name__ == "__main__":
    main()

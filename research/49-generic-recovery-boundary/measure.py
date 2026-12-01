#!/usr/bin/env python3
"""Two existing production representations. Supply a new ordinary-filesystem directory."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import struct
import subprocess
import zlib


def fields(line):
    return {name: int(value) for name, value in (part.split("=") for part in line.split())}


def frames(path):
    content = path.read_bytes()
    assert content[:8] == b"NZSTATE1"
    position = 8
    sizes = []
    while position < len(content):
        size, inverted, crc = struct.unpack_from("<QQI", content, position)
        assert size ^ inverted == (1 << 64) - 1
        position += 20
        payload = content[position:position + size]
        assert len(payload) == size and zlib.crc32(payload) == crc
        sizes.append(size)
        position += size
    return dict(bytes=len(content), allocated_bytes=path.stat().st_blocks * 512,
                frames=len(sizes), payload_bytes=sum(sizes), largest_payload=max(sizes),
                sha256=hashlib.sha256(content).hexdigest())


def snapshot(pid):
    result = {}
    for source, names in [("status", {"VmRSS", "VmHWM"}), ("smaps_rollup", {"Pss"}),
                          ("io", {"rchar", "wchar", "read_bytes", "write_bytes"})]:
        for line in Path(f"/proc/{pid}/{source}").read_text().splitlines():
            key, _, rest = line.partition(":")
            if key in names:
                result[key] = int(rest.split()[0])
    return result


def accounting(executable, path):
    snapshots = {}
    with subprocess.Popen([executable, "account", path], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as proc:
        for phase in ["before_open", "after_first_read", "after_final_drop"]:
            if phase == "after_final_drop":
                result = fields(proc.stdout.readline())
            assert proc.stdout.readline().strip() == "ready"
            snapshots[phase] = snapshot(proc.pid)
            proc.stdin.write("\n")
            proc.stdin.flush()
        assert proc.wait() == 0
    return {"snapshots": snapshots, "result": result}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("new_dir", type=Path)
    args = parser.parse_args()
    executable = args.executable.resolve()
    directory = args.new_dir
    seed = fields(subprocess.check_output([executable, "seed", directory], text=True))
    files = {kind: frames(directory / kind / "state.wal") for kind in ("history", "compact")}
    before = [record["sha256"] for record in files.values()]
    # Reading both files above makes page cache warm. Each timed reader starts from exec.
    results = {"history": [], "compact": []}
    for rep in range(6):
        order = ["history", "compact"] if rep % 2 == 0 else ["compact", "history"]
        for kind in order:
            reading = fields(subprocess.check_output([executable, "timed", directory / kind], text=True))
            expected = 24_576 if kind == "history" else 8_192
            assert reading["decoded"] == reading["dropped_total"] == expected
            assert reading["dropped_before_first"] == expected - 8_192
            results[kind].append(reading)
    probes = {kind: accounting(executable, directory / kind) for kind in results}
    assert before == [frames(directory / kind / "state.wal")["sha256"] for kind in results]
    medians = {kind: {key: statistics.median(r[key] for r in rows) for key in rows[0]}
               for kind, rows in results.items()}
    print(json.dumps({"kernel": platform.release(), "cpus": sorted(os.sched_getaffinity(0)),
                      "image_sha_runtime": hashlib.sha256(executable.read_bytes()).hexdigest(),
                      "seed": seed, "files": files, "samples": results, "median": medians,
                      "accounting": probes}, indent=2))


if __name__ == "__main__":
    main()

"""Crash and copied-WAL witness. Does not emulate device power loss."""
import argparse
import json
import selectors
import shutil
import signal
import subprocess
import tempfile
from pathlib import Path


def call(binary, path, phase):
    return subprocess.run([binary, path, "worker", phase], check=True, text=True,
                          capture_output=True, timeout=30).stdout


def read(binary, path):
    return json.loads(call(binary, path, "read"))


def wals(path):
    return {wal.relative_to(path): wal.read_bytes() for wal in path.rglob("state.wal")}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("parent", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve()
    with tempfile.TemporaryDirectory(dir=args.parent) as temp:
        root = Path(temp)
        base, old, new = (root / name for name in ("base", "old", "new"))
        call(binary, base, "fork-base")
        shutil.copytree(base, old)
        shutil.copytree(base, new)
        call(binary, old, "fork-old")
        a_lanes = [p for p, data in wals(old).items() if data != wals(base)[p]]
        assert len(a_lanes) == 1, a_lanes
        lane_a = a_lanes[0]

        proc = subprocess.Popen([binary, new, "worker", "fork-ack"], stdout=subprocess.PIPE)
        try:
            assert proc.stdout is not None
            with selectors.DefaultSelector() as selector:
                selector.register(proc.stdout, selectors.EVENT_READ)
                assert selector.select(timeout=30), "timed out before Sync ACK"
                assert proc.stdout.readline() == b"ACK\n"
        finally:
            proc.kill()
            proc.wait(timeout=10)
        assert proc.returncode == -signal.SIGKILL, proc.returncode
        verified = read(binary, new)
        assert verified == {"ok": True, "values": [40, 41]}, verified

        result = {"after_sigkill": verified}
        for name, corrupt in (
            ("valid_foreign_history", (old / lane_a).read_bytes()),
            ("torn_referenced_frame", (new / lane_a).read_bytes()[:-1]),
        ):
            altered = root / name
            shutil.copytree(new, altered)
            (altered / lane_a).write_bytes(corrupt)
            before = wals(altered)
            report = read(binary, altered)
            assert not report["ok"] and report["kind"] == "InvalidData", report
            assert "durable predecessor" in report["error"], report
            assert before == wals(altered), "rejected open changed WAL bytes"
            result[name] = {**report, "wal_bytes_preserved": True}
        coherent = read(binary, old)
        assert coherent == {"ok": True, "values": [10, 0]}, coherent
        result["coherent_older_image"] = coherent
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()

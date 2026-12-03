"""Captures two pre-fix receipts. Each uses only disposable temporary directories."""
import argparse
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("driver", type=Path)
p.add_argument("interposer", type=Path)
p.add_argument("--fixed", action="store_true")
args = p.parse_args()
driver = str(args.driver.resolve())


def start(live, archive):
    w = subprocess.Popen([driver, "session", live, archive], stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
    assert w.stdout.readline() == b"OPEN\n"
    return w


def command(w, action):
    w.stdin.write((action+"\n").encode())
    assert select.select([w.stdout], [], [], 15)[0]
    return w.stdout.readline().decode().strip()


def log(**fields):
    print(json.dumps(fields, sort_keys=True), flush=True)


with tempfile.TemporaryDirectory(prefix="nazo-fault-edges-") as tmp:
    root = Path(tmp)
    live, archive = root / "live", root / "archive"
    w = start(live, archive)
    for action in ["rotate 10", "set 1", "save"]:
        assert command(w, action)
    a = command(w, "set 2")
    assert a == "OK set 2"
    # Close and reopen to establish a completely written, previously accepted WAL before changing one byte.
    w.stdin.write(b"quit\n")
    assert w.wait(timeout=10) == 0
    w = start(live, archive)
    wal, = (live / "shard-0").glob("wal.*")
    before = wal.read_bytes()
    assert len(before) > 36 + 21
    with wal.open("r+b") as f:
        f.seek(-1, os.SEEK_END)
        f.write(bytes([before[-1] ^ 1]))
        f.flush()
        os.fsync(f.fileno())
    ack = command(w, "save")
    if ack:
        w.stdin.write(b"quit\n")
    rc = w.wait(timeout=10)
    checked = subprocess.run([driver, "check", root / "restored", archive, "2", "10"], capture_output=True, timeout=15)
    old = subprocess.run([driver, "check", root / "old", archive, "1", "10"], capture_output=True, timeout=15)
    log(case="live_wal_damaged_before_save", ack=ack, writer_exit=rc,
        new_tag_check_exit=checked.returncode, save_error=w.stderr.read().decode().strip(),
        new_tag_check_error=checked.stderr.decode().strip(),
        previous_tag_recoverable=(old.returncode == 0))
    if args.fixed:
        assert not ack and rc != 0 and old.returncode == 0 and checked.returncode != 0

with tempfile.TemporaryDirectory(prefix="nazo-fault-visible-") as tmp:
    root = Path(tmp)
    archive, live, destination = root / "archive", root / "live", root / "destination"
    w = start(live, archive)
    for action in ["rotate 10", "set 1", "save"]:
        assert command(w, action)
    w.stdin.write(b"quit\n")
    assert w.wait(timeout=10) == 0
    env = dict(os.environ, LD_PRELOAD=str(args.interposer.resolve()), CHECKPOINT_FAULT_CREATED=str(destination))
    restore = subprocess.Popen([driver, "check", destination, archive, "1", "10"], env=env,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
    assert select.select([restore.stdout], [], [], 15)[0]
    line = restore.stdout.readline().strip()
    if line == b"CREATED":
        public = subprocess.run([driver, "empty", destination, archive], capture_output=True, timeout=15)
        restore.send_signal(signal.SIGCONT)
        rc = restore.wait(timeout=15)
        log(case="open_during_restore", barrier="immediately_after_final_destination_mkdir",
            ordinary_open=public.stdout.decode().strip(), ordinary_exit=public.returncode,
            restore_exit=rc, restore_error=restore.stderr.read().decode().strip(),
            destination_exists_after_restore=destination.exists())
    else:
        rc = restore.wait(timeout=15)
        log(case="open_during_restore", final_destination_mkdir_seen=False, restore_exit=rc,
            output=line.decode())

    if args.fixed:
        assert line != b"CREATED" and rc == 0

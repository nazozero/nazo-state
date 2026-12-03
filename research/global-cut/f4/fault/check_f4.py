"""Black-box F4 data-integrity controls. Usage: python3 check_f4.py DRIVER full|reuse.

Every mutated source and every historical root has a positive native restore oracle.
Original F3 identities and its misdirected-segment witness live under sealed-reuse.
"""
import argparse
import ast
import hashlib
import json
import os
import select
import signal
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("driver", type=Path)
parser.add_argument("mode", choices=("full", "reuse"))
parser.add_argument("interposer", type=Path)
parser.add_argument("stopper", type=Path)
parser.add_argument("parallel_driver", type=Path)
options = parser.parse_args()
driver = str(options.driver.resolve())
env = dict(os.environ, NAZO_F4=options.mode)


def observe(case, **data):
    print(json.dumps(dict(case=case, mode=options.mode, **data), sort_keys=True), flush=True)


def run(op, live, archive, *args, lines=None, ok=True):
    proc = subprocess.run([driver, op, live, archive, *map(str, args)], input=lines,
                          env=env, capture_output=True, text=True, timeout=25)
    if ok:
        assert proc.returncode == 0, (op, proc.stdout, proc.stderr)
    return proc


def selected(archive):
    root = (archive / "epoch.root").read_bytes()
    number, = struct.unpack_from("<Q", root, 8)
    return root, archive / f"image.{number & 1}"


def object_file(directory, field):
    paths = list(directory.glob(field + ".*"))
    assert len(paths) == 1, paths
    return paths[0]


def record_hash(data):
    return hashlib.sha256(data).hexdigest()


def verified(archive, base, tag, pad):
    with tempfile.TemporaryDirectory(dir=base) as tmp:
        run("check", Path(tmp) / "restored", archive, tag, pad)


def write_bytes(path, data):
    with path.open("r+b") as target:
        target.write(data)
        target.truncate()
        target.flush()
        os.fsync(target.fileno())


def identity_rejection(proc):
    assert proc.returncode != 0
    assert "SAVED" not in proc.stdout, proc.stdout
    error = proc.stderr.strip()
    assert "InvalidData" in error and "panicked" not in error, error
    return error


def source_fixtures(base):
    virgin = base / "common"
    run("session", virgin, base / "unused", lines="quit\n")
    for tag in (1, 3):
        live, archive = base / f"writer-{tag}", base / f"point-{tag}"
        # Preserve the established database identity, then diverge through normal writes.
        shutil.copytree(virgin, live)
        result = run("session", live, archive, lines=f"rotate {10 + tag}\nset {tag}\nsave\nquit\n")
        assert "SAVED [4, 4]" in result.stdout, result.stdout
        verified(archive, base, tag, 10 + tag)
        run("read-live", live, archive, tag, 10 + tag)
    observe("independently_valid_same_seed_branches", cuts=[4, 4], tags=[1, 3])


def swap_source(live, donor, obj):
    root, other = live / "shard-0", donor / "shard-0"
    name = object_file(root, obj).name
    a, b = (root / name).read_bytes(), (other / name).read_bytes()
    assert len(a) == len(b) and a != b and a[:36] == b[:36], (obj, len(a), len(b))
    writes = [(root / name, a, b)]
    if obj == "snapshot":
        # A genuine snapshot is CRC-bound by its native manifest. Move the matched
        # native manifest too so rejection cannot be attributed to mixing that pair.
        path = root / "manifest"
        here, there = path.read_bytes(), (other / "manifest").read_bytes()
        assert len(here) == len(there) and here != there
        writes.append((path, here, there))
    for path, _, data in writes:
        write_bytes(path, data)
    return writes, len(a)


def negative_source(base, obj, moment):
    trial = base / f"{obj}-{moment}"
    trial.mkdir()
    live, archive = trial / "live", trial / "archive"
    shutil.copytree(base / "writer-1", live)
    shutil.copytree(base / "point-1", archive)
    root_before = selected(archive)[0]
    if moment == "open":
        proc = subprocess.Popen([driver, "session", live, archive], stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, text=True)
        try:
            assert select.select([proc.stdout], [], [], 15)[0] and proc.stdout.readline() == "OPEN\n"
            writes, size = swap_source(live, base / "writer-3", obj)
            stdout, stderr = proc.communicate("save\nquit\n", timeout=20)
            res = subprocess.CompletedProcess(proc.args, proc.returncode, stdout, stderr)
            error = identity_rejection(res)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
    else:
        writes, size = swap_source(live, base / "writer-3", obj)
        proc = run("session", live, archive, lines="save\nquit\n", ok=False)
        error = identity_rejection(proc)
        assert "OPEN" not in proc.stdout, proc.stdout
    assert selected(archive)[0] == root_before
    verified(archive, base, 1, 11)
    # Restoring the original bytes alone must repair this exact live fixture.
    for path, original, _ in writes:
        write_bytes(path, original)
    run("read-live", live, archive, 1, 11)
    assert "SAVED [4, 4]" in run("session", live, archive, lines="save\nquit\n").stdout
    verified(archive, base, 1, 11)
    observe("writer_identity_rejects_misdirected_valid_file", source=obj, when=moment,
            bytes=size, paired_manifest=(obj == "snapshot"), previous_root_preserved=True,
            donor_digest=record_hash(writes[0][2]), original_digest=record_hash(writes[0][1]),
            kind=error, restored_and_resaved=True)


def archive_generation(base):
    trial = base / "reuse"
    trial.mkdir()
    live, archive = trial / "live", trial / "archive"
    result = run("session", live, archive, lines="rotate 11\nset 1\nsave\nquit\n")
    assert "SAVED [4, 4]" in result.stdout
    root1, slot1 = selected(archive)
    verified(archive, base, 1, 11)
    first = object_file(slot1 / "shard-0", "snapshot")
    first_wal = object_file(slot1 / "shard-0", "wal")
    with first.open("rb") as pin:
        first_meta = os.fstat(pin.fileno())
        first_bytes = pin.read()
        hist = trial / "history"
        hist.mkdir()
        (hist / "epoch.root").write_bytes(root1)
        shutil.copytree(slot1, hist / slot1.name, copy_function=os.link)
        result = run("session", live, archive, lines="set 2\nsave\nquit\n")
        assert "SAVED [7, 7]" in result.stdout
        root2, slot2 = selected(archive)
        assert root1 != root2 and slot1 != slot2
        snap2 = object_file(slot2 / "shard-0", "snapshot")
        wal2 = object_file(slot2 / "shard-0", "wal")
        assert snap2.read_bytes() == first_bytes
        reused = os.path.samestat(first_meta, snap2.stat())
        assert reused == (options.mode == "reuse"), (first_meta, snap2.stat())
        assert not os.path.samestat(first_wal.stat(), wal2.stat())
        assert not os.path.samefile(snap2, object_file(live / "shard-0", "snapshot"))
        verified(hist, base, 1, 11)
        verified(archive, base, 2, 11)
        # A flipped root alone must fail an otherwise proven restorable cut.
        altered = bytearray(root1)
        altered[-1] ^= 1
        (hist / "epoch.root").write_bytes(altered)
        error = run("reject", trial / "refused", hist).stdout.strip()
        assert "REJECTED InvalidData" in error, error
        assert not (trial / "refused").exists()
        (hist / "epoch.root").write_bytes(root1)
        verified(hist, base, 1, 11)
        observe("historical_root_corruption", root_bytes=len(root1), rejection=error,
                corrected_root_restores=True)
        # Damage the shared snapshot in-place. Historic and current reach the same
        # physical inode only with reuse. An active WAL must never be hardlinked.
        data = bytearray(first_bytes)
        data[-1] ^= 1
        write_bytes(first, data)
        failed = [hist] + ([archive] if reused else [])
        for i, item in enumerate(failed):
            e = run("reject", trial / f"damaged-{i}", item).stdout.strip()
            assert "REJECTED InvalidData" in e, e
        if not reused:
            verified(archive, base, 2, 11)
        write_bytes(first, first_bytes)
        verified(hist, base, 1, 11)
        verified(archive, base, 2, 11)
        for tag in (3, 4):
            result = run("session", live, archive, lines=f"rotate {10 + tag}\nset {tag}\nsave\nquit\n")
            assert "SAVED" in result.stdout
            verified(archive, base, tag, 10 + tag)
        # Old slot names have now both been reused for different snapshots.
        for slot in (slot1, slot2):
            assert not os.path.samestat(first_meta, object_file(slot / "shard-0", "snapshot").stat())
        verified(hist, base, 1, 11)
        # Roll only the selector back after that historical lane has been reused.
        # Both selector and recycled objects are independently valid; same lane
        # number does not make them the same committed cut.
        wrong = trial / "rolled-back-selector"
        shutil.copytree(archive, wrong)
        (wrong / "epoch.root").write_bytes(root1)
        stale_error = run("reject", trial / "wrong-history", wrong).stdout.strip()
        assert "REJECTED InvalidData" in stale_error, stale_error
        (wrong / "epoch.root").write_bytes(selected(archive)[0])
        verified(wrong, base, 4, 14)
        observe("recycled_lane_rejects_valid_historical_selector", error=stale_error,
                proper_root_restores=True)
        shutil.rmtree(hist)
        final_meta = os.fstat(pin.fileno())
        assert final_meta.st_nlink == 0
        pin.seek(0)
        assert pin.read() == first_bytes
        observe("two_slot_inode_lifetime", archive_snapshot_reused=reused,
                wal_always_distinct=True, archived_snapshot_independent_of_live=True,
                affected_checkpoints=len(failed), final_open_pin_links=final_meta.st_nlink,
                old_snapshot_bytes=len(first_bytes), active_tag=4)


def interrupted_commit(base, stage):
    trial = base / ("io-" + stage)
    trial.mkdir()
    live, archive = trial / "live", trial / "archive"
    shutil.copytree(base / "writer-1", live)
    shutil.copytree(base / "point-1", archive)
    root_before = selected(archive)[0]
    verified(archive, base, 1, 11)
    result = subprocess.run([driver, "session", live, archive], input="set 2\nsave\nquit\n",
                            env=dict(env, LD_PRELOAD=str(options.interposer.resolve()),
                                     F4_FAULT_STAGE=stage, F4_FAULT_DIR=str(archive),
                                     F4_FAULT_ROOT=str(archive / "epoch.root")),
                            capture_output=True, text=True, timeout=20)
    marker = {"before": "INJECT_ENOSPC_BEFORE_RENAME", "after": "INJECT_EIO_AFTER_RENAME"}[stage]
    code = {"before": 28, "after": 5}[stage]
    assert result.returncode and "SAVED" not in result.stdout
    assert marker in result.stderr and f"code: {code}," in result.stderr, result.stderr
    same_root = selected(archive)[0] == root_before
    assert same_root == (stage == "before")
    tag = 1 if same_root else 2
    verified(archive, base, tag, 11)
    again = run("session", live, archive, lines="save\nquit\n")
    assert "SAVED [7, 7]" in again.stdout, again.stdout
    verified(archive, base, 2, 11)
    observe("failed_publish_retry", stage=stage, errno=code, marker=marker, ack=False,
            immediately_restored_tag=tag, retry_tag=2)


def cut_around_writer_seal(base, stage):
    trial = base / ("seal-interrupt-" + stage)
    trial.mkdir()
    live, archive = trial / "live", trial / "archive"
    shutil.copytree(base / "writer-1", live)
    shutil.copytree(base / "point-1", archive)
    wal = object_file(live / "shard-0", "wal")
    wal_size = wal.stat().st_size
    selector = live / "state.wal/layout-v1-2-sealed" / ("seal-0." + wal.name.split(".")[1])
    original_seal = selector.read_bytes()
    child = subprocess.Popen([driver, "session", live, archive], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0,
                             env=dict(env, LD_PRELOAD=str(options.stopper.resolve()),
                                      CHECKPOINT_FAULT_STAGE=stage, CHECKPOINT_FAULT_SELECTOR=str(selector)))
    try:
        assert select.select([child.stdout], [], [], 15)[0] and child.stdout.readline() == b"OPEN\n"
        # Same values make all permitted cross-shard schedules share the existing
        # value oracle; the returned vector independently identifies cut progress.
        child.stdin.write(b"set 1\n")
        for _ in range(3):
            assert select.select([child.stdout], [], [], 15)[0]
            line = child.stdout.readline().decode().strip()
            if line == stage.upper():
                break
            assert line == "OK set 1", (stage, line)
        assert line == stage.upper()
        child.kill()
        assert child.wait(timeout=10) == -signal.SIGKILL
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
    physical_at_kill = wal.stat().st_size
    assert physical_at_kill > wal_size
    assert (selector.read_bytes() == original_seal) == (stage == "before")
    verified(archive, base, 1, 11)
    clean = run("session", live, archive, lines="save\nquit\n")
    cut = ast.literal_eval(next(line[6:] for line in clean.stdout.splitlines() if line.startswith("SAVED ")))
    assert (cut[0] == 4) if stage == "before" else (4 < cut[0] <= 7), cut
    retained = wal.stat().st_size
    assert retained == (wal_size if stage == "before" else physical_at_kill)
    verified(archive, base, 1, 11)
    observe("writer_seal_rename_SIGKILL", stage=stage, original_wal_bytes=wal_size,
            physical_wal_bytes_at_kill=physical_at_kill, recovered_wal_bytes=retained,
            recovered_vector=cut, values_checked=True)


def established_shard_is_not_initialized_twice(base):
    trial = base / "lost-live-shard"
    trial.mkdir()
    live, archive = trial / "live", trial / "archive"
    shutil.copytree(base / "writer-1", live)
    shutil.copytree(base / "point-1", archive)
    original = live / "shard-0"
    saved = trial / "original-shard"
    original.rename(saved)
    original.mkdir()
    failed = run("session", live, archive, lines="save\nquit\n", ok=False)
    error = identity_rejection(failed)
    assert "OPEN" not in failed.stdout and "missing shard manifest" in error, error
    verified(archive, base, 1, 11)
    shutil.rmtree(original)
    saved.rename(original)
    run("read-live", live, archive, 1, 11)
    observe("established_shard_payload_lost", error=error, original_directory_restores=True)


def failed_sibling_must_join(base):
    trial = base / "four-lanes"
    trial.mkdir()
    live, archive = trial / "live", trial / "archive"
    helper = str(options.parallel_driver.resolve())
    child = subprocess.Popen([helper, "writer", live, archive], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0,
                             env=dict(env, LD_PRELOAD=str(options.interposer.resolve()),
                                      F4_PARALLEL_DIR=str(trial)))
    try:
        assert select.select([child.stdout], [], [], 15)[0] and child.stdout.readline() == b"SAVED_FIRST\n"
        root, slot = selected(archive)
        def contents():
            return {p.relative_to(slot): record_hash(p.read_bytes()) for p in slot.rglob("*") if p.is_file()}
        original = contents()
        child.stdin.write(b"begin\n")
        end = time.monotonic() + 15
        while not (trial / "failed-in-lane").exists() and time.monotonic() < end:
            assert child.poll() is None, child.stderr.read().decode()
            time.sleep(.002)
        assert (trial / "failed-in-lane").exists()
        tids = [int((trial / f"lane-{id}").read_text()) for id in range(4)]
        assert len(set(tids)) == 4 and tids[0] != child.pid and tids[2] != child.pid
        # The caller cannot return an error while a sibling can still touch staging.
        assert not select.select([child.stdout], [], [], .25)[0]
        assert contents() == original and selected(archive)[0] == root
        (trial / "release").touch()
        assert select.select([child.stdout], [], [], 15)[0] and child.stdout.readline() == b"FAILED_ENOSPC\n"
        assert (trial / "released-lane").exists() and selected(archive)[0] == root and original == contents()
        subprocess.run([helper, "read", trial / "old-recovered", archive, "1"], check=True, env=env, timeout=15)
        child.stdin.write(b"retry\n")
        assert child.wait(timeout=15) == 0 and child.stdout.readline() == b"RETRIED\n"
        subprocess.run([helper, "read", trial / "new-recovered", archive, "2"], check=True, env=env, timeout=15)
        observe("all_four_archive_jobs_join_on_subordinate_ENOSPC", distinct_copy_threads=len(set(tids)),
                injected_in_child_thread=True, held_sibling_in_child_thread=True, old_selected_bytes_preserved=True,
                error_returned_after_sibling_released=True, same_handle_retry=True,
                old_and_new_cuts_verified=True)
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()


with tempfile.TemporaryDirectory(prefix="nazo-f4-check-") as tmp:
    base = Path(tmp)
    source_fixtures(base)
    for obj in ("wal", "snapshot"):
        for moment in ("open", "reopen"):
            negative_source(base, obj, moment)
    archive_generation(base)
    established_shard_is_not_initialized_twice(base)

    for stage in ("before", "after"):
        interrupted_commit(base, stage)
        cut_around_writer_seal(base, stage)

    failed_sibling_must_join(base)

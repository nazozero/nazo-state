#!/usr/bin/env python3
"""Mechanism falsifiers using F3 reference files and its unmodified restore oracle.

Usage: python3 controls.py F3_ROOT DRIVER
Linux with unprivileged mount+user namespace for a small, private full filesystem.
Run with plain Python. Assertions form part of the controls.
"""
import errno
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import struct
import subprocess
import sys
import tempfile

F3 = Path(sys.argv[1]).resolve()
DRIVER = Path(sys.argv[2]).resolve()
SELF = Path(__file__).resolve()


def record(case, **fields):
    print(json.dumps(dict(case=case, **fields), sort_keys=True), flush=True)


def run(command, **kwargs):
    return subprocess.run(command, timeout=30, text=True, capture_output=True, **kwargs)


def f3(action, live, archive, *extra, commands=None):
    result = run([DRIVER, action, live, archive, *map(str, extra)], input=commands, check=True)
    return result.stdout.strip()


def session(live, archive, commands):
    return f3("session", live, archive, commands="\n".join([*commands, "quit", ""]))


def restore(archive, tag):
    # Restore to a fresh writable database and check all eight live/absent fields
    # in the F3 workload oracle. Its ordinary recovery requires zero trimmed bytes.
    with tempfile.TemporaryDirectory() as directory:
        return f3("check", Path(directory) / "target", archive, tag, 10)


def sync_dir(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def sha_file(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def epoch(root):
    return struct.unpack_from("<Q", root, 8)[0]


def bind(archive):
    # The reference writer already produced and synced these files. Capture their
    # expected bytes BEFORE allowing a swap. This is a cold setup/verification pass.
    root = (archive / "epoch.root").read_bytes()
    lane = archive / f"image.{epoch(root) % 2}"
    objects = {p.relative_to(lane): sha_file(p) for p in sorted(lane.glob("shard-*/*"))}
    assert len(objects) == 6
    return root, objects


def make_source(place):
    live = place / "source"
    archive = place / "sealed"
    assert "SAVED [4, 4]" in session(live, archive, ["rotate 10", "set 1", "save"])
    first = bind(archive)
    restore(archive, 1)
    assert "SAVED [7, 7]" in session(live, archive, ["set 2", "save"])
    second = bind(archive)
    restore(archive, 2)
    return archive, first, second


def no_hook(stage):
    pass


def crc32c(data):
    value = 0xffffffff
    for byte in data:
        value ^= byte
        for _ in range(8):
            value = (value >> 1) ^ (0x82f63b78 if value & 1 else 0)
    return value ^ 0xffffffff


def ensure_initial_root(point):
    if not point.exists():
        point.mkdir()
    if not (point / "epoch.root").exists():
        if any(child.name != "epoch.next" for child in point.iterdir()):
            raise ValueError("missing selector in populated point")
        empty = b"NZWCUT02" + struct.pack("<QI", 0, 2) + bytes(24)
        with (point / "epoch.next").open("wb", buffering=0) as selector:
            selector.write(empty + struct.pack("<I", crc32c(empty)))
            os.fsync(selector.fileno())
        (point / "epoch.next").replace(point / "epoch.root")
    # Resolve any previous uncertain rename before retiring/reusing either lane.
    sync_dir(point)
    sync_dir(point.parent)
    current = (point / "epoch.root").read_bytes()
    if (len(current) != 48 or current[:8] != b"NZWCUT02" or
            struct.unpack_from("<I", current, 16)[0] != 2 or
            crc32c(current[:-4]) != struct.unpack_from("<I", current, 44)[0]):
        raise ValueError("invalid current selector")
    return current


def retire(old, hook):
    if old.exists():
        for f in old.glob("shard-*/*"):
            f.unlink()
            hook("during-retire")
        shutil.rmtree(old)
        sync_dir(old.parent)


def publish(archive, point, binding, hook=no_hook):
    """Stage links, verify expected bytes, publish F3's compact root, retire old names.

    Single owner of the source names during staging, immutable selected inodes,
    no concurrent collector. For independent readback, F3 uses its own IEEE-CRC
    selector and native checks. Hash scans here give no O(delta) time guarantee.
    """
    root, expected = binding
    lane_name = f"image.{epoch(root) % 2}"
    current = ensure_initial_root(point)
    lane = point / lane_name
    old = point / f"image.{1 - epoch(root) % 2}"
    if current == root:
        for rel, wanted in expected.items():
            if sha_file(lane / rel) != wanted:
                raise ValueError(f"sealed file mismatch: {rel}")
        retire(old, hook)
        return
    if epoch(root) != epoch(current) + 1:
        raise ValueError("rejected stale or conflicting selector before staging")
    if lane.exists():
        shutil.rmtree(lane)
    lane.mkdir()
    for rel, wanted in expected.items():
        target = lane / rel
        target.parent.mkdir(exist_ok=True)
        os.link(archive / lane_name / rel, target)
        hook("link")
        if sha_file(target) != wanted:
            raise ValueError(f"sealed file mismatch: {rel}")
    for shard in lane.iterdir():
        sync_dir(shard)
    sync_dir(lane)
    hook("before-selector-create")
    with (point / "epoch.next").open("wb", buffering=0) as next_root:
        hook("before-selector-write")
        assert next_root.write(root) == len(root)
        os.fsync(next_root.fileno())
    sync_dir(point)
    hook("before-root-rename")
    (point / "epoch.next").replace(point / "epoch.root")
    hook("after-root-rename")
    sync_dir(point)
    hook("before-retire")
    retire(old, hook)


def killed(publish_action, stage):
    # Child stops at a deterministic syscall boundary. Parent sends SIGKILL.
    pid = os.fork()
    if pid == 0:
        try:
            publish_action(lambda at: os.kill(os.getpid(), signal.SIGSTOP) if at == stage else None)
            os._exit(2)
        except BaseException:
            os._exit(3)
    child, result = os.waitpid(pid, os.WUNTRACED)
    assert child == pid and os.WIFSTOPPED(result), (stage, result)
    os.kill(pid, signal.SIGKILL)
    assert os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]) == -signal.SIGKILL


def process_controls(place):
    source, first, second = make_source(place)
    for stage in ["link", "before-root-rename", "after-root-rename", "before-retire", "during-retire"]:
        point = place / f"kill-{stage}"
        publish(source, point, first)
        killed(lambda hook: publish(source, point, second, hook), stage)
        tag = 1 if stage in ("link", "before-root-rename") else 2
        restore(point, tag)
        # In a completed point the root's epoch determines which slot is in use.
        assert (point / "epoch.root").read_bytes() == (first if tag == 1 else second)[0]
        record("SIGKILL", stage=stage, restored_tag=tag, writable_f3_restore=True)
        if stage == "after-root-rename":
            active = next((point / "image.0/shard-0").glob("wal.*"))
            inode = active.stat().st_ino
            publish(source, point, second)
            assert active.stat().st_ino == inode
            restore(point, 2)
            try:
                publish(source, point, first)
            except ValueError as error:
                assert "stale" in str(error)
            else:
                raise AssertionError("stale request replaced a published root")
            restore(point, 2)
            record("post-rename-retry", retry_same_inode=True, restored_tag=2,
                   stale_request_refused=True, inactive_lane_retired=not (point / "image.1").exists())
    # OS metadata failures after an atomic rename have uncertain acknowledgement.
    # A full tmpfs cannot reliably force a directory fsync/unlink to fail here.
    # Inject the error at the control hook and label it separately from real ENOSPC.
    for stage in ["after-root-rename", "during-retire"]:
        point = place / f"injected-{stage}"
        publish(source, point, first)
        def error_at(at):
            if at == stage:
                raise OSError(errno.ENOSPC, "control hook")
        try:
            publish(source, point, second, error_at)
        except OSError as error:
            assert error.errno == errno.ENOSPC
        else:
            raise AssertionError("fault hook did not trigger")
        restore(point, 2)
        publish(source, point, second)
        restore(point, 2)
        record("injected-ENOSPC", stage=stage, save_reported_error=True,
               observed_tag=2, retry_restored_tag=2, actual_kernel_errno=False)
    initial = place / "killed-first"
    killed(lambda hook: publish(source, initial, first, hook), "before-root-rename")
    assert epoch((initial / "epoch.root").read_bytes()) == 0
    assert "REJECTED" in f3("reject", place / "unpublished", initial)
    publish(source, initial, first)
    restore(initial, 1)
    record("first-save-kill-before-rename", usable_before_retry=False, retry_restored_tag=1)

    # Repeat the official two-database substitution: an independent valid WAL
    # has identical shard/generation/cut, length and valid frame CRCs.
    donor = place / "donor"
    session(place / "donor-live", donor, ["rotate 10", "set 3", "save"])
    restore(donor, 3)
    assert "SAVED [4, 4]" in session(place / "standalone-live", place / "original", ["rotate 10", "set 1", "save"])
    original = place / "original"
    original_wal = next((original / "image.1/shard-0").glob("wal.*"))
    donor_wal = donor / original_wal.relative_to(original)
    assert original_wal.stat().st_size == donor_wal.stat().st_size == 167
    assert original_wal.read_bytes() != donor_wal.read_bytes()
    weak = place / "weak-live"
    shutil.copytree(place / "standalone-live", weak)
    shutil.copyfile(donor_wal, weak / "shard-0" / original_wal.name)
    # Native open replays the donor and accepts. An explicit save faithfully
    # archives the mixed state. Failure of both semantic oracles plus donor
    # decode proves that opening a prefix and recomputing a digest can bless it.
    mixed = place / "mixed"
    assert "SAVED [4, 4]" in session(weak, mixed, ["save"])
    for tag in (1, 3):
        refused = run([DRIVER, "check", place / f"not-tag-{tag}", mixed, str(tag), "10"])
        assert refused.returncode != 0 and f"shard {int(tag == 3)} key always wrong" in refused.stderr, refused
    record("unbound-live-input", same_cut=[4, 4], bytes=167, save_acknowledged=True,
           recovered_shard_tags=[3, 1])
    previous = bind(original)
    point = place / "protected"
    publish(original, point, previous)
    # A save with no mutations asks for the same cut in the next epoch. The
    # old point and its source are distinct directory entries. Replace the new
    # source file name only after the writer's expected bytes were sealed.
    assert "SAVED [4, 4]" in session(place / "standalone-live", original, ["save"])
    saved = bind(original)
    original_wal = next((original / "image.0/shard-0").glob("wal.*"))
    original_wal.unlink()
    os.link(donor_wal, original_wal)
    try:
        publish(original, point, saved)
    except ValueError as error:
        assert "wal." in str(error)
    else:
        raise AssertionError("substitution was accepted at publish")
    restore(point, 1)
    assert (point / "epoch.root").read_bytes() == previous[0]
    record("wrong-WAL-before-publish", same_cut=[4, 4], bytes=167, detected=True, prior_tag=1)
    good = place / "after"
    publish(source, good, first)
    wrong = next((good / "image.1/shard-0").glob("wal.*"))
    wrong.unlink()
    os.link(donor_wal, wrong)
    msg = f3("reject", place / "rejected", good)
    assert "checksum mismatch" in msg
    record("wrong-WAL-after-publish", kernel_link=True, f3_rejection=msg)

    # A link to an actual LIVE WAL continues growing. The production writer
    # unlinks & replaces its shard files when rotating; a pinned inode survives.
    alias = place / "open-wal-alias"
    live = place / "alias-live"
    reference = place / "alias-reference"
    session(live, reference, ["rotate 10", "set 1", "save"])
    live_wal = next((live / "shard-0").glob("wal.*"))
    os.link(live_wal, alias)
    before = alias.stat()
    initial_bytes = alias.read_bytes()
    session(live, reference, ["set 2", "save"])
    assert len(alias.read_bytes()) > len(initial_bytes) and alias.read_bytes().startswith(initial_bytes)
    record("active-WAL-hardlink-grows", before=before.st_size, after=alias.stat().st_size,
           same_inode=alias.stat().st_ino == live_wal.stat().st_ino)
    isolated = place / "isolated"
    isolated.mkdir()
    source, first, second = make_source(isolated)
    stable = isolated / "rooted"
    def allocated(roots):
        objects = {}
        for root in roots:
            for path in root.rglob("*"):
                if path.is_file():
                    st = path.stat()
                    objects[(st.st_dev, st.st_ino)] = st.st_blocks * 512
        return sum(objects.values())
    before = allocated([source])
    publish(source, stable, first)
    payload_size = sum((stable / "image.1" / rel).stat().st_size for rel in first[1])
    record("local-link-accounting", selected_files=len(first[1]),
           selected_bytes=payload_size, new_payload_bytes_written=0,
           selector_written_bytes=len(first[0]), initial_empty_selector_bytes=48,
           added_allocated_regular_file_bytes=allocated([source, stable])-before,
           note="fresh same-filesystem point from presealed files; excludes directory blocks, journal, sealing and verification reads")
    pinned = next((stable / "image.1/shard-0").glob("snapshot.*"))
    relative = pinned.relative_to(stable)
    assert os.path.samefile(pinned, source / relative)
    # F3 deletes its inactive lane wholesale before making a new generation.
    session(isolated / "source", source, ["rotate 20", "rotate 21", "set 3", "save"])
    assert not os.path.samefile(pinned, source / relative)
    restore(stable, 1)
    shutil.rmtree(isolated / "source")
    shutil.rmtree(source)
    restore(stable, 1)
    size = pinned.stat().st_size
    with pinned.open("rb") as outstanding:
        shutil.rmtree(stable)
        st = os.fstat(outstanding.fileno())
        assert st.st_nlink == 0 and st.st_blocks > 0 and len(outstanding.read()) == size
        record("sealed-lane-reuse-and-collection", prior_tag_after_source_deleted=1,
               name_reused_new_inode=True, links_after_unlink=st.st_nlink,
               retained_inode_blocks_512=st.st_blocks, retained_inode_bytes=size)


    # Separate test for corruption of a legitimately shared inode. Unlink/replace
    # did not modify the old inode above. An in-place byte fault WILL affect all
    # roots that use the same object. Verify an independent copy on another st_dev.
    isolated = place / "shared-corruption"
    isolated.mkdir()
    source, first, _ = make_source(isolated)
    points = [isolated / "a", isolated / "b"]
    for pt in points:
        publish(source, pt, first)
    selected = next((points[0] / "image.1/shard-0").glob("wal.*"))
    other = points[1] / selected.relative_to(points[0])
    with tempfile.TemporaryDirectory(dir="/dev/shm") as export_tmp:
        remote = Path(export_tmp) / "archive"
        shutil.copytree(points[0], remote)
        assert remote.stat().st_dev != points[0].stat().st_dev
        restore(remote, 1)
        assert os.path.samefile(selected, other)
        with selected.open("r+b", buffering=0) as damaged:
            byte = damaged.read(1)[0]
            damaged.seek(0)
            damaged.write(bytes([byte ^ 1]))
            os.fsync(damaged.fileno())
        for pt in points:
            assert "REJECTED" in f3("reject", isolated / "unpublished", pt)
        shutil.rmtree(isolated)
        restore(remote, 1)
        record("shared-inode-damage", dependent_points_rejected=2,
               independent_copy_restored_after_source_removed=1, different_st_dev=True)


def fill_blocks(path):
    size = os.statvfs(path.parent)
    with path.open("xb") as out:
        os.posix_fallocate(out.fileno(), 0, size.f_bavail * size.f_frsize)
    assert os.statvfs(path.parent).f_bavail == 0


def full_disk(place):
    # Only within a fresh, small, private tmpfs mount in a user+mount namespace.
    assert os.statvfs(place).f_blocks * os.statvfs(place).f_frsize <= 2**20
    source, first, second = make_source(place)
    for stage in ["append-new-segment", "before-selector-create", "before-selector-write"]:
        point = place / stage
        publish(source, point, first)
        filler = place / "fill"
        filler.mkdir()
        try:
            if stage == "append-new-segment":
                fill_blocks(filler / "bytes")
                with (place / "unpublished-segment").open("wb", buffering=0) as segment:
                    segment.write(b"x")
            else:
                def constrain(at):
                    if at != stage:
                        return
                    if stage == "before-selector-create":
                        left = os.statvfs(filler).f_favail
                        for i in range(left):
                            (filler / str(i)).touch(exist_ok=False)
                        assert os.statvfs(filler).f_favail == 0
                    else:
                        fill_blocks(filler / "bytes")
                publish(source, point, second, constrain)
        except OSError as error:
            assert error.errno == errno.ENOSPC, (stage, error)
            record("kernel-ENOSPC", stage=stage, errno=error.errno,
                   available_blocks=os.statvfs(place).f_bavail,
                   available_inodes=os.statvfs(place).f_favail)
        else:
            raise AssertionError(f"{stage} succeeded unexpectedly")
        assert (point / "epoch.root").read_bytes() == first[0]
        # Run the oracle's writable restoration *on a different filesystem*, while
        # the selected source remains full. F3 requires its existing archive lock.
        restore(point, 1)
        shutil.rmtree(filler)
        publish(source, point, second)
        restore(point, 2)
        record("full-disk-restore-and-retry", stage=stage, restored_while_full=1, after_retry=2)
        shutil.rmtree(point)


if __name__ == "__main__":
    if len(sys.argv) > 3:
        full_disk(Path(sys.argv[3]))
    else:
        fixed = run([sys.executable, F3 / "fault/check_swap.py", "--fixed", DRIVER], check=True)
        print(fixed.stdout, end="", flush=True)
        record("identity", f3_tree=run(["git", "-C", F3, "rev-parse", "HEAD^{tree}"],
                                      check=True).stdout.strip(),
               driver_sha256=sha_file(DRIVER), script_sha256=sha_file(SELF))
        with tempfile.TemporaryDirectory(dir=Path.cwd()) as raw:
            process_controls(Path(raw))
        with tempfile.TemporaryDirectory() as mountpoint:
            subprocess.run(["unshare", "-Urm", "sh", "-ec",
                'mount -t tmpfs -o size=1M,nr_inodes=160 tmpfs "$1"; exec "$2" "$3" "$4" "$5" "$1"',
                "private-fs", mountpoint, sys.executable, SELF, F3, DRIVER], check=True, timeout=50)

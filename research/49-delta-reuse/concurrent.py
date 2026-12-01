"""Linux-only concurrency and ambiguous I/O controls for the release Rust library."""

import ctypes
import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time
from multiprocessing.pool import ThreadPool
from pathlib import Path


HERE = Path(__file__).resolve().parent
A, B, C, D = 1, 2, 3, 4  # Different lock stripes in the prototype.


def eventually(predicate):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        result = predicate()
        if result:
            return result
        time.sleep(0.002)
    raise AssertionError("expected control point was not observed")


def failed_io(fn, fragment):
    try:
        fn()
    except OSError as err:
        assert fragment in str(err), str(err)
        return str(err)
    raise AssertionError("unexpected success")


def instrument():
    shim = ctypes.CDLL(None)
    for name in ("hold_reset", "hold_release", "hold_paused", "hold_entries",
                 "hold_other_successes", "hold_arm"):
        f = getattr(shim, name)
        f.argtypes = [ctypes.c_int] if name == "hold_arm" else []
        f.restype = ctypes.c_int if name in ("hold_paused", "hold_entries",
                                              "hold_other_successes") else None
    return shim


def held_write(store, shim, fail):
    shim.hold_arm(int(fail))
    store.commit(0, {A: b"new-A"})


def independent_before_eio(path, shim):
    from store import Store
    db = Store.create(path)
    try:
        db.commit(0, {A: b"old-A"})
        shim.hold_reset()

        def other():
            db.commit(1, {B: b"ack-B"})
            db.copy_value(2, B, C)
            return db.get(B), db.get(C)

        with ThreadPool(processes=2) as pool:
            slow = pool.apply_async(held_write, (db, shim, True))
            try:
                eventually(shim.hold_paused)
                fast = pool.apply_async(other)
                assert fast.get(timeout=5) == (b"ack-B", b"ack-B")
                assert not slow.ready() and shim.hold_paused()
                other_successes = shim.hold_other_successes()
                assert other_successes == 2
            finally:
                shim.hold_release()
            eio = failed_io(lambda: slow.get(timeout=5), "os error 5")
            assert shim.hold_entries() == 1
        poisoned = {}
        for name, fn in (("read", lambda: db.get(B)),
                         ("write", lambda: db.commit(0, {D: b"rejected"})),
                         ("copy", lambda: db.copy_value(0, B, D)),
                         ("retire", lambda: db.reclaim(0))):
            poisoned[name] = failed_io(fn, "reopen required")
    finally:
        db.close()

    reopens = []
    for _ in range(2):
        db = Store.open(path)
        try:
            values = [db.get(key) for key in [A, B, C, D]]
            assert values[0] in (b"old-A", b"new-A")
            assert values[1:] == [b"ack-B", b"ack-B", None]
            reopens.append([v.decode() if v is not None else None for v in values])
        finally:
            db.close()
    assert reopens[0] == reopens[1]
    return {"held_syscall_entries": 1, "held_result": eio,
            "disjoint_real_fdatasync_successes_before_release": other_successes,
            "B_and_copy_to_C_acked_and_read_while_A_held": True,
            "post_eio_operations": poisoned, "two_reopens_in_ABCD_order": reopens}


def conflicts_wait(path, shim):
    from store import Store
    db = Store.create(path)
    try:
        db.commit(0, {A: b"old-A"})
        shim.hold_reset()
        tids = queue.Queue()

        def conflict():
            tids.put(threading.get_native_id())
            db.copy_value(1, A, D)

        with ThreadPool(processes=3) as pool:
            slow = pool.apply_async(held_write, (db, shim, False))
            try:
                eventually(shim.hold_paused)
                dependent = pool.apply_async(conflict)
                tid = tids.get(timeout=5)
                # The kernel wait channel is additional process-level evidence.
                # The data assertion below detects any copy of the pre-ACK old A.
                wchan_file = Path("/proc/self/task") / str(tid) / "wchan"

                def waiting_on_futex():
                    word = wchan_file.read_text().strip()
                    return word if "futex" in word else None

                wait_channel = eventually(waiting_on_futex)
                disjoint = pool.apply_async(db.commit, (2, {B: b"free"}))
                disjoint.get(timeout=5)
                assert db.get(B) == b"free" and not dependent.ready()
                assert shim.hold_paused() and shim.hold_other_successes() == 1
                assert (path / "lane-1").stat().st_size == 0
            finally:
                shim.hold_release()
            slow.get(timeout=5)
            dependent.get(timeout=5)
        assert db.get(A) == db.get(D) == b"new-A" and shim.hold_entries() == 1
    finally:
        db.close()
    db = Store.open(path)
    try:
        assert db.get(D) == db.get(A) == b"new-A" and db.get(B) == b"free"
    finally:
        db.close()
    return {"held_syscall_entries": 1, "dependent_thread_wait_channel": wait_channel,
            "dependent_lane_bytes_before_release": 0,
            "disjoint_real_fdatasync_successes_before_release": 1,
            "dependent_observed_A_after_ack": "new-A", "verified_on_reopen": True}


def main():
    if not __debug__:
        raise RuntimeError("run without -O")
    if len(sys.argv) == 3 and sys.argv[1] == "--worker":
        base = Path(sys.argv[2])
        shim = instrument()
        result = {"kind": "Linux threads, kernel syscalls and one injected EIO; no power cut",
                  "independent_before_error": independent_before_eio(base / "error", shim),
                  "shared_source": conflicts_wait(base / "conflict", shim)}
        print(json.dumps(result, indent=2, sort_keys=True))
        return
    with tempfile.TemporaryDirectory() as temporary:
        so = Path(temporary) / "hold_sync.so"
        subprocess.run(["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                        "-shared", "-fPIC", "-pthread", str(HERE / "hold_sync.c"),
                        "-o", str(so)], check=True)
        env = os.environ.copy()
        env["LD_PRELOAD"] = str(so)
        subprocess.run([sys.executable, str(Path(__file__).resolve()), "--worker", temporary],
                       env=env, check=True, timeout=30)


if __name__ == "__main__":
    main()

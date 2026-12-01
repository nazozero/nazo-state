"""Real filesystem protocol tests. POSIX SIGKILL cuts and injected error returns."""
import errno
import json
import os
import pathlib
import signal
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor
from store import Store, KEEP


def require(test):
    if not test:
        raise AssertionError("protocol observation mismatch")


def put(db, keys, values, hook=lambda s: None):
    return db.transaction(keys, lambda old: (values, old), hook)


def read(db, keys):
    return put(db, keys, (KEEP,) * len(keys))


def fail_at(stage):
    def hook(where):
        if where == stage:
            raise OSError(errno.EIO, "injected phase error")
    return hook


def kill_at(stage):
    def hook(where):
        if where == stage:
            os.kill(os.getpid(), signal.SIGKILL)
    return hook


def kill_child(function):
    pid = os.fork()
    if pid == 0:
        try:
            function()
        finally:
            os._exit(2)  # target cut was not reached
    _, status = os.waitpid(pid, 0)
    require(os.WIFSIGNALED(status) and os.WTERMSIG(status) == signal.SIGKILL)


def crash_cut(folder, stage):
    initial = (b"v1", b"v1")
    final = (b"v2", None)
    db = Store(folder)
    put(db, (1, 2), initial)
    db.close()
    kill_child(lambda: put(Store(folder), (1, 2), final, kill_at(stage)))
    db = Store(folder)
    observed = read(db, (1, 2))
    require(observed in (initial, final))
    if stage in ("file-synced","created","written"):
        require(observed == initial)
    if stage in ("dir-synced","published"):
        require(observed == final)
    db.close()
    return "new" if observed == final else "old"


def gc_cut(folder, stage):
    db = Store(folder)
    put(db, (1, 2), (b"a", b"a"))
    for i in range(4):
        put(db, (1,), (bytes([i]),))
    put(db, (2,), (None,))
    db.close()
    kill_child(lambda: Store(folder).collect(kill_at(stage)))
    db = Store(folder)
    require(read(db,(1,2)) == (bytes([3]),None))
    db.collect()
    count = len(list(pathlib.Path(folder).glob("*.obj")))
    require(count == 2)
    db.close()
    return count


def independent(folder):
    db = Store(folder)
    waiting = threading.Event()
    release = threading.Event()

    def stalled(stage):
        if stage == "file-synced":
            waiting.set()
            require(release.wait(8))
            raise OSError(errno.EIO, "injected late failure")

    with ThreadPoolExecutor(2) as pool:
        a = pool.submit(put, db, (1,2), (b"A",b"AA"), stalled)
        try:
            require(waiting.wait(8))
            b = pool.submit(put, db, (3,4), (b"B",b"BB"))
            require(b.result(timeout=8) == (None,None))
            # Dependent write reads the already durable B and Keeps the observed key.
            require(db.transaction((3,5), lambda v: ((KEEP,v[0]),v[0])) == b"B")
        finally:
            release.set()
        try:
            a.result(timeout=8)
            raise AssertionError("A did not fail")
        except OSError as err:
            require(err.errno == errno.EIO)
    try:
        read(db, (3,))
        raise AssertionError("poisoned handle served a read")
    except OSError:
        pass
    db.close()
    db = Store(folder)
    require(read(db,(1,2,3,4,5)) == (None,None,b"B",b"BB",b"B"))
    db.close()


def cold_member(folder):
    db = Store(folder)
    big = bytes(1024 * 1024)
    put(db,(1,2),(big,b"cold"))
    for i in range(1,65):
        put(db,(1,), (bytes([i]),))
    db.collect()
    files = list(pathlib.Path(folder).glob("*.obj"))
    require(len(files)==2)
    pinned = sum(p.stat().st_size for p in files)
    require(pinned >= len(big))
    put(db,(2,), (None,))
    db.collect()
    files = list(pathlib.Path(folder).glob("*.obj"))
    after = sum(p.stat().st_size for p in files)
    require(len(files)==2 and after < 100)
    db.close()
    return {"logical_live_value_bytes_before":5,"retained_object_bytes_before":pinned,
            "retained_object_bytes_after_cold_key_delete":after}


def corrupt(folder):
    db = Store(folder)
    put(db,(1,2),(b"a",b"b"))
    put(db,(1,), (b"c",))
    name = db.state[2][2]
    db.close()
    path = pathlib.Path(folder) / name
    b = bytearray(path.read_bytes())
    b[-1] ^= 1
    path.write_bytes(b)
    try:
        Store(folder)
        raise AssertionError("corrupt installed object accepted")
    except ValueError as e:
        require("digest" in str(e))


def main():
    import sys
    root = sys.argv[1]
    result = {"process_kill":{}, "injected_error":{}, "gc_kill":{}}
    stages = ("created","written","file-synced","linked","temp-unlinked","dir-synced","published")
    for stage in stages:
        with tempfile.TemporaryDirectory(dir=root) as d:
            result["process_kill"][stage] = crash_cut(d, stage)
        with tempfile.TemporaryDirectory(dir=root) as d:
            db = Store(d)
            put(db, (1,), (b"baseline",))
            try:
                put(db, (1,2), (b"new",b"new"),fail_at(stage))
                raise AssertionError("injection missed")
            except OSError as e:
                require(e.errno == errno.EIO and db.failed)
            db.close()
            db = Store(d)
            state = read(db,(1,2))
            require(state in ((b"baseline",None),(b"new",b"new")))
            result["injected_error"][stage] = "new" if state[1] else "old"
            db.close()
    for stage in ("gc-unlinked","gc-dir-synced"):
        with tempfile.TemporaryDirectory(dir=root) as d:
            result["gc_kill"][stage] = gc_cut(d,stage)
    with tempfile.TemporaryDirectory(dir=root) as d:
        independent(d)
        result["independent_ACK_and_Keep_before_unrelated_EIO"] = True
    with tempfile.TemporaryDirectory(dir=root) as d:
        result["mixed_lifetime_object"] = cold_member(d)
    with tempfile.TemporaryDirectory(dir=root) as d:
        corrupt(d)
        result["damaged_committed_object_rejected"] = True
    print(json.dumps(result,indent=2,sort_keys=True))


if __name__ == "__main__":
    main()

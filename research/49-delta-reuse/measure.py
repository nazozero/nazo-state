"""Linux call/byte accounting for the 32-byte hot update and its deferred costs.

Run: python3 measure.py [--output evidence.json] [--workdir scratch-directory].
Dynamically linked libc wrappers count syncs and truncations. Linux thread I/O
accounting independently counts read/write syscalls and their returned bytes.
This is an accounting experiment on real files, not a timing benchmark.
"""
import argparse
import ctypes
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
from collections import Counter


# Small interposer for operations /proc/thread-self/io does not count. Calling
# RTLD_NEXT preserves libc behavior. Track directory descriptors explicitly.
PROBE = r"""
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdint.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
static _Thread_local uint64_t counts[8];
static _Thread_local int active;
void probe_begin(void) { memset(counts, 0, sizeof(counts)); active = 1; }
void probe_end(uint64_t *out) { active = 0; memcpy(out, counts, sizeof(counts)); }

#define SYNC_WRAPPER(fn, base)                             \
int fn(int fd) {                                           \
    static int (*real)(int);                               \
    if (!real) real = dlsym(RTLD_NEXT, #fn);               \
    int rc = real(fd);                                     \
    if (active) {                                          \
        int saved = errno;                                 \
        struct stat st;                                    \
        if (fstat(fd, &st) != 0) counts[7]++;              \
        else counts[base + !!S_ISDIR(st.st_mode)]++;       \
        if (rc != 0) counts[6]++;                          \
        errno = saved;                                     \
    }                                                      \
    return rc;                                             \
}
SYNC_WRAPPER(fsync, 0)
SYNC_WRAPPER(fdatasync, 2)

#define TRUNC_WRAPPER(fn, offset_type)                     \
int fn(int fd, offset_type size) {                         \
    static int (*real)(int, offset_type);                  \
    if (!real) real = dlsym(RTLD_NEXT, #fn);               \
    int rc = real(fd, size);                               \
    if (active) { counts[4]++; if (rc != 0) counts[5]++; } \
    return rc;                                             \
}
TRUNC_WRAPPER(ftruncate, off_t)
TRUNC_WRAPPER(ftruncate64, off64_t)
"""
NATIVE = ("fsync_file", "fsync_directory", "fdatasync_file", "fdatasync_directory",
          "ftruncate", "truncate_errors", "sync_errors", "unclassified_sync")
KERNEL = {"rchar": "read_bytes", "wchar": "write_bytes",
          "syscr": "read_calls", "syscw": "write_calls"}
RUNS = 8
GROUP = 16


class Meter:
    def __init__(self):
        self.lib = ctypes.CDLL(None)
        self.counts = (ctypes.c_uint64 * len(NATIVE))()
        self.lib.probe_begin.argtypes = []
        self.lib.probe_begin.restype = None
        self.lib.probe_end.argtypes = [ctypes.POINTER(ctypes.c_uint64)]
        self.lib.probe_end.restype = None
        self.io = os.open("/proc/thread-self/io", os.O_RDONLY)

    def snapshot(self):
        raw = os.pread(self.io, 4096, 0)
        return ({k: int(v) for k, v in (line.split(":") for line in raw.decode().splitlines())},
                len(raw))

    def measure(self, call):
        self.lib.probe_begin()
        before, probe_size = self.snapshot()
        try:
            result = call()
        finally:
            after, _ = self.snapshot()
            self.lib.probe_end(self.counts)
        delta = {name: after[k] - before[k] for k, name in KERNEL.items()}
        # snapshot reports counters as of just before *its own* read completes.
        delta["read_calls"] -= 1
        delta["read_bytes"] -= probe_size
        delta.update(zip(NATIVE, self.counts))
        if any(v < 0 for v in delta.values()) or any(delta[k] for k in NATIVE[-3:]):
            raise AssertionError(delta)
        return result, delta

    def check(self, scratch):
        # First establish that instrumentation itself is neutral and that the
        # loader chose the wrappers for all native operations we need to see.
        _, idle = self.measure(lambda: None)
        assert not any(idle.values()), idle
        fd = os.open(scratch / "probe", os.O_RDWR | os.O_CREAT, 0o600)
        directory = os.open(scratch, os.O_RDONLY | os.O_DIRECTORY)
        def exercise():
            assert os.pwrite(fd, b"abc", 0) == 3
            assert os.pread(fd, 3, 0) == b"abc"
            os.fdatasync(fd)
            os.fsync(fd)
            os.fsync(directory)
            os.ftruncate(fd, 0)
        try:
            _, got = self.measure(exercise)
            expected = dict(write_bytes=3, write_calls=1, read_bytes=3, read_calls=1,
                            fdatasync_file=1, fsync_file=1, fsync_directory=1, ftruncate=1)
            assert got == {k: expected.get(k, 0) for k in got}, got
            return got
        finally:
            os.close(fd)
            os.close(directory)
            (scratch / "probe").unlink()


def storage(path):
    files = sorted(p for p in path.rglob("*") if p.is_file())
    stats = [p.stat() for p in files]
    return {"file_lengths": {str(p.relative_to(path)): s.st_size for p, s in zip(files, stats)},
            "file_logical_bytes": sum(s.st_size for s in stats),
            "file_allocated_bytes": sum(s.st_blocks * 512 for s in stats),
            "directory_allocated_bytes": path.stat().st_blocks * 512}


def value(i):
    return i.to_bytes(8, "little") * 4


def workload(Store, meter, root, dense):
    path = root / ("dense" if dense else "sparse")
    phases = {}
    def phase(name, fn):
        result, counts = meter.measure(fn)
        phases.setdefault(name, Counter()).update(counts)
        return result

    store = phase("create", lambda: Store.create(path, lanes=3))
    cold = {k: bytes([k]) * 4096 for k in range(1, 64)} if dense else {}
    expected = {0: value(0), **cold}
    phase("seed", lambda: store.commit(0, expected.copy()))
    sizes = {"seed": storage(path)}
    high = {"file_logical_bytes": sizes["seed"]["file_logical_bytes"],
            "file_allocated_bytes": sizes["seed"]["file_allocated_bytes"]}
    def sample():
        snap = storage(path)
        for key in high:
            high[key] = max(high[key], snap[key])

    reclaimed = 0
    for run in range(RUNS):
        lane = 1 + run % 2
        def hot_run():
            for step in range(GROUP):
                i = 1 + run * GROUP + step
                store.commit(lane, {0: value(i)})
        phase("hot", hot_run)
        sample()
        if run:
            assert phase("hot_lane_reclaim", lambda: store.reclaim(3 - lane)) is True
            reclaimed += 1
    expected[0] = value(RUNS * GROUP)
    # Replaying the last maintenance hint after its lane was emptied is a no-op.
    assert phase("empty_lane_reclaim", lambda: store.reclaim(3 - lane)) is False
    assert not any(phases["empty_lane_reclaim"][k] for k in ("write_bytes", "ftruncate", *NATIVE[:4]))
    sizes["post_hot_and_reclaim"] = storage(path)
    phase("close", store.close)
    def verify():
        assert store.get(0) == expected[0]
        for k in range(1, 64):
            assert store.get(k) == cold.get(k)
        assert store.get(64) is None
    store = phase("strict_reopen", lambda: Store.open(path, lanes=3))
    phase("check_65_keys", verify)
    # Same query for the seeded transaction: any cold survivor blocks reuse.
    seed_freed = phase("seed_lane_reclaim", lambda: store.reclaim(0))
    assert seed_freed is (not dense), seed_freed
    phase("close", store.close)
    store = phase("reopen_after_seed_reclaim", lambda: Store.open(path, lanes=3))
    phase("recheck_65_keys", verify)
    phase("close", store.close)
    sizes["final"] = storage(path)
    for p in ("hot", "hot_lane_reclaim", "seed_lane_reclaim"):
        assert phases[p]["fsync_directory"] + phases[p]["fdatasync_directory"] == 0, (p, phases[p])
    assert phases["hot"]["fdatasync_file"] + phases["hot"]["fsync_file"] == RUNS * GROUP
    assert phases["hot"]["read_bytes"] == 0, phases["hot"]
    assert phases["hot_lane_reclaim"]["ftruncate"] == reclaimed
    assert phases["hot_lane_reclaim"]["fdatasync_file"] + phases["hot_lane_reclaim"]["fsync_file"] == reclaimed
    return {"hot_operations": RUNS * GROUP, "hot_commits_per_lane_before_switch": GROUP,
            "hot_written_bytes_per_operation": phases["hot"]["write_bytes"] / (RUNS * GROUP),
            "reclaimed_hot_lanes": reclaimed, "seed_lane_reclaimed": seed_freed,
            "phase_totals": phases, "sampled_file_high_water": high, "sizes": sizes}


def pinned_lanes(Store, meter, root):
    """A live row in every lane is sufficient to defeat whole-lane retirement."""
    path = root / "pinned"
    db = Store.create(path, lanes=3)
    for lane in range(3):
        db.commit(lane, {lane + 1: bytes([lane + 1]) * 32})
    initial = storage(path)
    checkpoints = []
    refused = 0
    operations = Counter()
    try:
        for turn in range(6):
            for step in range(GROUP):
                i = 1 + turn * GROUP + step
                _, stats = meter.measure(lambda: db.commit(i % 3, {0: value(i)}))
                operations.update(stats)
            for lane in range(3):
                outcome, stats = meter.measure(lambda: db.reclaim(lane))
                assert outcome is False
                assert not any(stats[k] for k in ("write_bytes", "ftruncate", *NATIVE[:4]))
                refused += 1
            checkpoints.append(storage(path)["file_logical_bytes"])
    finally:
        db.close()
    reopened, stats = meter.measure(lambda: Store.open(path, lanes=3))
    try:
        assert reopened.get(0) == value(6 * GROUP)
        for key in (1, 2, 3):
            assert reopened.get(key) == bytes([key]) * 32
    finally:
        reopened.close()
    increments = [b - a for a, b in zip([initial["file_logical_bytes"], *checkpoints], checkpoints)]
    assert all(n == GROUP * 64 for n in increments)
    return {"never_rewritten_keys": 3, "hot_operations": 6 * GROUP,
            "refused_reclaim_calls": refused, "initial_logical_bytes": initial["file_logical_bytes"],
            "logical_bytes_after_each_16_updates": checkpoints, "hot": operations, "strict_reopen": stats}


def child(root):
    from store import Store
    meter = Meter()
    control = meter.check(root)
    try:
        sparse = workload(Store, meter, root, False)
        dense = workload(Store, meter, root, True)
        pinned = pinned_lanes(Store, meter, root)
    finally:
        os.close(meter.io)
    assert sparse["phase_totals"]["hot"] == dense["phase_totals"]["hot"]
    for p in ("hot", "hot_lane_reclaim"):
        assert dense["phase_totals"][p]["write_bytes"] == sparse["phase_totals"][p]["write_bytes"]
    return {"platform": platform.platform(), "python": sys.version.split()[0],
            "mount_type": subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", str(root)], text=True).strip(),
            "filesystem": subprocess.check_output(["stat", "-f", "-c", "%T (%t)", str(root)], text=True).strip(),
            "method": "Linux per-thread rchar/wchar/syscr/syscw; scope-local LD_PRELOAD sync/truncate counts. "
                      "File allocation sampled via 512*st_blocks. No device byte or latency claim.",
            "instrumentation_control": control, "sparse": sparse, "dense": dense,
            "all_lanes_pinned": pinned}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--workdir", type=Path, help="existing directory on target mount")
    parser.add_argument("--child", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.child:
        print(json.dumps(child(args.child), indent=2, sort_keys=True))
        return
    with tempfile.TemporaryDirectory(dir=args.workdir) as tmp:
        root = Path(tmp).resolve()
        lib = root / "probe.so"
        subprocess.run(["cc", "-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-x", "c", "-",
                        "-o", str(lib), "-ldl"], input=PROBE, text=True, check=True)
        preload = str(lib) + (":" + os.environ["LD_PRELOAD"] if os.environ.get("LD_PRELOAD") else "")
        raw = subprocess.check_output([sys.executable, str(Path(__file__).resolve()), "--child", str(root)],
                                      env={**os.environ, "LD_PRELOAD": preload}, text=True)
    if args.output:
        args.output.write_text(raw)
    else:
        print(raw, end="")


if __name__ == "__main__":
    main()

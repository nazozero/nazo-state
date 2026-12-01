"""Real-file regressions. SIGKILL leaves the Linux page cache intact."""

from contextlib import contextmanager
import ctypes
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import unittest

from store import Corrupt, Store


OBSERVATIONS = {}


@contextmanager
def arm_fault(mode):
    shim = ctypes.CDLL(None)
    shim.reset_fault_count()
    os.environ["NAZO_TEST_FAULT"] = mode
    try:
        yield shim
    finally:
        del os.environ["NAZO_TEST_FAULT"]


def pause_for_kill():
    print("paused", flush=True)
    while True:
        signal.pause()


def crash_worker(path, operation, phase):
    db = Store.open(Path(path), lanes=3)
    if operation == "trim":
        prepare_dead_suffix(db)
    with arm_fault(phase):
        if operation == "commit":
            db.commit(0, {1: b"new-one", 2: b"new-two"})
        elif operation == "reclaim":
            if not db.reclaim(0):
                raise AssertionError("the obsolete lane was not reclaimed")
        elif operation == "trim":
            if not db.trim(0):
                raise AssertionError("the obsolete suffix was not trimmed")
        else:
            raise ValueError(operation)
    if phase == "after-return":
        pause_for_kill()
    raise AssertionError(f"missed phase {operation} {phase}")


def prepare_dead_suffix(db):
    db.mark(0)
    db.commit(0, {1: b"obsolete", 2: b"also obsolete"})
    db.commit(1, {1: b"replacement", 2: None})


class Faults(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "db"

    def lane(self, n):
        return self.path / f"lane-{n}"

    def image(self):
        return tuple(self.lane(i).read_bytes() for i in range(3))

    def assert_values(self, expected):
        db = Store.open(self.path, lanes=3)
        try:
            for key, value in expected.items():
                self.assertEqual(db.get(key), value, f"key {key}")
        finally:
            db.close()

    def kill_at(self, operation, phase):
        args = [sys.executable, str(Path(__file__).resolve()), "--crash-worker",
                str(self.path), operation, phase]
        with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
            try:
                ready, _, _ = select.select([child.stdout], [], [], 15)
                self.assertTrue(ready, f"timeout waiting for {operation} {phase}")
                marker = child.stdout.readline().strip()
                if marker != b"paused":
                    self.fail(f"child missed {phase}: {child.stderr.read().decode()}")
            finally:
                child.kill()
                child.wait(timeout=10)
            self.assertEqual(child.returncode, -signal.SIGKILL)

    def test_every_short_prefix_and_complete_corruption(self):
        db = Store.create(self.path, lanes=3)
        old = {1: b"old-one", 2: b"old-two"}
        new = {1: b"new-one", 2: b"new-two"}
        try:
            db.commit(0, old)
            base = self.lane(0).read_bytes()
            db.commit(0, new)
        finally:
            db.close()
        complete = self.lane(0).read_bytes()
        self.assertTrue(complete.startswith(base))
        tail = complete[len(base):]
        self.assertGreater(len(tail), 1)
        for keep in range(len(tail)):
            with self.subTest(bytes_of_transaction=keep):
                self.lane(0).write_bytes(base + tail[:keep])
                self.assert_values(old)
                self.assertEqual(self.lane(0).read_bytes(), base)
        self.lane(0).write_bytes(complete)
        self.assert_values(new)
        for i in range(len(tail)):
            for bit in range(8):
                damaged = bytearray(complete)
                damaged[len(base) + i] ^= 1 << bit
                with self.subTest(byte=i, bit=bit):
                    self.lane(0).write_bytes(damaged)
                    snapshot = self.image()
                    with self.assertRaises(Corrupt):
                        Store.open(self.path, lanes=3)
                    self.assertEqual(self.image(), snapshot)
        OBSERVATIONS["short_prefixes"] = len(tail)
        OBSERVATIONS["complete_single_bit_damage_cases"] = 8 * len(tail)

    def test_short_tail_elsewhere_is_preserved_on_corrupt_open(self):
        db = Store.create(self.path, lanes=3)
        try:
            db.commit(0, {1: b"unchanged"})
            db.commit(0, {2: b"unfinished"})
            db.commit(2, {3: b"corrupt me"})
        finally:
            db.close()
        self.lane(0).write_bytes(self.lane(0).read_bytes()[:-1])
        data = self.lane(2).read_bytes()
        self.lane(2).write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
        snapshot = self.image()
        for _ in range(2):
            with self.assertRaises(Corrupt):
                Store.open(self.path, lanes=3)
            self.assertEqual(self.image(), snapshot)

    def test_aliased_empty_lanes_cannot_be_opened(self):
        Store.create(self.path, lanes=3).close()
        self.lane(1).unlink()
        os.link(self.lane(0), self.lane(1))
        self.assertTrue(self.lane(0).samefile(self.lane(1)))
        before = self.image()
        with self.assertRaises(Corrupt):
            Store.open(self.path, lanes=3)
        self.assertEqual(self.image(), before)
        self.assertTrue(self.lane(0).samefile(self.lane(1)))

    def test_only_a_tie_at_the_final_maximum_rank_rejects(self):
        db = Store.create(self.path, lanes=3)
        try:
            db.commit(0, {1: b"first"})
            first = self.lane(0).read_bytes()
            db.commit(0, {1: b"winner"})
            winner = self.lane(0).read_bytes()[len(first):]
        finally:
            db.close()
        other = self.path.with_name("alternate")
        db = Store.create(other, lanes=3)
        try:
            db.commit(0, {1: b"different"})
            second = (other / "lane-0").read_bytes()
        finally:
            db.close()
        for lanes in [(first, second, winner), (winner, first, second)]:
            for i, raw in enumerate(lanes):
                self.lane(i).write_bytes(raw)
            self.assert_values({1: b"winner"})
        for lanes in [(first, second, b""), (b"", second, first), (first, b"", first)]:
            for i, raw in enumerate(lanes):
                self.lane(i).write_bytes(raw)
            with self.assertRaises(Corrupt):
                Store.open(self.path, lanes=3)
            self.assertEqual(self.image(), lanes)

    def test_short_write_then_eio_poisons_handle(self):
        db = Store.create(self.path, lanes=3)
        old = {1: b"old-one", 2: b"old-two"}
        try:
            db.commit(0, old)
            base = self.lane(0).read_bytes()
            with arm_fault("short-then-eio") as shim:
                with self.assertRaises(OSError):
                    db.commit(0, {1: b"new-one", 2: b"new-two"})
                self.assertEqual(shim.fault_count(), 2)
            self.assertEqual(len(self.lane(0).read_bytes()), len(base) + 5)
            self.assert_poisoned(db)
        finally:
            db.close()
        self.assert_values(old)
        self.assertEqual(self.lane(0).read_bytes(), base)

    def assert_poisoned(self, db):
        snapshot = self.image()
        with self.assertRaises((OSError, RuntimeError, ValueError, Corrupt)):
            db.commit(2, {99: b"must not be written"})
        self.assertEqual(self.image(), snapshot)

    def test_sync_eio_complete_visible_record_recovers_together(self):
        db = Store.create(self.path, lanes=3)
        try:
            db.commit(0, {1: b"old-one", 2: b"old-two"})
            with arm_fault("sync-eio") as shim:
                with self.assertRaises(OSError):
                    db.commit(0, {1: b"new-one", 2: b"new-two"})
                self.assertEqual(shim.fault_count(), 1)
            self.assert_poisoned(db)
        finally:
            db.close()
        # The write completed and no OS crash occurred. open must reseal before use.
        self.assert_values({1: b"new-one", 2: b"new-two", 99: None})

    def test_failed_reset_barrier_needs_reopen_and_empty_lane_seal(self):
        db = Store.create(self.path, lanes=3)
        try:
            db.commit(0, {1: b"older"})
            db.commit(1, {1: b"newer"})
            db.commit(2, {2: b"cold"})
            with arm_fault("empty-sync-eio") as shim:
                with self.assertRaises(OSError):
                    db.reclaim(0)
                self.assertEqual(shim.fault_count(), 1)
            self.assertEqual(self.lane(0).stat().st_size, 0)
            self.assert_poisoned(db)
        finally:
            db.close()
        # Only lane 0 is empty, so this also checks the particular barrier used
        # on reopen even when its visible EOF already equals the repaired EOF.
        with arm_fault("empty-sync-eio") as shim:
            with self.assertRaises(OSError):
                Store.open(self.path, lanes=3)
            self.assertEqual(shim.fault_count(), 1)
        db = Store.open(self.path, lanes=3)
        try:
            db.commit(0, {3: b"reused"})
        finally:
            db.close()
        self.assert_values({1: b"newer", 2: b"cold", 3: b"reused"})

    def test_sigkill_around_commit(self):
        phases = ("before-sync", "after-sync", "after-return")
        for phase in phases:
            with self.subTest(phase=phase):
                parent = self.path
                self.path = parent.with_name(phase)
                try:
                    db = Store.create(self.path, lanes=3)
                    try:
                        db.commit(0, {1: b"old-one", 2: b"old-two"})
                    finally:
                        db.close()
                    self.kill_at("commit", phase)
                    self.assert_values({1: b"new-one", 2: b"new-two"})
                    self.assert_values({1: b"new-one", 2: b"new-two"})
                finally:
                    self.path = parent

    def test_sigkill_reclaim_then_immediately_reclaim_and_reopen(self):
        expected = {1: b"replacement", 2: None, 3: b"cold"}
        for phase in ("before-sync", "after-sync", "after-return"):
            with self.subTest(phase=phase):
                parent = self.path
                self.path = parent.with_name(phase)
                try:
                    db = Store.create(self.path, lanes=3)
                    try:
                        db.commit(0, {1: b"old", 2: b"delete"})
                        db.commit(2, {3: b"cold"})
                        db.commit(1, {1: b"replacement", 2: None})
                    finally:
                        db.close()
                    self.kill_at("reclaim", phase)
                    db = Store.open(self.path, lanes=3)
                    try:
                        for key, value in expected.items():
                            self.assertEqual(db.get(key), value)
                        db.reclaim(0)
                    finally:
                        db.close()
                    self.assert_values(expected)
                finally:
                    self.path = parent

    def test_nonempty_trim_eio_and_sigkill_preserve_cold_prefix(self):
        expected = {1: b"replacement", 2: None, 3: b"cold", 4: b"after reopen"}
        for phase in ("sync-eio", "before-sync", "after-sync", "after-return"):
            with self.subTest(phase=phase):
                parent = self.path
                self.path = parent.with_name(phase)
                try:
                    db = Store.create(self.path, lanes=3)
                    try:
                        db.commit(0, {2: b"would revive", 3: b"cold"})
                        prefix = self.lane(0).read_bytes()
                        if phase == "sync-eio":
                            prepare_dead_suffix(db)
                            with arm_fault(phase) as shim:
                                with self.assertRaises(OSError):
                                    db.trim(0)
                                self.assertEqual(shim.fault_count(), 1)
                            self.assert_poisoned(db)
                    finally:
                        db.close()
                    if phase != "sync-eio":
                        self.kill_at("trim", phase)
                    self.assertEqual(self.lane(0).read_bytes(), prefix)
                    db = Store.open(self.path, lanes=3)
                    try:
                        self.assertFalse(db.trim(0))  # in-memory mark died
                        self.assertFalse(db.reclaim(0))  # live cold prefix
                        self.assertEqual(db.get(2), None)
                        db.commit(0, {4: b"after reopen"})
                    finally:
                        db.close()
                    self.assert_values(expected)
                finally:
                    self.path = parent


if __name__ == "__main__":
    if sys.argv[1:2] == ["--crash-worker"]:
        crash_worker(*sys.argv[2:])
    elif "--preloaded" not in sys.argv:
        here = Path(__file__).resolve()
        with tempfile.TemporaryDirectory() as tmp:
            shim = str(Path(tmp) / "fault_shim.so")
            subprocess.run(["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                            "-shared", "-fPIC", str(here.with_name("fault_shim.c")),
                            "-o", shim], check=True)
            env = dict(os.environ)
            env.pop("NAZO_TEST_FAULT", None)
            env["LD_PRELOAD"] = " ".join(filter(None, [shim, env.get("LD_PRELOAD")]))
            args = [sys.executable, str(here), "--preloaded", *sys.argv[1:]]
            sys.exit(subprocess.run(args, env=env).returncode)
    else:
        sys.argv.remove("--preloaded")
        result = unittest.main(verbosity=2, exit=False).result
        if result.wasSuccessful():
            OBSERVATIONS.update({
                "passed_test_methods": result.testsRun,
                "sigkill_points": {"commit": ["before-sync", "after-sync", "after-return"],
                                   "reclaim": ["before-sync", "after-sync", "after-return"],
                                   "trim": ["before-sync", "after-sync", "after-return"]},
                "damaged_later_lane_preserves_short_earlier_lane": True,
                "shared_inode_empty_lanes_rejected_before_mutation": True,
                "historical_tie_below_winner_accepted_layouts": 2,
                "maximum_rank_tie_rejected_layouts": 3,
                "injected_write": "5 bytes reached the kernel; next write returned EIO",
                "injected_fdatasync_eio": ["commit", "reclaim after truncate", "open empty lane",
                                           "trim after nonempty truncate"],
                "scope": "Linux process death, intact page cache, mutated files, intercepted libc calls; no power loss",
            })
            print(json.dumps(OBSERVATIONS, sort_keys=True))
        sys.exit(0 if result.wasSuccessful() else 1)

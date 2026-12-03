import multiprocessing as mp
import os
from pathlib import Path
import signal
import tempfile
import unittest

import shard_log as log
from shard_log import publisher


def child(root, stage, conn):
    def stop(at):
        if at == stage:
            conn.send(at)
            signal.pause()
    log.commit(root, stop)


@unittest.skipUnless(os.name == "posix" and hasattr(os, "fdatasync"), "Linux required")
class ShardLogTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name) / "db"
        publisher.create(self.root)
        self.assertEqual(log.recover(self.root), (100, 0))

    def tearDown(self):
        self.tmp.cleanup()

    def test_fixed_transfer_dependency_and_ack(self):
        self.assertEqual(log.commit(self.root), 1)
        self.assertEqual(log.recover(self.root), (85, 15))
        m = publisher.Store(self.root).inspect()
        self.assertEqual(len(m["files"]), 2)

    def test_process_kill_at_real_write_sync_and_publish(self):
        for stage in ("shard0_written", "shard0_synced", "shard1_written", "shard1_synced", "after_data_sync", "before_rename", "after_rename", "after_dir_sync"):
            root = self.root.parent / stage
            publisher.create(root)
            self.assertEqual(log.commit(root), 1)
            before = publisher.Store(root).inspect()["generation"]
            parent, child_conn = mp.Pipe(duplex=False)
            p = mp.Process(target=child, args=(root, stage, child_conn))
            p.start()
            child_conn.close()
            self.assertTrue(parent.poll(20), stage)
            self.assertEqual(parent.recv(), stage)
            os.kill(p.pid, signal.SIGKILL)
            p.join(10)
            self.assertEqual(p.exitcode, -signal.SIGKILL)
            observed = publisher.Store(root).inspect()["generation"]
            self.assertEqual(observed, before + (stage in ("after_rename", "after_dir_sync")))
            self.assertEqual(log.recover(root), (50, 50) if observed == 2 else (85, 15))
            parent.close()

    def test_old_generation_file_replacement_rejected(self):
        log.commit(self.root)
        old = publisher.Store(self.root).inspect()
        log.commit(self.root)
        current = publisher.Store(self.root).inspect()
        target = self.root / current["files"][0]["name"]
        target.write_bytes((self.root / old["files"][0]["name"]).read_bytes())
        with self.assertRaises(publisher.InvalidStore):
            log.recover(self.root)

    def test_crc_or_missing_participant_rejected(self):
        log.commit(self.root)
        m = publisher.Store(self.root).inspect()
        target = self.root / m["files"][0]["name"]
        original = target.read_bytes()
        changed = bytearray(original)
        changed[-1] ^= 1
        # Deliberately recompute outer witness so the inner CRC is exercised.
        import hashlib
        target.write_bytes(changed)
        m["files"][0]["sha256"] = hashlib.sha256(changed).hexdigest()
        (self.root / "manifest.json").write_bytes(publisher.manifest_bytes(m["generation"], m["files"]))
        with self.assertRaisesRegex(ValueError, "CRC mismatch"):
            log.recover(self.root)
        # A valid re-sealed manifest cannot substitute for the mandatory second shard.
        target.write_bytes(original)
        m["files"].pop()
        m["files"][0]["sha256"] = hashlib.sha256(original).hexdigest()
        (self.root / "manifest.json").write_bytes(publisher.manifest_bytes(m["generation"], m["files"]))
        with self.assertRaisesRegex(ValueError, "expected two shard files"):
            log.recover(self.root)

if __name__ == "__main__":
    unittest.main()

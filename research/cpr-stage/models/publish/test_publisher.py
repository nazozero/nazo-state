import hashlib
import json
import multiprocessing as mp
import os
from pathlib import Path
import signal
import tempfile
import unittest
from unittest.mock import patch

from publisher import InvalidStore, Store, create, manifest_bytes, MANIFEST_HEADER


def child_publish(root, src, stage, conn):
    def hook(at):
        if at == stage:
            conn.send(at)
            signal.pause()  # parent sends SIGKILL; no cleanup or graceful exit
    Store(root).publish([src], hook)


@unittest.skipUnless(os.name == "posix" and hasattr(os, "O_DIRECTORY"), "Linux file semantics required")
class PublicationTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        self.root = self.base / "db"
        self.src = self.base / "source"
        self.src.write_bytes(b"first" * 1000)
        self.store = create(self.root)

    def tearDown(self):
        self.tmp.cleanup()

    def test_create_existing_missing_manifest_rejected(self):
        with self.assertRaises(FileExistsError):
            create(self.root)
        (self.root / "manifest.json").unlink()
        with self.assertRaises(InvalidStore):
            Store(self.root)

    def test_multifile_and_previous_files_retained(self):
        second = self.base / "second"
        second.write_bytes(b"abc" * 2000)
        self.assertEqual(self.store.publish([self.src, second]), 1)
        old = self.store.inspect()
        self.src.write_bytes(b"new" * 4000)
        self.assertEqual(self.store.publish([self.src]), 2)
        now = Store(self.root).inspect()
        self.assertEqual(now["generation"], 2)
        self.assertEqual([i["length"] for i in old["files"]], [5000, 6000])
        for item in old["files"]:
            self.assertTrue((self.root / item["name"]).exists())
        # This prototype intentionally has no garbage collector, even after confirmation.
        for _ in range(4):
            self.store.publish([self.src])
        self.assertEqual(len(list(self.root.glob("g*.dat"))), 7)

    def test_checksum_missing_generation_and_no_fallback(self):
        self.store.publish([self.src])
        old = self.store.inspect()
        self.src.write_bytes(b"new bytes")
        self.store.publish([self.src])
        current = self.store.inspect()
        path = self.root / current["files"][0]["name"]
        original = path.read_bytes()
        path.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
        with self.assertRaises(InvalidStore):
            Store(self.root)  # old generation exists; no fallback
        path.write_bytes(original)
        oldbytes = (self.root / old["files"][0]["name"]).read_bytes()
        path.write_bytes(oldbytes)
        # Even if the manifest carries the old file's digest and length, header is generation 1.
        current["files"][0]["length"] = len(oldbytes) - 16
        current["files"][0]["sha256"] = hashlib.sha256(oldbytes).hexdigest()
        (self.root / "manifest.json").write_bytes(manifest_bytes(current["generation"], current["files"]))
        with self.assertRaises(InvalidStore):
            Store(self.root)
        path.unlink()
        with self.assertRaises(InvalidStore):
            Store(self.root)

    def test_manifest_integrity_rejects_valid_json_missing_file(self):
        second = self.base / "second"
        second.write_bytes(b"second")
        self.store.publish([self.src, second])
        path = self.root / "manifest.json"
        original = path.read_bytes()
        document = json.loads(original[MANIFEST_HEADER.size:])
        document["files"].pop()
        payload = json.dumps(document, sort_keys=True, separators=(",", ":")).encode() + b"\n"
        # Valid JSON and intact remaining file: the original witness must reject this.
        path.write_bytes(original[:MANIFEST_HEADER.size] + payload)
        with self.assertRaises(InvalidStore):
            Store(self.root)
        # Even a forged matching length cannot conceal the changed payload from the digest.
        header = MANIFEST_HEADER.unpack(original[:MANIFEST_HEADER.size])
        path.write_bytes(MANIFEST_HEADER.pack(header[0], len(payload), header[2]) + payload)
        with self.assertRaises(InvalidStore):
            Store(self.root)
        for damaged in (original[:-1], original + b"x", original[:8] + bytes([original[8] ^ 1]) + original[9:], original[:16] + bytes([original[16] ^ 1]) + original[17:]):
            path.write_bytes(damaged)
            with self.assertRaises(InvalidStore):
                Store(self.root)
        path.write_bytes(original)
        self.assertEqual(len(Store(self.root).inspect()["files"]), 2)

    def test_failed_write_never_reports_success_and_after_rename_unknown(self):
        self.store.publish([self.src])
        with self.assertRaises(FileNotFoundError):
            self.store.publish([self.base / "missing-source"])
        self.assertEqual(Store(self.root).inspect()["generation"], 1)
        with patch("publisher.os.fsync", side_effect=OSError("injected fsync failure")):
            with self.assertRaises(OSError):
                self.store.publish([self.src])
        self.assertEqual(Store(self.root).inspect()["generation"], 1)
        def fail_before(stage):
            if stage == "before_rename":
                raise OSError("injected")
        with self.assertRaises(OSError):
            self.store.publish([self.src], fail_before)
        self.assertEqual(Store(self.root).inspect()["generation"], 1)
        def fail_after(stage):
            if stage == "after_rename":
                raise OSError("injected")
        with self.assertRaises(OSError):
            self.store.publish([self.src], fail_after)
        # Visibility is new but no caller acknowledgement or directory sync occurred.
        self.assertEqual(Store(self.root).inspect()["generation"], 2)

    def test_sigkill_at_each_publication_phase(self):
        self.store.publish([self.src])
        for stage, expected in [("after_data_sync", 1), ("before_rename", 1), ("after_rename", 2), ("after_dir_sync", 3)]:
            # Generation advances only after successful manifest rename in earlier iterations.
            if stage == "after_dir_sync":
                expected = 3
            parent, child = mp.Pipe(duplex=False)
            p = mp.Process(target=child_publish, args=(self.root, self.src, stage, child))
            p.start()
            child.close()
            self.assertTrue(parent.poll(30), f"timeout at {stage}")
            self.assertEqual(parent.recv(), stage)
            os.kill(p.pid, signal.SIGKILL)
            p.join(10)
            self.assertEqual(p.exitcode, -signal.SIGKILL)
            self.assertEqual(Store(self.root).inspect()["generation"], expected)
            parent.close()

if __name__ == "__main__":
    unittest.main()

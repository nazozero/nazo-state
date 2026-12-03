"""Reproduce the original valid-JSON shard omission against the frozen source."""
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest

import publisher_original as old

ORIGINAL_SHA256 = "0617c7f744293b7537e83cef51a45d6ea60c41b67c28508cd55b335551db6d5b"


@unittest.skipUnless(os.name == "posix" and hasattr(os, "O_DIRECTORY"), "Linux file semantics required")
class OriginalManifestOmission(unittest.TestCase):
    def test_valid_json_omission_silently_recovers_one_shard(self):
        source = Path(old.__file__).read_bytes()
        self.assertEqual(hashlib.sha256(source).hexdigest(), ORIGINAL_SHA256)
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            a, b = base / "a", base / "b"
            a.write_bytes(b"shard A")
            b.write_bytes(b"shard B")
            store = old.create(base / "db")
            store.publish([a, b])
            manifest = base / "db" / "manifest.json"
            document = json.loads(manifest.read_bytes())
            self.assertEqual(len(document["files"]), 2)
            document["files"].pop()
            manifest.write_text(json.dumps(document), encoding="utf-8")
            self.assertEqual(len(old.Store(base / "db").inspect()["files"]), 1)

if __name__ == "__main__":
    unittest.main()

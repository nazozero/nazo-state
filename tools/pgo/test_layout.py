"""Exercise the optional linker training without a compiler or server."""
from pathlib import Path
import subprocess
import unittest
from unittest.mock import Mock, patch

import release
import train


class LayoutTests(unittest.TestCase):
    def build(self, failure):
        with (patch.object(release.platform, "libc_ver", return_value=("glibc", "2.36")),
              patch.object(release.subprocess, "run"),
              patch.object(release, "train"),
              patch.object(release, "train_layout", side_effect=failure)):
            return release.build(Path("mock"), "host", False)

    def test_layout_timeouts_use_compiled_binary(self):
        for error in (train.StartupTimeout(), subprocess.TimeoutExpired("training", 15)):
            with self.subTest(error=error):
                self.assertEqual(self.build(error), Path("mock/use/host/release") / release.BIN)

    def test_semantic_errors_stop_release(self):
        for error in (RuntimeError("No PONG"), ValueError("invalid bulk length"),
                      ConnectionResetError(), BrokenPipeError(), TimeoutError()):
            with self.subTest(error=error), self.assertRaises(type(error)):
                self.build(error)

    def test_linker_verification_failure_uses_compiled_binary(self):
        with patch.object(release, "relink", side_effect=ValueError("invalid order")) as link:
            self.assertEqual(self.build(None), Path("mock/use/host/release") / release.BIN)
            link.assert_called_once()

    def test_all_writers_submit_before_drain(self):
        events = []

        def run(binary, out, workload, phase):
            if phase == "point":
                return
            events.clear()
            workload(Mock())
            self.assertEqual(events, (["send"] * 4 + ["read"] * 4) * 24)

        with (patch.object(train, "run", run),
              patch.object(train, "Connection"),
              patch.object(train, "send_batch", side_effect=lambda *_: events.append("send")),
              patch.object(train, "drain_batch", side_effect=lambda *_: events.append("read"))):
            train.train_layout(None, None)


if __name__ == "__main__":
    unittest.main()

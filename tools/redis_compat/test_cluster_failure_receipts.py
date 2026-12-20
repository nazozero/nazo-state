"""Retain Cluster failure evidence without weakening the original wait."""
from contextlib import ExitStack, redirect_stderr
import io
import json
from pathlib import Path
import sys
import tempfile
import traceback
import unittest
from unittest.mock import patch

import cluster
from replica import process
from topology import wait_for


class ClusterFailureReceipts(unittest.TestCase):
    def test_real_timeout_survives_independent_node_and_log_read_failures(self):
        calls = []

        def observation(port, *command):
            calls.append((port, command))
            if (port, command) == (4, ("ROLE",)):
                raise ConnectionRefusedError("replica unavailable")
            return ["$", f"node {port} {' '.join(command)}".encode().hex()]

        output = io.StringIO()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            log = root / "node-2-generation-1.log"
            log.write_bytes(b"discarded prefix" + b"x" * 65536 + b"redis vote retained\xff")
            (root / "node-3-generation-0.log").mkdir()
            with patch.object(cluster, "request", side_effect=observation), redirect_stderr(output):
                try:
                    with cluster.reverse_failover_receipt(root, [1, 2, 3, 4], 3, 4):
                        # Exercise topology's actual failure type and message;
                        # production's original wait still has its 15-second limit.
                        wait_for(lambda: False, 0)
                except TimeoutError as error:
                    original = error
                    saved_traceback = traceback.format_exc()
                else:
                    self.fail("the original wait unexpectedly succeeded")
        record = json.loads(output.getvalue())
        self.assertEqual(record["event"], "cluster-failover-exception")
        self.assertEqual(record["stage"], "reverse manual failover role convergence")
        self.assertEqual(record["exception_type"], type(original).__name__)
        self.assertEqual(record["message"], "local topology did not reach expected state")
        self.assertIn("topology.py", record["traceback"])
        self.assertIn("topology.py", saved_traceback)
        self.assertEqual(calls, [
            (4, ("ROLE",)), (4, ("INFO", "REPLICATION")),
            (3, ("ROLE",)), (3, ("INFO", "REPLICATION")),
            *[(port, command) for port in (1, 2, 3, 4)
              for command in (("CLUSTER", "INFO"), ("CLUSTER", "NODES"))],
        ])
        self.assertEqual(len(record["observations"]), 12)
        self.assertEqual(record["observations"][0]["exception_type"], "ConnectionRefusedError")
        self.assertIn("value", record["observations"][-1])
        logs = {entry["name"]: entry for entry in record["logs"]["value"]}
        self.assertNotIn("discarded prefix", logs["node-2-generation-1.log"]["value"])
        self.assertTrue(logs["node-2-generation-1.log"]["value"].endswith("redis vote retained\ufffd"))
        # Windows rejects opening a directory as a file with EACCES, Unix with EISDIR.
        expected = PermissionError if sys.platform == "win32" else IsADirectoryError
        self.assertEqual(logs["node-3-generation-0.log"]["exception_type"], expected.__name__)

    def test_failed_receipt_write_preserves_exception_identity(self):
        original = RuntimeError("original role check failed")

        class Unavailable(io.StringIO):
            def write(self, text):
                raise OSError("receipt destination unavailable")

        with tempfile.TemporaryDirectory() as directory, \
                patch.object(cluster, "request", side_effect=OSError("node unavailable")), \
                redirect_stderr(Unavailable()):
            with self.assertRaises(RuntimeError) as raised:
                with cluster.reverse_failover_receipt(Path(directory), [1, 2, 3, 4], 3, 4):
                    raise original
        self.assertIs(raised.exception, original)

    def test_topology_readiness_has_a_distinct_failure_stage(self):
        output = io.StringIO()
        original = TimeoutError("readiness still missing")
        with tempfile.TemporaryDirectory() as directory, \
                patch.object(cluster, "request", return_value=["+", "OK"]), \
                redirect_stderr(output):
            with self.assertRaises(TimeoutError) as raised:
                with cluster.reverse_failover_receipt(
                        Path(directory), [1, 2, 3, 4], 3, 4,
                        stage="Redis replica topology readiness"):
                    raise original
        self.assertIs(raised.exception, original)
        record = json.loads(output.getvalue())
        self.assertEqual(record["stage"], "Redis replica topology readiness")
        self.assertEqual(record["message"], str(original))
        self.assertEqual(len(record["observations"]), 12)

    def test_success_performs_no_diagnostic_reads_or_output(self):
        output = io.StringIO()
        with patch.object(cluster, "request") as request, redirect_stderr(output):
            with cluster.reverse_failover_receipt(Path("unused"), [1, 2, 3, 4], 3, 4):
                wait_for(lambda: True, 15)
        request.assert_not_called()
        self.assertEqual(output.getvalue(), "")

    def test_node_and_generation_logs_remain_separate(self):
        with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
            root = Path(directory)
            for name, message in (("node-2-generation-0.log", "old master"),
                                  ("node-2-generation-1.log", "returned master"),
                                  ("node-3-generation-0.log", "replica")):
                child = process(stack, [sys.executable, "-c", f"print({message!r}, flush=True)"],
                                root, log_name=name)
                self.assertEqual(child.wait(timeout=3), 0)
                self.assertEqual((root / name).read_text(), message + "\n")
            child = process(stack, [sys.executable, "-c", "print('original default', flush=True)"], root)
            self.assertEqual(child.wait(timeout=3), 0)
            self.assertEqual((root / (Path(sys.executable).name + ".log")).read_text(),
                             "original default\n")
            self.assertEqual((root / "node-2-generation-0.log").read_text(), "old master\n")


if __name__ == "__main__":
    unittest.main()

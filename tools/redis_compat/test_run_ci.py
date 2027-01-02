"""Offline CI contracts. Never start the database or a reference service."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from run_ci import Suite, main, run, run_all, suites


class ServiceChecks(unittest.TestCase):
    def test_selection_preserves_plan_order_and_checks_only_required_inputs(self):
        with TemporaryDirectory() as tmp, patch("run_ci.run_all") as execute:
            argv = ["run_ci.py", "native", "--output", tmp, "--only", "dependencies", "--only", "unit"]
            with patch.object(sys, "argv", argv):
                main()
            plan, = execute.call_args.args
            self.assertEqual([suite.name for suite in plan], ["unit", "dependencies"])
            for name, message in (("unknown", "unknown checks"), ("cluster-asm-boundary", "--nazo-server")):
                with patch.object(sys, "argv", [*argv, name]), redirect_stderr(StringIO()) as log:
                    with self.assertRaises(SystemExit):
                        main()
                    self.assertIn(message, log.getvalue())
            execute.assert_called_once()

    def test_groups_keep_distinct_reports_and_native_has_no_reference(self):
        names, reports = set(), set()
        for group in ("native", "clients", "differential"):
            args = SimpleNamespace(group=group, output=Path("receipts"), nazo_server="nazo", redis_server="redis",
                                   redis_cli="cli", redis_source="source", modules="mods")
            for suite in suites(args):
                self.assertNotIn(suite.name, names)
                names.add(suite.name)
                if group == "native":
                    self.assertTrue({"redis", "cli", "source", "mods"}.isdisjoint(suite.command))
                for path in (*suite.reports, suite.stdout, suite.stderr):
                    if path:
                        self.assertNotIn(path, reports)
                        reports.add(path)
        self.assertTrue({"unit", "dependencies", "command-cases", "clients", "cluster", "matrix",
                         "search-catalog-timeout-reference", "search-catalog-timeout-memory",
                         "search-catalog-timeout-sync"} <= names)

    @patch.dict("os.environ", PYTHONOPTIMIZE="1")
    def test_inherited_optimization_cannot_disable_child_assertions(self):
        probe = "try:\n    assert False\nexcept AssertionError:\n    raise SystemExit(7)"
        with self.assertRaises(subprocess.CalledProcessError) as exit:
            run(Suite("assertions", [sys.executable, "-B", "-c", probe]))
        self.assertEqual(exit.exception.returncode, 7)

    def test_one_failure_does_not_suppress_later_checks(self):
        checks = [Suite("first", []), Suite("second", []), Suite("last", [])]
        errors = [subprocess.CalledProcessError(7, "first"), None, ValueError("missing receipt")]
        with patch("run_ci.run", side_effect=errors) as execute, redirect_stdout(StringIO()), redirect_stderr(StringIO()):
            with self.assertRaisesRegex(SystemExit, "first, last"):
                run_all(checks)
            self.assertEqual([call.args[0] for call in execute.call_args_list], checks)
        with patch("run_ci.run", side_effect=KeyboardInterrupt) as execute, redirect_stdout(StringIO()):
            with self.assertRaises(KeyboardInterrupt):
                run_all(checks)
            execute.assert_called_once_with(checks[0])

    def test_missing_empty_malformed_or_stale_receipts_cannot_pass(self):
        with TemporaryDirectory() as tmp:
            report = Path(tmp, "rows.jsonl")
            cmd = [sys.executable, "-c", "pass"]
            with self.assertRaises(FileNotFoundError):
                run(Suite("missing", cmd, (report,)))
            report.write_text("{}\n")
            with self.assertRaisesRegex(ValueError, "unchanged"):
                run(Suite("stale", cmd, (report,)))
            for text in ("", "{}\ntruncated\n"):
                report.unlink()
                write = [sys.executable, "-c", f"from pathlib import Path; Path({str(report)!r}).write_text({text!r})"]
                with self.assertRaises(ValueError):
                    run(Suite("bad", write, (report,)))

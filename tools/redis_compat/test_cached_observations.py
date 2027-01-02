"""Exercise the cache consumers without starting clusters or refreshing Redis."""
from contextlib import nullcontext, redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import diagnostics_families as diagnostics
import search_cluster_catalog as catalog
import search_cluster_query as query


class CachedObservations(unittest.TestCase):
    def compare(self, module, reference, rows, *options):
        with TemporaryDirectory() as tmp:
            cache = Path(tmp) / "cache.json"
            output = Path(tmp) / "observed.jsonl"
            cache.write_text(json.dumps(reference))
            candidate = "--candidate" if module is diagnostics else "--nazo-server"
            args = ["test", "--redis-server", "redis", "--modules", "mods", candidate, "nazo",
                    "--reference-cache", str(cache), "--output", str(output), *options]
            with patch("sys.argv", args), redirect_stdout(StringIO()), self.assertRaises(SystemExit) as exit:
                if module is diagnostics:
                    with patch.object(module, "server", return_value=nullcontext(1)), \
                            patch.object(module, "observe", side_effect=lambda port, protocol: rows(protocol)):
                        module.main()
                else:
                    with patch.object(module, "exercise", side_effect=lambda *args: rows(args[-1])):
                        module.main()
            self.assertEqual(exit.exception.code, 0)
            return [json.loads(line) for line in output.read_text().splitlines()]

    def test_each_protocol_needs_every_query_once_with_the_original_command(self):
        def rows(protocol):
            return [dict(case=label, node=0, protocol=protocol, command=["GET", label], value=None)
                    for label in ("first", "second")]

        reference = rows(2) + rows(3)
        for name, mutate in (
            ("missing last", lambda r: r[:-1]),
            ("duplicate replaces last", lambda r: r[:1] * 2),
            ("empty", lambda r: []),
            ("wrong command", lambda r: [r[0], dict(r[1], command=["GET", "other"])]),
        ):
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.compare(query, [reference] * 2, lambda p: rows(p) if p == 2 else mutate(rows(p)))
        self.assertEqual(len(self.compare(query, [reference] * 2, rows)), 12)

    def test_reopen_is_separate_from_live_and_only_for_durable_catalogs(self):
        def live(protocol):
            return [dict(case="retained native query", node=node, protocol=protocol,
                         phase="live", command=["FT.SEARCH", "idx", "*"], value=[])
                    for node in range(3)]

        def durable(protocol):
            return live(protocol) + [dict(row, phase="reopen") for row in live(protocol)]

        reference = live(2) + live(3)
        for mode in ("write", "sync"):
            with self.assertRaises(ValueError):
                self.compare(catalog, reference, lambda p: durable(p)[:-1], "--modes", mode)
            self.assertEqual(len(self.compare(catalog, reference, durable, "--modes", mode)), 12)
        with self.assertRaises(ValueError):
            self.compare(catalog, reference, durable, "--modes", "memory")
        self.assertEqual(len(self.compare(catalog, reference, live, "--modes", "memory")), 6)

    def test_diagnostics_require_current_cases_but_allow_older_cache_entries(self):
        def rows(protocol):
            return [dict(case=case, protocol=protocol, counts={}, responses=[dict(command=c) for c in commands])
                    for case, _, commands, _ in diagnostics.CASES]

        reference = rows(2) + rows(3) + [dict(case="retired", protocol=2)]
        with self.assertRaises(ValueError):
            self.compare(diagnostics, reference, lambda p: rows(p)[:-1])
        result = self.compare(diagnostics, reference, rows)
        self.assertEqual(result[-1]["checks"], len(diagnostics.CASES) * 2)

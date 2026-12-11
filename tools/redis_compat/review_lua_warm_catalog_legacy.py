#!/usr/bin/env python3
"""Reanalyze the frozen prior catalog study from its ZIP without running an ELF."""

import argparse
from datetime import datetime, timezone
import hashlib
import importlib.util
import io
import json
from pathlib import Path
from types import SimpleNamespace
import zipfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--previous-summary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    analyzer_path = Path(__file__).with_name("lua_research_analyze.py")
    digest = lambda data: hashlib.sha256(data).hexdigest()
    archive_sha = digest(args.archive.read_bytes())
    if archive_sha != "2cb519eb86a9c3755734377e09b71ca498aa51f69ba7e90166a3b4b7871091a9":
        raise ValueError("not the frozen original 384-cell metadata artifact")
    previous = json.loads(args.previous_summary.read_text())
    if previous["analyzer_sha256"] != "46726540d0535a0135e73519303e4aa4aa338092b2b093db70593267d9603696":
        raise ValueError("expected the independently reanalyzed whole-panel-integrity baseline")
    spec = importlib.util.spec_from_file_location("warm_catalog_analyzer_review", analyzer_path)
    analyzer = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(analyzer)
    with zipfile.ZipFile(args.archive) as archive:
        names = set(archive.namelist())

        class ZipPath:
            def __init__(self, member):
                self.member = member.removeprefix("zip://metadata/").rstrip("/")
            def __truediv__(self, child):
                return ZipPath(self.member + "/" + str(child))
            def __str__(self):
                return "zip://metadata/" + self.member
            def resolve(self):
                return self
            def is_file(self):
                return self.member in names
            def stat(self):
                return SimpleNamespace(st_size=archive.getinfo(self.member).file_size)
            def open(self, mode="r", **kwargs):
                if self.member not in names:
                    raise FileNotFoundError(str(self))
                stream = archive.open(self.member)
                return stream if "b" in mode else io.TextIOWrapper(stream, encoding=kwargs.get("encoding", "utf-8"))
            def read_text(self, **kwargs):
                with self.open(**kwargs) as stream:
                    return stream.read()

        def path_adapter(value):
            if isinstance(value, ZipPath):
                return value
            return ZipPath(value) if str(value).startswith("zip://metadata/") else Path(value)

        analyzer.Path = path_adapter
        panels = [analyzer.analyze_panel(ZipPath(name)) for name in ("aa-memory", "aa-durable", "ab-memory", "ab-durable")]
        attribution = analyzer.matching_attribution(panels)

    def without_legacy_state(value):
        if isinstance(value, dict):
            return {key: without_legacy_state(item) for key, item in value.items() if key != "catalog_state"}
        if isinstance(value, list):
            return [without_legacy_state(item) for item in value]
        return value

    panel_equal = without_legacy_state(panels) == previous["panels"]
    attribution_equal = without_legacy_state(attribution) == previous["attribution_cases"]
    cells = sum(panel["observed_cells"] for panel in panels)
    valid = all(panel["valid"] for panel in panels)
    checks = {"all_384_original_cells_reanalyzed": cells == 384,
        "all_original_panels_valid": valid is previous["valid"] is True,
        "every_panel_cell_contract_histogram_derived_metric_pair_statistic_and_gate_unchanged": panel_equal,
        "every_original_attribution_result_unchanged": attribution_equal,
        "new_legacy_label_is_only_as_is": all(panel["catalog_state"] == "as-is" for panel in panels)}
    receipt = {"schema": "pr158.lua-warm-catalog-legacy-review.v1",
        "created_utc": datetime.now(timezone.utc).isoformat(), "checks": checks,
        "passed": all(checks.values()), "original_archive_sha256": archive_sha,
        "previous_summary_sha256": digest(args.previous_summary.read_bytes()),
        "review_script_sha256": digest(Path(__file__).read_bytes()),
        "analyzer_sha256": digest(analyzer_path.read_bytes()),
        "observed_cells": cells, "aa_passed": sum(case["aa_attribution_passed"] for case in attribution),
        "aa_cases": len(attribution), "scope": "immutable ZIP reads only; no product build, request or benchmark; only added catalog_state=as-is labels are removed for equality"}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0 if receipt["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())

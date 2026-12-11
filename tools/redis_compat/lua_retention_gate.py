"""Prospective idle-process A/A admission; no source, process or raw-data mutation."""

import math
import statistics


def require(condition, message):
    if not condition:
        raise ValueError(message)


def idle_aa_decision(summary, protocol):
    idle = protocol["idle"]
    require(idle["aa_bounds_peer_over_parent"] == {"rss_kib": [0.95, 1.05], "pss_kib": [0.95, 1.05]}
        and idle["attribution_offset_ms"] == 500, "idle memory gate differs from the prospective declaration")
    require(summary.get("schema") == "pr158.lua-retention-idle-analysis.v1"
        and summary.get("valid") is True and summary.get("comparison") == "A/A",
        "idle A/A evidence is not complete and valid")
    expected_cells = len(protocol["paths"]) * protocol["blocks_per_panel"] * 2
    require(expected_cells == idle["expected_aa_cells"] == 24
        and summary.get("planned_cells") == summary.get("observed_cells") == expected_cells,
        "idle A/A cell inventory differs from the declaration")
    cases = summary.get("cases", [])
    require(len(cases) == len(protocol["paths"]) and {case.get("path") for case in cases} == set(protocol["paths"]),
        "idle A/A must contain each declared path exactly once")
    decisions = []
    for case in cases:
        require(case.get("valid") is True and case.get("attribution_offset_ms") == 500,
            "idle case is invalid or chose a different snapshot")
        pairs = case.get("pairs", [])
        require(len(pairs) == protocol["blocks_per_panel"]
            and {pair.get("block") for pair in pairs} == set(range(protocol["blocks_per_panel"])),
            "idle A/A is missing or duplicating a pair")
        metrics = {}
        for metric, (lower, upper) in idle["aa_bounds_peer_over_parent"].items():
            ratios = []
            for pair in pairs:
                require(pair.get("valid") is True and pair.get("attribution_offset_ms") == 500,
                    "invalid idle pair or wrong snapshot")
                left, right = pair["parent"][metric], pair["peer"][metric]
                require(all(type(value) in (int, float) and math.isfinite(value) and value > 0
                    for value in (left, right)), "idle process memory must be positive and finite")
                ratios.append(right / left)
            median = statistics.median(ratios)
            metrics[metric] = {"ratios_peer_over_parent": ratios, "median_peer_over_parent": median,
                "lower": lower, "upper": upper, "passed": lower <= median <= upper}
        decisions.append({"path": case["path"], "metrics": metrics,
            "passed": all(item["passed"] for item in metrics.values())})
    passed = all(case["passed"] for case in decisions)
    return {"passed": passed, "ab_allowed": passed, "aa_cells": expected_cells,
        "attribution_offset_ms": 500, "cases": decisions,
        "origin": idle["memory_gate_origin"],
        "scope": "new whole-process RSS/PSS gate; no baseline subtraction, allocation-count claim or hot-panel calibration"}

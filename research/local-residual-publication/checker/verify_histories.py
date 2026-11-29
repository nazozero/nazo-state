#!/usr/bin/env python3
"""Independent finite linearizability oracle for fixed-position labels.

The specification contains only direct-array read, exchange and replacement. There
are no edge codes, certificates, phases, or candidate-specific commit points.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from functools import lru_cache
from pathlib import Path
from typing import Any


def check(history: dict[str, Any], max_operations: int = 16) -> dict[str, Any]:
    labels = history["initial"]
    operations = history["operations"]
    if not labels or not all(type(v) is int and v >= 0 for v in labels):
        raise ValueError("initial must be a nonempty array of unsigned labels")
    if len(operations) > max_operations:
        raise ValueError(f"history exceeds explicit {max_operations}-operation cap")
    if len({op["id"] for op in operations}) != len(operations):
        raise ValueError("operation IDs must be unique")
    endpoints: list[int] = []
    mandatory = 0
    for i, op in enumerate(operations):
        if type(op["call"]) is not int or op["call"] < 0:
            raise ValueError("call must be an unsigned integer event index")
        endpoints.append(op["call"])
        response = op["return"]
        if response is not None:
            if type(response) is not int or response <= op["call"]:
                raise ValueError("return must be strictly after call")
            endpoints.append(response)
            mandatory |= 1 << i
        if op["kind"] == "read":
            if response is None:
                raise ValueError("drop pending reads before exporting a history")
            if type(op["result"]) is not int or op["result"] < 0:
                raise ValueError("read result must be unsigned")
            vertices = [op["vertex"]]
        elif op["kind"] == "swap":
            vertices = [op["a"], op["b"]]
        elif op["kind"] == "replace":
            if type(op["new_value"]) is not int or op["new_value"] < 0:
                raise ValueError("replacement value must be unsigned")
            vertices = [op["vertex"]]
        else:
            raise ValueError("specification only admits read, swap and replace")
        if any(type(v) is not int or v < 0 or v >= len(labels) for v in vertices):
            raise ValueError("vertex outside fixed label array")
    if len(endpoints) != len(set(endpoints)):
        raise ValueError("each invocation/response needs a unique event index")

    # A completed operation must precede every operation invoked after its
    # response. Pending swaps/replacements have no outgoing edge and are optional.
    predecessors = [
        sum(1 << j for j, prior in enumerate(operations)
            if prior["return"] is not None and prior["return"] < op["call"])
        for op in operations
    ]

    @lru_cache(maxsize=None)
    def visit(done: int, state: tuple[int, ...]) -> tuple[Any, ...] | None:
        if done & mandatory == mandatory:
            return ()
        for i, op in enumerate(operations):
            if done & (1 << i) or predecessors[i] & ~done:
                continue
            if op["kind"] == "read":
                if state[op["vertex"]] != op["result"]:
                    continue
                successor = state
            elif op["kind"] == "swap":
                values = list(state)
                values[op["a"]], values[op["b"]] = values[op["b"]], values[op["a"]]
                successor = tuple(values)
            else:
                values = list(state)
                values[op["vertex"]] = op["new_value"]
                successor = tuple(values)
            suffix = visit(done | (1 << i), successor)
            if suffix is not None:
                return (op["id"],) + suffix
        return None

    order = visit(0, tuple(labels))
    return {
        "name": history.get("name", "unnamed"),
        "linearizable": order is not None,
        "witness": list(order) if order is not None else None,
        "searched_states": visit.cache_info().currsize,
        "completed_operations": mandatory.bit_count(),
        "pending_swaps": sum(op["kind"] == "swap" and op["return"] is None for op in operations),
        "pending_replacements": sum(op["kind"] == "replace" and op["return"] is None for op in operations),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path, help="one history JSON object per line")
    parser.add_argument("--max-operations", type=int, default=16)
    parser.add_argument("--expect-invalid", action="store_true",
                        help="require every input history to be invalid")
    parser.add_argument("--summary-only", action="store_true",
                        help="retain counts, hashes and all failures, omit per-history successes")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    source = args.input.read_bytes()
    histories = [json.loads(line) for line in source.splitlines() if line.strip()]
    if not histories:
        raise ValueError("empty history file is not a verification run")
    results = [check(history, args.max_operations) for history in histories]
    failures = [result for result in results
                if result["linearizable"] == args.expect_invalid]
    receipt = {
        "schema": 1,
        "specification": "direct array, atomic swaps/replacements, single-label reads",
        "input_sha256": hashlib.sha256(source).hexdigest(),
        "checker_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "histories": len(results),
        "expected_linearizable": not args.expect_invalid,
        "unexpected": failures,
        "max_operations": args.max_operations,
        "searched_states": sum(result["searched_states"] for result in results),
        "linearizable_histories": sum(result["linearizable"] for result in results),
        "invalid_histories": sum(not result["linearizable"] for result in results),
        "max_searched_states": max(result["searched_states"] for result in results),
        "results": [] if args.summary_only else results,
        "summary_only": args.summary_only,
    }
    output = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(output)
    else:
        print(output, end="")
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()

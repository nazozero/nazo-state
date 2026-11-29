#!/usr/bin/env python3
"""Small additional anchor controls and n=3..7, depth-two pair coverage.

This reuses the independent SC model's representation and checks every scalar
answer against a separate directly updated logical array. It is supplementary
finite algebra coverage, not a second independent implementation of that model.
"""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
from pathlib import Path

from explore_anchor import program, summarize
from explore_sc import folded
from verify_histories import check


def scalar(image, edges, vertex, affine):
    ports = [i for i, edge in enumerate(edges) if vertex in edge]
    local = tuple(image[port] for port in ports)
    projected, maximum, residual, anchor, embedded = summarize(local, ports, affine)
    observed = image[anchor][2] if anchor is not None else embedded
    return projected ^ (residual if observed is not None and observed < maximum else 0), anchor


def controls():
    case = {"name": "anchor_late_status_control", "initial": [1, 2, 4, 8, 15],
            "swaps": [(2, 4)], "queries": [0], "ordering": "ordered"}
    edges, images, actions, _ = program(case)
    first_install = next(i + 1 for i, action in enumerate(actions) if action["kind"] == "install")
    image = images[first_install]
    ports = [i for i, edge in enumerate(edges) if 0 in edge]
    projected, maximum, residual, anchor, embedded = summarize(
        tuple(image[port] for port in ports), ports, 0)
    assert anchor == 3 and embedded is None and maximum == 1 and residual == 11
    committed_image = next(images[i + 1] for i, action in enumerate(actions)
                           if action["kind"] == "anchor_commit")
    late_generation = committed_image[anchor][2]
    wrong = projected ^ (residual if late_generation < maximum else 0)
    assert wrong == 10
    history = {"name": "anchor_status_after_validation", "initial": case["initial"],
               "operations": [
                   {"id": "w", "kind": "swap", "a": 2, "b": 4, "call": 0, "return": 20},
                   {"id": "r", "kind": "read", "vertex": 0, "result": wrong,
                    "call": 3, "return": 23}]}
    verdict = check(history)
    assert not verdict["linearizable"]

    wrap_case = {"name": "anchor_generation_wrap_control", "initial": case["initial"],
                 "swaps": [(2, 4), (1, 3)], "queries": [0], "ordering": "ordered"}
    _, all_images, wrap_actions, _ = program(wrap_case)
    second_first_install = next(i + 1 for i, action in enumerate(wrap_actions)
                                if action["kind"] == "install" and action["word"][2] == 2)
    wrapped = tuple((base, delta, generation % 2, anchor)
                    for base, delta, generation, anchor in all_images[second_first_install])
    wrap_wrong, _ = scalar(wrapped, edges, 0, 0)
    assert wrap_wrong == 11
    wrap_history = {"name": "anchor_generation_modulo_two", "initial": case["initial"],
                    "operations": [
                        {"id": "w1", "kind": "swap", "a": 2, "b": 4, "call": 0, "return": 20},
                        {"id": "w2", "kind": "swap", "a": 1, "b": 3, "call": 21, "return": 30},
                        {"id": "r", "kind": "read", "vertex": 0, "result": wrap_wrong,
                         "call": 25, "return": 26}]}
    wrap_verdict = check(wrap_history)
    assert not wrap_verdict["linearizable"]
    return {"late_nonlocal_anchor": {
                "history": history, "oracle": verdict, "captured_incident_words": [image[i] for i in ports],
                "validated_while_writer_paused_at": first_install,
                "then_writer_finishes_installation_and_commit": True,
                "anchor_sampled_after_validation": anchor, "late_generation": late_generation,
                "unchanged_vertex_correct_label": 1},
            "wrapped_generation": {
                "history": wrap_history, "oracle": wrap_verdict,
                "generation_modulus": 2, "visible_words": wrapped,
                "unchanged_vertex_correct_label": 1}}


def sweep():
    results = []
    for n in range(3, 8):
        pairs = list(itertools.combinations(range(n), 2))
        initial = [1 << v for v in range(n)]
        affine = folded(initial)
        for ordering in ("ordered", "two_ended"):
            result = {"n": n, "ordering": ordering, "max_depth": 2,
                      "traces": 0, "checked_images": 0, "label_checks": 0,
                      "completed_repairs_including_repeated_prefixes": 0,
                      "max_extra_anchor_query_vertices": 0, "max_cleanup_stores": 0}
            for depth in (1, 2):
                for swaps in itertools.product(pairs, repeat=depth):
                    case = {"initial": initial, "swaps": swaps, "ordering": ordering}
                    edges, images, actions, _ = program(case)
                    expected = list(initial)
                    pending = None
                    cleanups = 0
                    for image, action in zip(images[1:], actions):
                        if action["kind"] == "invoke":
                            pending = action["a"], action["b"]
                            cleanups = 0
                        elif action["kind"] == "anchor_commit":
                            a, b = pending
                            expected[a], expected[b] = expected[b], expected[a]
                        elif action["kind"] == "cleanup":
                            cleanups += 1
                        gates = []
                        for vertex in range(n):
                            actual, anchor = scalar(image, edges, vertex, affine if vertex == 0 else 0)
                            assert actual == expected[vertex], (case, action, vertex, actual, expected)
                            if anchor is not None:
                                gates.append(vertex)
                        assert len(gates) <= (2 if ordering == "ordered" else 4)
                        if action["kind"] == "response":
                            assert not gates
                            assert cleanups <= 1
                            result["completed_repairs_including_repeated_prefixes"] += 1
                            result["max_cleanup_stores"] = max(result["max_cleanup_stores"], cleanups)
                        result["max_extra_anchor_query_vertices"] = max(
                            result["max_extra_anchor_query_vertices"], len(gates))
                        result["checked_images"] += 1
                        result["label_checks"] += n
                    result["traces"] += 1
            assert result["traces"] == len(pairs) + len(pairs) ** 2
            results.append(result)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--controls-only", action="store_true")
    args = parser.parse_args()
    receipt = {"schema": 1, "scope": "bounded anchor model scalar images and two targeted negative histories",
               "controls": controls(), "sweep": [] if args.controls_only else sweep(),
               "source_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                  for path in (Path(__file__), Path(__file__).with_name("explore_anchor.py"),
                                               Path(__file__).with_name("explore_sc.py"),
                                               Path(__file__).with_name("verify_histories.py"))}}
    output = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(output)
    else:
        print(output, end="")


if __name__ == "__main__":
    main()

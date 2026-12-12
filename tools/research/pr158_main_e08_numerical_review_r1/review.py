#!/usr/bin/env python3
"""Read exact main/e08 ordinary artifacts with unchanged semantic and numeric kernels."""
import argparse
import hashlib
import json
from pathlib import Path
import sys
import types

HERE = Path(__file__).resolve().parent
SHARED_SHA = "bd68f35e094ad7bd4b0fa7c3a5c2812c42b2364f1abc8a55bdb04ef4185295dd"
LUA_SHA = "2e20811dd50a4364513b154f894ddf200fe150c106737b9cded3bcbddd84f6b6"

def need(value, message):
    if not value:
        raise ValueError(message)

def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

def pin(path):
    return {"bytes": Path(path).stat().st_size, "sha256": sha(path)}

def read(path):
    return json.loads(Path(path).read_bytes())

def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True, allow_nan=False) + "\n")

def definitions(path, name, expected):
    data = Path(path).read_bytes()
    need(hashlib.sha256(data).hexdigest() == expected, "fixed numeric module changed")
    module = types.ModuleType(name)
    module.__file__ = str(Path(path).resolve())
    exec(compile(data, str(path), "exec"), module.__dict__)
    return module

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--job", required=True)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--zip", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    fixed = read(HERE / "inputs.json")
    need(args.job in fixed["artifacts"], "this original artifact is not pinned")
    artifact = fixed["artifacts"][args.job]
    kit, root, output = args.kit.resolve(), args.archive.resolve(), args.output.resolve()
    need(not output.exists() and all(output != p and not output.is_relative_to(p)
          and not p.is_relative_to(output) for p in (kit, root)), "analysis output overlaps inputs")
    output.mkdir(parents=True)
    receipt = {"schema": "pr158-frozen-existing-panel-review-r1", "complete": False,
               "job": args.job, "fixed_helper": fixed["helper"], "products_executed": 0,
               "compilers_executed": 0, "plan_modified": False, "performance_accepted": False}
    try:
        need(pin(args.zip) == {"bytes": artifact["bytes"], "sha256": artifact["sha256"]}, "original ZIP changed")
        shared = definitions(HERE / "ordinary_shared.py", "_fixed_ordinary_numeric", SHARED_SHA)
        lua = definitions(HERE / "lua_shared.py", "_fixed_lua_numeric", LUA_SHA)
        before = shared.verify_directory(root)
        need(sha(kit / "source-pins.json") == fixed["source_pins"]
             and sha(kit / "artifact-pins.json") == fixed["artifact_pins"], "wrong original source packet")
        pins = read(kit / "source-pins.json")
        for name, expected in pins.items():
            shared.safe_member(name)
            need(pin(kit / name) == expected, "source packet file changed: " + name)
        execution, plan = read(root / "execution.json"), read(root / "plan.json")
        need(execution["complete"] is True and execution["failure"] is None
             and execution.get("preservation_failure") is None
             and execution["helper_head"] == fixed["helper"]
             and int(execution["ci"]["run_id"]) == fixed["run"]
             and execution["job"] == args.job
             and execution["product_builds_executed"] is False
             and execution["performance_accepted"] is False
             and execution["same_ELF_AA_verified"] is True
             and execution["archive_policy"] == "quiescent_raw_and_receipts", "original execution did not complete")
        need(execution["source_pins"]["sha256"] == fixed["source_pins"]
             and execution["artifact_binding"]["sha256"] == fixed["artifact_pins"], "original execution source identity differs")
        runner = execution["runner"]
        need(runner["complete"] is True and runner["exit_code"] == 0
             and runner["waited"] and runner["quiescent"] and not runner["timed_out"]
             and runner["interruption"] is None and runner["signals"] == [], "original process cleanup differs")
        products, bindings = read(kit / "products.json"), read(kit / "artifact-pins.json")
        need(set(products) == {fixed["baseline_role"], fixed["candidate_role"]}, "original product roles differ")
        for label, product in products.items():
            need(product["source"] == fixed["products"][label]
                 and execution["bound_products"][label] == dict(product, **bindings["products"][label]), "bound product differs")
            origin = root / "originals" / label / "build"
            need(sha(origin / "manifest.json") == bindings["products"][label]["manifest_sha256"]
                 and sha(origin / "controls-manifest.json") == bindings["products"][label]["ordinary_manifest_sha256"],
                 "retained normal manifests differ")
        need(execution["feature_closure_equality_required"] is False
             and execution["equal_normal_feature_closure_observed"] is False,
             "actual unequal full-default closures must not be relabeled equal")
        closures = execution["normal_feature_closures"]
        need(set(closures) == {"main", "e08"}
             and all(value["source_role"] == label for label, value in closures.items()),
             "normal source closure identity differs")
        need(len(set(execution["normal_source_directories"])) == 1,
             "normal source directory spellings differ")
        declared = read(kit / "plan.json")
        spec = declared["jobs"][args.job]
        family, mode = spec["family"], spec["mode"]
        need(plan["family"] == family and plan["job"] == args.job
             and plan["roles"] == declared["roles"] == {"p0": fixed["baseline_role"], "c0": fixed["candidate_role"], "p1": fixed["baseline_role"]}
             and plan["cases"] == spec["cases"] and plan["parameters"] == spec["parameters"]
             and plan["expected_cells"] == spec["expected_cells"]
             and plan["order"] == read(kit / "expected-orders.json")[args.job]
             and plan["case_budgets"] == read(kit / "case-budgets.json")[args.job]
             and plan["measurement_sources"] == read(kit / "measurement-sources.json")[family]
             and plan["command"] == runner["command"], "original complete panel contract differs")
        for name, left in plan["localized_binaries"]["p0"].items():
            right = plan["localized_binaries"]["p1"][name]
            need({k:v for k,v in left.items() if k != "path"} ==
                 {k:v for k,v in right.items() if k != "path"}, "parent A/A ELF anchors differ")
        if family == "ordinary":
            view = shared.ReadOnlyView(root, plan)
            verdict, reads = shared.run_original_validator((kit / "verify_ordinary.py").read_bytes(), view, plan)
            mapping = {"reads": reads, "plan_modified": False}
        else:
            need(family == "lua", "unexpected panel family")
            # Only the lookup identity is selected. The loaded verifier bytes
            # and its predicates are the unchanged original packet's source.
            lua.VERIFIERS = {"fixed": pins["verify_lua.py"]["sha256"]}
            verdict, mapping = lua.original_validator(shared, kit, root, "fixed", pins, plan)
        need(verdict == execution["verification"], "exact original verifier verdict did not reproduce")
        rows = [json.loads(line) for line in (root / "raw/panel/runs.jsonl").read_text().splitlines()]
        result = shared.calculate(root, rows) if family == "ordinary" else lua.calculate(shared, root, rows)
        need(len(rows) == spec["expected_cells"], "partial row count")
        need(shared.verify_directory(root) == before, "original archived bytes changed")
        need(all(pin(kit / name) == expected for name, expected in pins.items()), "original sources changed")
        save(output / "metrics.json", result)
        if family == "lua":
            report = lua.report(fixed["label"], mode, result)
            low = result["below_10000_clients"]
        else:
            low = result["below_10000_client_diagnostic"]
            table = {(r["case"],r["baseline"],r["candidate"]):r for r in result["comparisons"]}
            lines = ["# " + fixed["label"] + " / " + args.job, "",
                     "Exact original validator rerun and independent raw numeric calculation; no plan changes.",
                     "Columns: throughput / CPU per command / pooled whole-batch P99 / RSS / PSS.",
                     "Percentages are medians of three paired ratios. All blocks and adverse metrics are retained.", "",
                     "| Case | c0/p0 | c0/p1 | same ELF p1/p0 |", "|---|---|---|---|"]
            for case in sorted({r["case"] for r in result["comparisons"]}):
                columns = [" / ".join(f"{table[case,a,b]['metrics'][m]['median_pct']:+.3f}" for m in shared.METRICS)
                           for a,b in (("p0","c0"),("p1","c0"),("p0","p1"))]
                lines.append("| " + case + " | " + " | ".join(columns) + " |")
            lines += ["", "At least 1000 batches per client is the original minimum, not a precision guarantee.",
                      "CPU is the TCP service process or the complete embedded driver process. RSS/PSS precede destruction.",
                      "Durable TCP service SIGKILL and embedded normal-exit reopen remain distinct; no power-loss claim.",
                      "Exact main6b95449 versus bare e08 full-default builds; common ordinary workloads only, no global completion or adoption."]
            report = "\n".join(lines) + "\n"
        (output / "REPORT.md").write_text(report)
        receipt.update(complete=True, input_archive=before, input_execution=pin(root/"execution.json"),
                       original_verdict=verdict, original_plan=pin(root/"plan.json"), original_plan_changed=False,
                       mapping=mapping, result=pin(output/"metrics.json"), report=pin(output/"REPORT.md"),
                       normal_ELF_body_scope="Original normal importer and separately recorded artifact audit; not rescanned by this numeric helper.")
        need(family == "ordinary", "this review has only the common ordinary API")
        absolute = []
        by = {(r["case"], r["baseline"], r["candidate"]): r for r in result["comparisons"]}
        for case in sorted({r["case"] for r in result["comparisons"]}):
            item = {"case": case, "metric_order": shared.METRICS, "median_by_role": {}}
            for role in ("p0", "c0", "p1"):
                metrics = by[case, "p1" if role == "p1" else "p0", "c0"]["metrics"]
                field = "candidate" if role == "c0" else "baseline"
                item["median_by_role"][role] = [sorted(metrics[m][field])[1] for m in shared.METRICS]
            absolute.append(item)
        print("BASELINE_PANEL_ABSOLUTE " + json.dumps(absolute, sort_keys=True), flush=True)
        print(report, end="")
        print("FROZEN_PANEL_RESULT " + json.dumps({"complete":True, "label":fixed["label"], "job":args.job,
              "rows":len(rows), "verdict":verdict, "below_10000_clients":len(low), "cap_hits":result["cap_hits"],
              "all_three_adverse_both_parents":result["all_three_adverse_both_parents"],
              "products_executed":0, "performance_accepted":False}, sort_keys=True), flush=True)
    except BaseException as error:
        receipt["failure"] = {"type":type(error).__name__, "message":str(error)}
        print("FROZEN_PANEL_FAILURE " + json.dumps(receipt["failure"]), flush=True)
        raise
    finally:
        save(output/"receipt.json",receipt)

if __name__ == "__main__":
    main()

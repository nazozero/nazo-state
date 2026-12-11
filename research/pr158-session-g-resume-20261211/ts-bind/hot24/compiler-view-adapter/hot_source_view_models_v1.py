#!/usr/bin/env python3
"""Narrow producer-view adapter checks using two retained compiler JSONs.

The ZIP, inventory, ELF bodies, metrics, source pipeline and original model
suites are never opened or rerun. One exact baseline/core receipt is checked;
all negative cases mutate in-memory copies and refresh their actual JSON hash.
"""
import argparse
import copy
import datetime as dt
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
PINS = {
    "hot_source_view_v2.py": "8dccb7fe63500228c22776dc3176e491a1eb8922e1f692f00959f66c1375ab3a",
    "hot_evidence_v1.py": "cca917cfcce749f9fe94f625c680d0ed5b42f2f9440c560243920042a63a1c14",
    "hot_source_guard_models_v1.py": "99c288e81f0836faf30e9e751d480079ae929810e743225dcc2a8f8924c579a6",
}
RAW_NAME = "builds/baseline/rustc-argv/1797016570545132937-3903-82e68486f2bfac3b39d88cd2c73e7b3c309cbfa443e63c0b2248ecaa3f5ce8f7.json"
RAW_SHA = "82e68486f2bfac3b39d88cd2c73e7b3c309cbfa443e63c0b2248ecaa3f5ce8f7"
MANIFEST_SHA = "4e232c6cb0a237f1259ce58cbdaade9d8a06d906650eac18f98985f0b7af0244"
CORE_FEATURES = ["fixed-clock", "json", "key-watch", "persistence", "probabilistic",
                 "replication", "search", "timeseries", "vector"]


def identity(path):
    body = path.read_bytes()
    return dict(bytes=len(body), sha256=hashlib.sha256(body).hexdigest())


def load_module(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--diagnostic", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        raise ValueError("fresh first result path required")
    root = Path(__file__).parent
    sys.path.insert(0, str(root))
    checked = {}
    for name, expected in PINS.items():
        checked[name] = identity(root / name)
        if checked[name]["sha256"] != expected:
            raise ValueError("frozen input changed: " + name)
    source = load_module(root / "hot_source_view_v2.py", "view_adapter_source")
    helper = load_module(root / "hot_source_guard_models_v1.py", "view_adapter_fixture")
    raw_path = args.diagnostic / "original" / RAW_NAME
    manifest_path = args.diagnostic / "original/builds/baseline/manifest.json"
    raw_body, manifest_body = raw_path.read_bytes(), manifest_path.read_bytes()
    if hashlib.sha256(raw_body).hexdigest() != RAW_SHA or hashlib.sha256(manifest_body).hexdigest() != MANIFEST_SHA:
        raise ValueError("retained original compiler bytes differ from frozen diagnostic inventory identity")
    original_raw, original_state = json.loads(raw_body), json.loads(manifest_body)
    original_summary = original_state["compiler_receipts"]["core"]
    # This literal roster comes from frozen f429 products, not from accepting
    # whatever feature set the original or a mutated raw record happens to say.
    if original_summary["exact_features"] != CORE_FEATURES:
        raise ValueError("diagnostic core feature roster is not frozen f429")
    cfg = {"products": {"core_features_exact_for_server_dependency": CORE_FEATURES}}
    artifacts = [row for row in original_state["cargo_artifacts"]
                 if row["target"]["name"] == "nazo_state" and "lib" in row["target"]["kind"]]
    if len(artifacts) != 1:
        raise ValueError("exact original core Cargo artifact is not unique")
    tests = helper.Cases()

    def core(change=None):
        raw, state, cargo = copy.deepcopy(original_raw), copy.deepcopy(original_state), copy.deepcopy(artifacts[0])
        summary = state["compiler_receipts"]["core"]
        if change:
            change(raw, summary)
            summary.update(helper.digest(helper.packed(raw)))
        evidence = helper.MemoryEvidence({RAW_NAME: raw})
        if change is None:
            evidence.values[RAW_NAME] = raw_body
        audit = source.Sources(evidence, None, {})
        source_root = summary["source_binding"]["source_root"]
        if not source_root.endswith("/source") or not summary["receipt"].endswith("/" + RAW_NAME):
            raise ValueError("exact original source/output path shape required")
        audit.work = source_root[:-len("/source")]
        audit.output_root = summary["receipt"][:-len("/" + RAW_NAME)]
        audit.cfg = cfg
        actual = audit.actual_compiler("baseline", "core", state, cargo, {RAW_NAME: raw})
        if actual != summary["source_binding"]["output"]["cargo_body"]:
            raise AssertionError("successful narrow original compiler check lost its linked body receipt")
        return dict(checks=audit.checks, role="baseline/core",
                    actual_full_effective=source.codegen(raw["argv"])[1],
                    unchanged_producer_view=summary["effective_codegen"])

    summary_guard = ("producer compiler view agrees with independent original argv parse",)
    tests.run("exact retained baseline core bare linker-plugin-lto record", core)
    tests.run("ordinary synthetic linked server control", lambda: helper.compiler_case(source))
    tests.run("producer summary falsely substitutes full map for its original equals-only representation",
              lambda: core(lambda raw, summary: summary["effective_codegen"].update({"linker-plugin-lto": "yes"})),
              summary_guard)
    tests.run("producer summary omits an original equals option",
              lambda: core(lambda raw, summary: summary["effective_codegen"].pop("opt-level")), summary_guard)
    tests.run("producer full raw options silently omit bare flag",
              lambda: core(lambda raw, summary: summary["actual_codegen_options"].remove("linker-plugin-lto")), summary_guard)
    tests.run("producer full raw option sequence reordered",
              lambda: core(lambda raw, summary: summary["actual_codegen_options"].reverse()), summary_guard)

    def append_option(option):
        def mutate(raw, summary):
            raw["argv"].extend(["-C", option])
            summary["actual_codegen_options"].append(option)
            if "=" in option:
                key, value = option.split("=", 1)
                summary["effective_codegen"][key] = value
        return mutate

    tests.run("actual bare debug assertions remain rejected despite equals-only producer map",
              lambda: core(append_option("debug-assertions")), ("actual release debug assertions disabled",))
    tests.run("actual later opt-level remains rejected even with self-consistent producer map",
              lambda: core(append_option("opt-level=2")), ("actual last-effective default release option: opt-level",))
    def server_lto(raw, cargo, state):
        raw["argv"].append("-Clto")
        state["compiler_receipts"]["server"]["actual_codegen_options"].append("lto")
    tests.run("actual later bare linked LTO cannot hide behind earlier producer thin",
              lambda: helper.compiler_case(source, server_lto), ("actual linked service thin LTO",))
    tests.run("unknown bare codegen option cannot disappear in producer reconstruction",
              lambda: core(append_option("unsupported-bare-test-option")),
              ("unsupported bare actual codegen option cannot be ignored",))
    report = dict(schema="session-g.ts-hot.producer-view-focused-models.v1",
                  author="session G / hll_topk_checkpoint", at_utc=dt.datetime.now(dt.timezone.utc).isoformat(),
                  passed=not tests.failures, cases=tests.rows, failures=tests.failures,
                  total_cases=len(tests.rows) + len(tests.failures),
                  expected_rejections=sum(row.get("rejected", False) for row in tests.rows),
                  source_bindings=checked, model_source=identity(Path(__file__)),
                  original_inputs={"core_compiler_json": dict(path=str(raw_path), bytes=len(raw_body), sha256=RAW_SHA),
                                   "build_manifest": dict(path=str(manifest_path), bytes=len(manifest_body), sha256=MANIFEST_SHA)},
                  original_inventory_proof_inherited=True, compressed_archive_read=False,
                  inventory_read=False, ELF_body_read=False, metrics_read_or_rerun=False,
                  complete_source_pipeline_rerun=False, original_suites_rerun=False,
                  product_executed=False, candidate_complete_audit=False, adopt=False,
                  scope="Only the retained baseline/core actual_compiler fragment plus in-memory mutations and a synthetic server control. Full functional/source/metrics acceptance remains unperformed.")
    with args.output.open("x") as stream:
        stream.write(json.dumps(report, sort_keys=True, indent=2, allow_nan=False) + "\n")
    print(json.dumps({key: report[key] for key in ("passed", "total_cases", "expected_rejections", "failures")}))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())

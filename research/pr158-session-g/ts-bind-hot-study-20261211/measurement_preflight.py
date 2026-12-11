#!/usr/bin/env python3
"""Pure prospective TS hot/cold contract and read-only native Git preflight.

This program never compiles, starts a service, runs a benchmark, enables a
contract or publishes anything. Its plan contains declared observations only.
"""
import argparse
import copy
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent
BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
MEASUREMENT = "29da91b047ee113be2d4ee661a7c3764e0109b0e47e32caad89763311217f35e"
SOURCE = "crates/nazo-state-server/src/timeseries_cluster.rs"
ORDER = [["candidate", "control"], ["control", "candidate"], ["control", "candidate"],
         ["candidate", "control"], ["candidate", "control"], ["control", "candidate"]]
HOT = ["queryindex", "mget", "mrange-regular", "mrange-aggregate", "mrange-latest",
       "mrange-large-regular", "mrange-short-raw", "mrange-large-irregular"]
CHECKS = 0

def check(value, message):
    global CHECKS
    CHECKS += 1
    if not value:
        raise AssertionError(message)

def sha(raw):
    return hashlib.sha256(raw).hexdigest()

def stable(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()

def verify_contract(value, cold):
    check(value["schema"] == "pr158.session-g.ts-bind.hot-measurement-freeze.v1"
          and value["execution_enabled"] is False and value["runtime_source_hashes"] is None,
          "only frozen inert preparation, no runnable source or execution authorization is invented")
    check(value["products"]["baseline"]["sha"] == BASE
          and value["products"]["candidate"]["sha"] == CANDIDATE
          and value["products"]["candidate"]["direct_parent"] == BASE, "exact checked direct source pair")
    m = value["measurement"]
    check(value["measurement_sha256"] == MEASUREMENT == sha(stable(m)), "immutable pre-data measurement dimensions")
    expected = [("idle-kv", surface, mode, work) for surface in ("commands", "tcp")
                for mode in ("memory", "write", "sync") for work in ("kv-get", "kv-set")]
    expected += [("distributed-hot", "tcp-two-nodes", "memory", work) for work in HOT]
    expected += [("distributed-hot", "tcp-two-nodes", mode, work) for mode in ("write", "sync")
                 for work in ("mrange-short-raw", "mrange-large-irregular")]
    observed = [tuple(row[key] for key in ("facet", "surface", "mode", "workload")) for row in m["cells_in_order"]]
    check(observed == expected and len(set(observed)) == 24, "exact 12 true-idle KV plus 12 two-node hot cells")
    check(value["scope_counts"] == {"idle_kv": 12, "distributed_hot": 12, "native_timed": 0}, "native is not a timing cell")
    check(m["aa_pairs"] == m["ab_pairs"] == 6 and m["pair_order"] == ORDER
          and sum(row[0] == "candidate" for row in ORDER) == 3, "six prospectively balanced pairs")
    check(m["aa_ms"] == 1000 and m["ab_ms"] == 1500 and m["minimum_samples"] == 1000
          and m["max_window_ms"] == 15000, "unchanged original sample and time gates")
    check(m["aa_roles"] == {"control": "baseline", "candidate": "baseline"}
          and m["ab_roles"] == {"control": "baseline", "candidate": "candidate"}, "AA identity control and exact AB")
    for surface, size in (("commands", 5), ("tcp", 11), ("tcp-two-nodes", 17)):
        metrics = m["gate_metrics_by_surface"][surface]
        check(len(metrics) == len(set(metrics)) == size, "complete unique frozen metrics: " + surface)
        if surface == "commands":
            check(not any("client" in metric for metric in metrics), "embedded has one combined process, never fake zero client CPU")
        else:
            check(any("client_cpu" in metric for metric in metrics) and "client_pss_kib" in metrics
                  and "total_pss_kib" in metrics, "all actual execution process cost is required")
        if surface == "tcp-two-nodes":
            check("coordinator_cpu_ns_per_op" in metrics and "peer_cpu_ns_per_op" in metrics
                  and "coordinator_pss_kib" in metrics and "peer_pss_kib" in metrics, "no transfer hidden between services")
    check(m["transport"]["untimed_repetitions_per_cell_and_observation"] == 3
          and m["native_control"]["timed"] is False, "raw transport controls separate from native identity/function controls")
    check(cold["execution_enabled"] is False and cold["budget_frozen"] is False and cold["separate_facet"] is True,
          "cold is a separate unapproved population and budget")
    pop = cold["population"]
    check(pop["blocks_per_phase_mode"] == 6 and pop["fresh_coordinator_events_per_role_block"] == 167
          and pop["fresh_events_per_role_mode_phase"] == 1002
          and pop["total_fresh_coordinator_events"] == 3 * 2 * 2 * 6 * 167 == 12024,
          "exact cold fresh-instance event population")
    check(pop["p99_minimum_fresh_events_per_role_mode_phase"] == 1000 and pop["no_warm_request_substitution"],
          "cold P99 cannot be padded with warm requests")
    check(cold["planning_estimate_only"]["not_measured"] is True
          and cold["planning_estimate_only"]["total_budget_seconds"] is None, "budget assumptions remain assumptions")
    return expected

def feature_closure(features, seeds):
    found, pending = set(), list(seeds)
    while pending:
        name = pending.pop()
        if name in found:
            continue
        check(name in features, "declared local Cargo feature exists: " + name)
        found.add(name)
        pending += [item for item in features[name] if item in features]
    return found

def verify_sources(value, repo):
    env = dict(os.environ, GIT_NO_LAZY_FETCH="1")
    def git(*args):
        return subprocess.check_output(["git", "-C", str(repo), *args], env=env, timeout=30)
    def blob(commit, path):
        return git("show", commit + ":" + path)
    check([line.split()[1] for line in git("cat-file", "-p", CANDIDATE).decode().splitlines() if line.startswith("parent ")] == [BASE], "actual direct product parent from raw commit, including shallow checkout")
    for role in ("baseline", "candidate"):
        item = value["products"][role]
        check(git("rev-parse", item["sha"] + "^{tree}").decode().strip() == item["tree"], "exact product tree: " + role)
    check(git("rev-parse", CANDIDATE + ":" + SOURCE).decode().strip()
          == value["products"]["candidate"]["production_module_git_blob"], "checked production module identity")
    check(blob(CANDIDATE, SOURCE) == blob(value["products"]["old_failed_fixture_candidate"], SOURCE),
          "checked candidate did not change the reviewed production module while fixing tests")
    changed = git("diff", "--name-only", BASE, CANDIDATE).decode().splitlines()
    product_paths = [path for path in changed if path.startswith(("src/", "crates/"))]
    check(product_paths == [SOURCE, SOURCE.removesuffix(".rs") + "/bind_tests.rs",
                            SOURCE.removesuffix(".rs") + "/binding_contract_tests.rs"],
          "only declared production module and cfg(test) fixtures changed in product directories")
    for path in ("Cargo.toml", "Cargo.lock", "crates/nazo-state-server/Cargo.toml"):
        check(blob(BASE, path) == blob(CANDIDATE, path), "exact unchanged product dependency/profile declaration: " + path)
    core = tomllib.loads(blob(BASE, "Cargo.toml").decode())
    server = tomllib.loads(blob(BASE, "crates/nazo-state-server/Cargo.toml").decode())
    release = core["profile"]["release"]
    check(release.get("opt-level", 3) == 3 and release["lto"] == "thin" and release["codegen-units"] == 1
          and release["debug"] == 1 and release.get("debug-assertions", False) is False,
          "actual original release declaration, never research CGU128/lto-off")
    service_features = feature_closure(server["features"], ["default"])
    check(sorted(service_features) == value["products"]["server_features_exact_default"], "exact full default service feature closure")
    dependency = server["dependencies"]["nazo-state"]
    check(dependency["default-features"] is False, "service deliberately selects native dependency capabilities")
    seeds = list(dependency["features"])
    seeds += [item.split("/", 1)[1] for feature in service_features for item in server["features"][feature]
              if item.startswith("nazo-state/")]
    native_features = feature_closure(core["features"], seeds)
    check(sorted(native_features) == value["products"]["core_features_exact_for_server_dependency"],
          "complete source-derived native feature union, including replication and fixed-clock persistence")
    inherited = {}
    for name, item in value["inheritance"].items():
        raw = blob(item["commit"], item["path"])
        if "sha256" in item:
            check(sha(raw) == item["sha256"], "exact inherited helper bytes: " + name)
        if "bytes" in item:
            check(len(raw) == item["bytes"], "exact inherited helper size: " + name)
        inherited[name] = {"commit": item["commit"], "path": item["path"], "bytes": len(raw), "sha256": sha(raw)}
    return {"trees_verified": True, "changed_product_paths": product_paths,
            "source_declared_service_features": sorted(service_features), "source_declared_core_features": sorted(native_features),
            "actual_build_artifacts_verified": False, "inherited": inherited, "lazy_fetch_disabled": True}

def make_plan(value):
    m = value["measurement"]
    stages = [{"kind": "build", "arm": arm, "commit": value["products"][arm]["sha"],
               "path_policy": "same absolute active source and fresh target; actual source/manifest/Rustc/Cargo/ELF proof before timing"}
              for arm in ("baseline", "candidate")]
    stages += [{"kind": "untimed_functional", "scope": "Native identity/function and all required public/oracle/reopen controls"}]
    for cell in m["cells_in_order"]:
        name = ":".join(cell[key] for key in ("facet", "surface", "mode", "workload"))
        for phase in ("aa", "ab"):
            rows = []
            for block, pair in enumerate(ORDER):
                for role in pair:
                    rows.append({"block": block, "role": role, "planned_product_arm": m[phase + "_roles"][role],
                                 "samples_minimum": 1000, "window_ms": m[phase + "_ms"], "maximum_ms": 15000})
            stages.append({"kind": "declared_measurement_only", "cell": name, "phase": phase,
                           "requires": "all premeasurement gates" if phase == "aa" else "this exact cell's complete passing AA",
                           "rows": rows, "required_metrics": m["gate_metrics_by_surface"][cell["surface"]]})
    check(len(stages) == 51 and all(stage["kind"] != "build" for stage in stages[2:]), "both builds precede every prospective measurement")
    return {"schema": "pr158.session-g.ts-bind.prospective-hot-plan.v1", "executed": False,
            "execution_authorized": False, "measurement_sha256": value["measurement_sha256"],
            "maximum_declared_timed_rows": 24 * 2 * 6 * 2, "stages": stages,
            "runtime_implementation_missing": True, "minimum_distinct_logical_CPUs_at_execution": 4,
            "not_a_results_file": True}

def self_check(value, cold):
    verify_contract(value, cold)
    checks = [lambda row: row["measurement"].__setitem__("minimum_samples", 999),
              lambda row: row["measurement"]["cells_in_order"].pop(),
              lambda row: row["measurement"]["gate_metrics_by_surface"]["tcp-two-nodes"].remove("peer_pss_kib"),
              lambda row: row.__setitem__("execution_enabled", True)]
    for change in checks:
        altered = copy.deepcopy(value); change(altered)
        try:
            verify_contract(altered, cold)
        except AssertionError:
            pass
        else:
            raise AssertionError("synthetic undeclared change was not rejected")
    altered = copy.deepcopy(cold); altered["population"]["fresh_coordinator_events_per_role_block"] = 166
    try:
        verify_contract(value, altered)
    except AssertionError:
        pass
    else:
        raise AssertionError("synthetic insufficient fresh population accepted")
    plan = make_plan(value)
    check(plan["maximum_declared_timed_rows"] == 576 and plan["execution_authorized"] is False, "declared plan never runs or authorizes a load")
    return {"contract_valid_for_preparation": True, "synthetic_changes_rejected": 5}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--self-check", action="store_true")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--plan-output", type=Path)
    args = parser.parse_args()
    if args.output.exists() or args.plan_output and args.plan_output.exists():
        parser.error("preserve previous preparation receipts; choose new paths")
    if not args.self_check and args.repo is None:
        parser.error("read-only native Git repository required")
    hot_path = HERE / "hot-contract.freeze-v1.json"
    cold_path = HERE / "cold-contract.proposal-v1.json"
    value, cold = json.loads(hot_path.read_text()), json.loads(cold_path.read_text())
    try:
        result = self_check(value, cold)
        if not args.self_check:
            result["source_checks"] = verify_sources(value, args.repo)
        plan = make_plan(value)
        if args.plan_output:
            args.plan_output.parent.mkdir(parents=True, exist_ok=True)
            args.plan_output.write_text(json.dumps(plan, indent=2) + "\n")
        result.update(preparation_checks_passed=True, executed=False, execution_authorized=False,
                      pending=["runtime implementation", "two source-bound static runtime reviews", "real exact correctness/resource/build gates"])
    except Exception as error:
        result = {"preparation_checks_passed": False, "executed": False, "execution_authorized": False,
                  "error": {"type": type(error).__name__, "message": str(error)}}
    result.update(schema="pr158.session-g.ts-bind.hot-preparation-review.v1", assertions_exercised=CHECKS,
                  preflight_sha256=sha(Path(__file__).read_bytes()), hot_contract_sha256=sha(hot_path.read_bytes()),
                  cold_contract_sha256=sha(cold_path.read_bytes()), generated_at_utc=datetime.now(timezone.utc).isoformat(),
                  preparation_affinity=sorted(os.sched_getaffinity(0)), not_product_validation=True)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({key: result[key] for key in ("preparation_checks_passed", "assertions_exercised", "executed", "execution_authorized", "error") if key in result}
                     | {"output": str(args.output)}))
    return 0 if result["preparation_checks_passed"] else 1

if __name__ == "__main__":
    raise SystemExit(main())

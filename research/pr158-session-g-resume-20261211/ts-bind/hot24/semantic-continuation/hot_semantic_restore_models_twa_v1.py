#!/usr/bin/env python3
"""Independent focused synthetic checks of exact metadata recovery only."""
import copy
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import hot_semantic_restore_v1 as target
PIN = "1d9e76eddecfe4f0c75cd0ffc7ca1627d84ba913bb505feeea165bae391b47d6"

def sha(data):
    return hashlib.sha256(data).hexdigest()

def fixture():
    aliases = {}
    for arm, roles in (("baseline", ("server", "native-driver", "commands-driver", "wire-driver", "network-driver")),
                       ("candidate", ("server", "native-driver", "commands-driver"))):
        for role in roles:
            name = arm + "/" + role
            aliases[name] = dict(source_arm=arm, role=role, sha256=sha(name.encode()), bytes=1000 + len(name),
                actual_command="/synthetic/output/builds/" + arm + "/build-" + role + "/command.json")
    source = dict(complete=True, unknown=[], actual_elf_aliases=8, actual_elf_bodies=7,
                  output_root="/synthetic/output", aliases=aliases, builds={})
    for arm, commit in (("baseline", target.BASE), ("candidate", target.CANDIDATE)):
        source["builds"][arm] = dict(complete=True, sha=commit,
            aliases={name.split("/")[1]: value for name, value in aliases.items() if name.startswith(arm + "/")})
    commands = {"original_commands": {}}
    source_keys = ["source-preflight-command", "commands/build-baseline", "commands/build-candidate",
        "builds/baseline/checkout", "builds/candidate/checkout",
        "builds/baseline/original-manifest-check", "builds/candidate/original-manifest-check",
        "builds/baseline/cargo-build", "builds/candidate/cargo-build",
        "builds/baseline/move-source", "builds/candidate/move-source",
        "builds/baseline/build-native-driver", "builds/baseline/build-commands-driver",
        "builds/baseline/build-wire-driver", "builds/baseline/build-network-driver",
        "builds/candidate/build-native-driver", "builds/candidate/build-commands-driver"]
    for folder in source_keys:
        commands["original_commands"][folder] = dict(path=folder, started=True, finished=True,
            launch={"synthetic": folder}, completion={"synthetic": folder, "exit_code": 0})
    plan = dict(cells_in_order=[], aa_roles={"candidate": "baseline", "control": "baseline"},
                ab_roles={"candidate": "candidate", "control": "baseline"})
    metrics, previous, patches, identities, expected_processes = {"cells": []}, [], [], {}, set()
    pid = 1000
    for surface in ("commands", "tcp"):
        for mode in ("memory", "write", "sync"):
            for workload in ("kv-get", "kv-set"):
                index = len(plan["cells_in_order"])
                cell = dict(facet="idle-kv", surface=surface, mode=mode, workload=workload)
                plan["cells_in_order"].append(cell)
                metric = {"stages": {}}
                for phase in ("aa", "ab"):
                    rows = []
                    for pair in range(6):
                        for position in range(2):
                            role = "candidate" if position == pair % 2 else "control"
                            arm = "baseline" if phase == "aa" or role == "control" else "candidate"
                            folder = f"cells/{index:02d}/{phase}/pair-{pair}-{position}-{role}"
                            numeric = dict(directory=folder, present=True, role=role)
                            rows.append(numeric)
                            previous.append(dict(directory=folder, complete=True, functional=True, source_arm=arm))
                            driver_arm = "baseline" if surface == "tcp" else arm
                            driver_role = "wire-driver" if surface == "tcp" else "commands-driver"
                            children = [("measurement", driver_arm, driver_role)]
                            timed = {"client" if surface == "tcp" else "embedded": folder + "/measurement"}
                            if surface == "tcp":
                                children.append(("server-initial", arm, "server")); timed["service"] = folder + "/server-initial"
                            if mode != "memory":
                                children.append(("reopen-driver", driver_arm, driver_role))
                                if surface == "tcp":
                                    children.append(("server-reopen", arm, "server"))
                            for suffix, child_arm, child_role in children:
                                directory = folder + "/" + suffix
                                pid += 1
                                value = dict(pid=pid, binary=copy.deepcopy(aliases[child_arm + "/" + child_role]))
                                commands["original_commands"][directory] = dict(path=directory, started=True, finished=True,
                                    launch={"pid": pid}, completion=value)
                                raw = (json.dumps(value,sort_keys=True,indent=2)+"\n").encode()
                                identities[directory + "/completion.json"] = dict(bytes=len(raw), sha256=sha(raw))
                                expected_processes.add(directory)
                            proofs = {}
                            for timed_role, directory in timed.items():
                                value = commands["original_commands"][directory]["completion"]
                                alias = value["binary"]
                                proofs[timed_role] = dict(verified=True, pid=value["pid"], process_directory=directory,
                                    completion_member=directory+"/completion.json", sha256=alias["sha256"], bytes=alias["bytes"],
                                    completion_sha256=identities[directory+"/completion.json"]["sha256"])
                            measured = aliases[driver_arm + "/" + driver_role]
                            patches.append(dict(directory=folder, independent_functional_gate=True, source_gate=True,
                                unknown=None, actual_process_elfs=proofs,
                                elf_identity={key: measured[key] for key in ("source_arm", "role", "sha256", "bytes")}))
                    metric["stages"][phase] = dict(present=True, observations=rows)
                metrics["cells"].append(metric)
    prior = dict(source=source, functional={"observations": previous},
                 gate_overlay={"observation_gate_patches": patches})
    return dict(source=source, commands=commands, plan=plan, metrics=metrics, prior=prior,
                identities=identities, expected_processes=expected_processes, source_keys=set(source_keys))


def main():
    destination = HERE / "semantic-restore-models-first.json"
    if destination.exists():
        raise SystemExit("first focused metadata outcome exists; no automatic rerun")
    assert sha((HERE / "hot_semantic_restore_v1.py").read_bytes()) == PIN
    report = dict(schema="session-g.ts-hot.semantic-restore-focused.v1", reviewer="/root/twa_capacity_closeout",
        started_at=datetime.now(timezone.utc).isoformat(), helper_sha256=PIN, cases=[], failures=[], guard_calls=0,
        actual_reports_or_archive_read=False, product_run=False, closed_suites_rerun=False,
        scope="Independent synthetic metadata recovery models; no original KV payload, source, ELF, metric or function gate replay.")
    def check(value, message):
        report["guard_calls"] += 1
        if not value:
            raise ValueError(message)
    def need(value, message):
        if not value:
            raise AssertionError(message)
    def source_restore(f):
        return target.restore_source_commands(f["source"], f["commands"], check)
    def kv_restore(f):
        return target.restore_kv_metadata(f["prior"], f["metrics"], f["plan"], f["commands"], f["identities"].__getitem__, check)
    def case(name, action, error=None):
        f = fixture(); before = report["guard_calls"]; caught = None
        try:
            action(f)
        except Exception as ex:
            caught = ex
        passed = caught is None if error is None else isinstance(caught, ValueError) and error in str(caught)
        row = dict(name=name, passed=passed, expected_rejection=error is not None, guard_calls=report["guard_calls"]-before)
        if caught is not None:
            row["error"] = repr(caught)
        report["cases"].append(row)
        if not passed:
            report["failures"].append(row)
    def good_source(f):
        restored, receipt = source_restore(f)
        need(set(restored)==f["source_keys"] and len(restored)==17 and receipt["excluded_build_namespace_commands"]==[], "precise source call roster")
    def good_kv(f):
        result = kv_restore(f)
        need(set(result["processes"])==f["expected_processes"] and len(result["processes"])==720, "all and only true KV children")
        need(len(result["references"])==len(result["observations"])==288 and len(result["receipt"]["timed_process_associations"])==432, "exact 288 rows and timed-role tuples")
        need(result["receipt"]["excluded_KV_namespace_commands"]==[], "no unknown child classified")
    def missing_source(f):
        del f["commands"]["original_commands"]["builds/baseline/cargo-build"]; source_restore(f)
    def extra_source(f):
        name="builds/baseline/unexpected-background"
        f["commands"]["original_commands"][name]={}
        restored, receipt=source_restore(f)
        need(name not in restored and receipt["excluded_build_namespace_commands"]==[name], "unknown build remains unclassified for final global gate")
    def missing_child(f):
        name=next(k for k in sorted(f["expected_processes"]) if k.endswith("/reopen-driver"))
        del f["commands"]["original_commands"][name]; kv_restore(f)
    def extra_child(f):
        folder=f["prior"]["functional"]["observations"][0]["directory"]; name=folder+"/unexpected-worker"
        f["commands"]["original_commands"][name]={}
        result=kv_restore(f)
        need(name not in result["processes"] and result["receipt"]["excluded_KV_namespace_commands"]==[name], "unknown KV child remains unclassified")
    def wrong_pid(f):
        name=f["prior"]["functional"]["observations"][0]["directory"]+"/measurement"
        f["commands"]["original_commands"][name]["completion"]["pid"]+=1; kv_restore(f)
    def wrong_alias(f):
        name=f["prior"]["functional"]["observations"][0]["directory"]+"/measurement"
        f["commands"]["original_commands"][name]["completion"]["binary"]=copy.deepcopy(f["source"]["aliases"]["candidate/commands-driver"]);kv_restore(f)
    def false_old(f):
        f["prior"]["functional"]["observations"][0]["functional"]=False; kv_restore(f)
    def false_patch(f):
        f["prior"]["gate_overlay"]["observation_gate_patches"][0]["source_gate"]=False; kv_restore(f)
    def wrong_member_sha(f):
        proof=next(iter(f["prior"]["gate_overlay"]["observation_gate_patches"][0]["actual_process_elfs"].values()))
        proof["completion_sha256"]="0"*64; kv_restore(f)
    def wrong_roles(f):
        patch=next(p for p in f["prior"]["gate_overlay"]["observation_gate_patches"] if "service" in p["actual_process_elfs"])
        del patch["actual_process_elfs"]["service"];kv_restore(f)
    def absent(f):
        f["metrics"]["cells"][0]["stages"]["aa"]["observations"][0]["present"]=False;kv_restore(f)
    def wrong_source_sha(f):
        f["source"]["builds"]["candidate"]["sha"]=target.BASE;source_restore(f)
    case("exact_17_closed_source_commands_restored", good_source)
    case("exact_288_KV_rows_720_children_and_432_timed_associations_restored", good_kv)
    case("missing_required_source_command_rejected", missing_source, "already-bound original")
    case("extra_build_child_not_auto_classified", extra_source)
    case("missing_persistent_KV_child_rejected", missing_child, "already-bound original")
    case("extra_KV_child_not_auto_classified", extra_child)
    case("wrong_timed_PID_rejected", wrong_pid, "prior timed PID/ELF/completion")
    case("wrong_child_source_alias_rejected", wrong_alias, "exact original source alias")
    case("previous_KV_functional_false_rejected", false_old, "original completed KV semantic gate")
    case("previous_KV_source_patch_false_rejected", false_patch, "original completed KV outer proof")
    case("wrong_original_completion_SHA_rejected", wrong_member_sha, "prior timed PID/ELF/completion")
    case("missing_timed_service_role_rejected", wrong_roles, "all and only actual inherited timed KV roles")
    case("absent_KV_slot_cannot_be_restored", absent, "no absent observation")
    case("wrong_candidate_source_snapshot_rejected", wrong_source_sha, "exact completed inherited source arm")
    report.update(passed=not report["failures"], cases_total=len(report["cases"]),
                  expected_rejections=sum(x["expected_rejection"] for x in report["cases"]),
                  finished_at=datetime.now(timezone.utc).isoformat(), self_sha256=sha(Path(__file__).read_bytes()))
    body=(json.dumps(report,indent=2,sort_keys=True)+"\n").encode()
    with destination.open("xb") as f:f.write(body)
    print(json.dumps({"path":str(destination),"bytes":len(body),"sha256":sha(body),"passed":report["passed"],"cases":report["cases_total"],"guards":report["guard_calls"]}))
    return 0 if report["passed"] else 1


if __name__=="__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Read-only replay of a completed paired promotion archive; no builds or network.

Provide the frozen artifact metadata, expected commits/counts, and a local Git
repository containing the six relevant source blobs. Missing required Git objects are errors;
the auditor never restores an archive or regenerates observations. ZIP members
are read directly and are never extracted. Complete diagnostics go to --output.
"""

import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import zipfile


def digest(body):
    return {"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--metadata", type=Path, required=True)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--runner-source", type=Path)
    parser.add_argument("--native-manifests", action="store_true",
                        help="Additionally bind all input receipts to committed manifest blobs; requires those blobs locally")
    parser.add_argument("--parent", required=True)
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--mode", choices=["debug", "optimized"], required=True)
    parser.add_argument("--exact-count", type=int, required=True)
    parser.add_argument("--parent-counterexamples", type=int, required=True)
    parser.add_argument("--regression-count", type=int, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    errors = []

    def check(condition, label):
        if not condition:
            errors.append(label)

    def git(*arguments):
        return subprocess.check_output(
            ["git", "-C", str(args.repository), *arguments],
            env={**os.environ, "GIT_NO_LAZY_FETCH": "1", "GIT_TERMINAL_PROMPT": "0"},
            timeout=10,
        )

    report = {
        "schema": "pr158-f-promotion-independent-archive-audit-v1",
        "reviewer": "Session F independent read-only review",
        "reviewed_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "auditor_sha256": digest(Path(__file__).read_bytes())["sha256"],
        "mode": args.mode,
        "expected": {
            "commits": {"parent": args.parent, "candidate": args.candidate},
            "exact_per_arm": args.exact_count,
            "parent_counterexamples": args.parent_counterexamples,
            "candidate_regression": args.regression_count,
        },
        "arms": {},
    }
    metadata = json.loads(args.metadata.read_text())
    report["archive"] = {
        "artifact_id": metadata["id"],
        "run_id": metadata["run_id"],
        "job_id": metadata["job_id"],
        **digest(args.archive.read_bytes()),
    }
    check(report["archive"]["bytes"] == metadata["size_in_bytes"], "archive size")
    check("sha256:" + report["archive"]["sha256"] == metadata["digest"], "archive SHA")

    try:
        with zipfile.ZipFile(args.archive) as archive:
            def read(name):
                return archive.read(name)

            def document(name):
                return json.loads(read(name))

            def logs(stem):
                return read(stem + "/stdout.log").decode() + read(stem + "/stderr.log").decode()

            def actual_summary(raw):
                matches = re.findall(
                    r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; "
                    r"(\d+) ignored; (\d+) measured; (\d+) filtered out;", raw
                )
                return matches[0] if len(matches) == 1 else None

            names = archive.namelist()
            check(len(names) == len(set(names)), "duplicate ZIP members")
            check(all(not name.startswith("/") and ".." not in Path(name).parts for name in names),
                  "unsafe ZIP member path")
            bad_crc = archive.testzip()
            check(bad_crc is None, "ZIP CRC")
            report["archive"].update(members=len(names), crc_ok=bad_crc is None)
            inventory = document("file-hashes.json")
            bad_hashes = [name for name, value in inventory.items()
                          if name not in names or digest(read(name)) != value]
            unlisted = sorted(set(names) - set(inventory) - {"file-hashes.json"})
            check(not bad_hashes and not unlisted, "complete file inventory")
            report["inventory"] = {"verified": len(inventory), "mismatches": bad_hashes,
                                   "unlisted": unlisted}

            plan = document("plan.json")
            result = document("result.json")
            paired = document("meta/sources/paired-source.json")
            commits = report["expected"]["commits"]
            check(result["passed"] is True and not result["failures"], "successful aggregate")
            check(result["plan"] == plan, "aggregate plan")
            check(result["commits"] == paired["commits"] == commits, "immutable source commits")
            check(str(result["ci"]["GITHUB_RUN_ID"]) == str(metadata["run_id"]), "workflow run")
            check(result["ci"]["GITHUB_SHA"] == metadata["workflow_run"]["head_sha"], "study commit")
            check(set(result["runs"]) == {args.mode + "/parent", args.mode + "/candidate"},
                  "exact paired profile set")
            check(paired["source_overlay"] is False and paired["original_worktrees_clean"] is True
                  and paired["both_original_manifests_checked_before_build"] is True,
                  "original clean source/manifest declarations")
            check(len(plan["cases"]) == args.exact_count, "planned exact count")
            check(len({case["name"] for case in plan["cases"]}) == args.exact_count,
                  "unique exact names")
            check(sum(case["parent"] == "counterexample" for case in plan["cases"])
                  == args.parent_counterexamples, "planned parent counterexample count")
            source = {"commits": commits, "trees": {}, "common_oracle_blobs": 0,
                      "source_input_receipts": {}, "manifest_checked_files": {},
                      "additional_native_manifest_binding_requested": args.native_manifests}
            report["source"] = source
            for role, commit in commits.items():
                prefix = "meta/sources/" + role
                original = document(prefix + "/original-source.json")
                tree = git("rev-parse", commit + "^{tree}").decode().strip()
                check(original["commit"] == commit and original["tree"] == tree,
                      role + " native Git tree")
                source["trees"][role] = tree
                source["manifest_checked_files"][role] = original["checked_files"]
                source["source_input_receipts"][role] = len(paired["source_inputs"][role])
                if args.native_manifests:
                    frozen_manifest = git("show", commit + ":docs/convergence/source-manifest.json")
                    check(digest(frozen_manifest) == original["manifest"], role + " native manifest SHA")
                    frozen_files = json.loads(frozen_manifest)["files"]
                    check(len(frozen_files) == original["checked_files"], role + " native manifest file count")
                    check(all(frozen_files.get(path) == value for path, value
                              in paired["source_inputs"][role].items()), role + " source inputs bound to native manifest")
                for stage in ["manifest-check", "verified-clean-status"]:
                    command = document(prefix + "/" + stage + "/command.json")
                    check(command["returncode"] == 0 and not command["timed_out"],
                          role + " original " + stage)
                check(not read(prefix + "/verified-clean-status/stdout.log").strip(),
                      role + " raw clean status")
                manifest_check = document(prefix + "/manifest-check/stdout.log")
                check(manifest_check["passed"] is True and not manifest_check["failures"]
                      and manifest_check["files"] == original["checked_files"], role + " raw manifest result")
            for path, value in paired["common_oracles"].items():
                parent = git("show", args.parent + ":" + path)
                candidate = git("show", args.candidate + ":" + path)
                check(parent == candidate and digest(parent) == value, "common oracle " + path)
                source["common_oracle_blobs"] += 1
            inputs = paired["source_inputs"]
            check(set(inputs["parent"]) == set(inputs["candidate"]), "source input path sets")
            delta = sorted(path for path, value in inputs["parent"].items()
                           if value != inputs["candidate"].get(path))
            check(delta == sorted(plan["production_delta"]) == sorted(paired["actual_production_delta"]),
                  "only declared production changes")
            source["production_delta"] = delta
            for path in delta:
                for role, commit in commits.items():
                    check(digest(git("show", commit + ":" + path)) == inputs[role][path],
                          role + " native production blob " + path)
            report["study"] = {"commit": result["ci"]["GITHUB_SHA"],
                               "runner_sha256": result["runner_sha256"]}
            if args.runner_source:
                check(digest(args.runner_source.read_bytes())["sha256"] == result["runner_sha256"],
                      "reviewed runner source SHA")
                report["study"]["local_runner_source_verified"] = True

            test_lists = {}
            for role in ["parent", "candidate"]:
                prefix = args.mode + "/" + role
                aggregate = result["runs"][prefix]
                build = document(prefix + "/build/artifact.json")
                artifact = build["artifact"]
                command = document(prefix + "/build/command.json")
                stdout = read(prefix + "/build/stdout.log").decode()
                stderr = read(prefix + "/build/stderr.log").decode()
                events = [json.loads(line) for line in stdout.splitlines() if line.startswith("{")]
                actual = [event for event in events if event.get("reason") == "compiler-artifact"
                          and event.get("target", {}).get("name") == "nazo_state_server"
                          and event.get("profile", {}).get("test")]
                check(actual == [artifact] and artifact["fresh"] is False, role + " actual fresh compile")
                check(any(event.get("reason") == "build-finished" and event.get("success") is True
                          for event in events), role + " actual build finish")
                check(command["returncode"] == 0 and not command["timed_out"], role + " compile exit")
                check("/sources/" + role + "/" in artifact["target"]["src_path"]
                      and "/sources/" + role + "/" in artifact["manifest_path"], role + " actual source")
                target = command["command"][command["command"].index("--target-dir") + 1]
                check(target.endswith("/" + args.mode + "/" + role), role + " independent target")
                tokens = build["rustc"]["tokens"]
                check(build["rustc"]["command"] in stderr
                      and shlex.split(build["rustc"]["command"]) == tokens, role + " actual rustc")
                check("--test" in tokens and tokens[tokens.index("--crate-name") + 1] == "nazo_state_server",
                      role + " actual libtest")
                rust_sources = [token for token in tokens if token.endswith(".rs")]
                check(len(rust_sources) == 1
                      and str(Path(command["cwd"]) / rust_sources[0]) == artifact["target"]["src_path"],
                      role + " rustc source bound to actual build cwd")
                features = sorted(tokens[index + 1].split("=", 1)[1].strip('"')
                                  for index, token in enumerate(tokens[:-1])
                                  if token == "--cfg" and tokens[index + 1].startswith("feature="))
                check(features == sorted(artifact["features"]) == sorted(build["rustc"]["features"]),
                      role + " actual features")
                codegen = {}
                for index, token in enumerate(tokens):
                    value = tokens[index + 1] if token == "-C" else token[2:] if token.startswith("-C") else None
                    if value is not None:
                        key, separator, value = value.partition("=")
                        codegen[key] = value if separator else True
                check(codegen == build["rustc"]["codegen"], role + " actual codegen receipt")
                profile = artifact["profile"]
                debug = args.mode == "debug"
                check(profile["opt_level"] == ("0" if debug else "3")
                      and profile["debug_assertions"] == debug and profile["overflow_checks"] == debug
                      and profile["debuginfo"] == 0 and codegen.get("codegen-units") == "128"
                      and codegen.get("lto") == "off"
                      and codegen.get("opt-level", "0") == ("0" if debug else "3"),
                      role + " actual controlled profile")
                environment = document(prefix + "/build/environment.json")["set"]
                check(environment["CARGO_INCREMENTAL"] == "0" and "incremental" not in codegen,
                      role + " incremental disabled")
                check(build["cargo_stdout"] == digest(read(prefix + "/build/stdout.log"))
                      and build["cargo_stderr"] == digest(read(prefix + "/build/stderr.log")),
                      role + " compiler log digests")
                check(aggregate["build"] == build and aggregate["passed"] is True, role + " build aggregate")
                listed = document(prefix + "/test-list/tests.json")
                check(listed == re.findall(r"^([^\r\n]+): test$", read(prefix + "/test-list/stdout.log").decode(), re.M)
                      and len(listed) == len(set(listed)), role + " actual unique test list")
                test_lists[role] = listed
                counts = {"exact_executed": 0, "expected_marked_failures": 0, "passes": 0, "timeouts": 0}
                marked = []
                for index, spec in enumerate(plan["cases"]):
                    stem = prefix + f"/cases/{index:03d}"
                    observation = document(stem + "/result.json")
                    command = document(stem + "/command.json")
                    raw = logs(stem)
                    actual = actual_summary(raw)
                    negative = role == "parent" and spec["parent"] == "counterexample"
                    check(command == observation["command"] and observation["name"] == spec["name"]
                          and aggregate["cases"][index] == observation, role + f" exact identity {index}")
                    check(command["command"][0] == build["frozen_executable"]
                          and command["command"][1] == spec["name"]
                          and "--exact" in command["command"] and "--test-threads=1" in command["command"]
                          and spec["name"] in listed, role + f" exact frozen invocation {index}")
                    check(command["returncode"] == (101 if negative else 0) and not command["timed_out"]
                          and observation["passed"] is True, role + f" exact exit {index}")
                    expected = ("FAILED", "0", "1", "0", "0") if negative else ("ok", "1", "0", "0", "0")
                    check(actual is not None and actual[:5] == expected, role + f" raw exact count {index}")
                    counts["exact_executed"] += int(actual is not None)
                    counts["timeouts"] += int(command["timed_out"])
                    if negative:
                        check(bool(spec["marker"]) and spec["marker"] in raw
                              and observation["matched_marker"] == spec["marker"], role + f" exact marker {index}")
                        counts["expected_marked_failures"] += 1
                        marked.append({"name": spec["name"], "marker": spec["marker"]})
                    else:
                        counts["passes"] += 1
                report["arms"][role] = {**counts, "counterexamples": marked, "fresh": artifact["fresh"],
                    "actual_compile_source": artifact["target"]["src_path"], "target_dir": target,
                    "features": features, "profile": profile, "codegen": codegen,
                    "elf_receipt": build["elf"], "listed_tests": len(listed)}
            check(test_lists["parent"] == test_lists["candidate"], "paired full test lists")
            stem = args.mode + "/candidate/cluster-regression"
            regression = document(stem + "/result.json")
            actual = actual_summary(logs(stem))
            selected = [name for name in test_lists["candidate"] if "cluster::" in name]
            check(actual is not None and actual[:5] == ("ok", str(args.regression_count), "0", "0", "0")
                  and len(selected) == args.regression_count and selected == regression["selected_tests"],
                  "actual complete cluster substring regression")
            command = regression["command"]
            check(command["returncode"] == 0 and not command["timed_out"]
                  and command["command"][0] == result["runs"][args.mode + "/candidate"]["build"]["frozen_executable"],
                  "regression exit and executable")
            report["cluster_regression"] = {"passed": int(actual[1]) if actual else None,
                "failed": int(actual[2]) if actual else None, "ignored": int(actual[3]) if actual else None,
                "selected": len(selected), "cluster_namespace": sum(name.startswith("cluster::") for name in selected),
                "search_cluster_substring": sum(name.startswith("search_cluster::") for name in selected)}
    except Exception as error:
        errors.append(type(error).__name__ + ": " + str(error))

    report["passed"] = not errors
    report["errors"] = errors
    report["limits"] = [
        "The original artifact excludes ELF bytes: ELF digests are runner receipts; actual compilation and exact output are independently checked.",
        "Native Git trees/common oracles/production files are checked. Other source-input receipts are compared across arms. Full raw-file manifest checks are verified from original runner logs; additional native manifest binding requires --native-manifests.",
        "Optimized means O3/LTO-off/CGU128; this review makes no default ThinLTO, performance, deadline-successor or A-adapted acceptance claim.",
    ]
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({"audit": str(args.output), "passed": report["passed"], "mode": args.mode,
        "archive": report["archive"], "inventory": report.get("inventory"),
        "counts": {role: {key: value[key] for key in ["exact_executed", "expected_marked_failures", "passes", "timeouts", "fresh"]}
                   for role, value in report["arms"].items()},
        "regression": report.get("cluster_regression"), "errors": errors}, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())

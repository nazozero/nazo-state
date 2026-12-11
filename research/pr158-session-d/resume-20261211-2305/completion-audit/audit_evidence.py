#!/usr/bin/env python3
"""Independently inspect retained evidence. Never build or execute product code."""
import argparse
import ast
from collections import Counter
from datetime import datetime, timezone
import difflib
import hashlib
import json
from pathlib import Path
import re
import shlex
import subprocess
import zipfile

PARENT = "e87a0011000a51d958f6ed5e1c817c24e2a9faba"
CANDIDATE = "d5d228eece661e71526b4154a62ac390d3458260"
BASE = "1267f6822fb2c9bfd1eaec2fa6718b7966be413a"
TREES = {"parent": "cfcf69bb1b6d30200ec33f9b8e11e880e1bd67bf", "candidate": "158a4ff5f953822dd5df6d0c9a37b31086a3e5fc"}
SHA256 = "e04d2756765fbec0947de72317a7561cc3abbc209adcf0af5ac69b99f25985e4"
WORKFLOW = ".github/workflows/d-completion-count-correctness.yml"
REACTOR = "crates/nazo-state-server/src/reactor.rs"
MANIFEST = "docs/convergence/source-manifest.json"
FULL = ["default", "probabilistic", "research-uring", "sentinel", "timeseries", "vector"]
CORE = ["fixed-clock", "json", "key-watch", "persistence", "probabilistic", "search", "timeseries", "vector"]
TESTS = [("tcp", "protocol::lua_completions::eager_completion_ownership_preserves_normal_tcp_replies_and_reopen", 63), ("lua_runtime", "completion_owner_change_keeps_public_embedded_storage_and_functions", 4)]
checks = Counter()
errors = []


def check(value, category, label):
    checks[category] += 1
    if not value:
        errors.append({"category": category, "label": label})


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git_blob(data):
    return hashlib.sha1(b"blob " + str(len(data)).encode() + b"\0" + data).hexdigest()


def stamp(value):
    return datetime.fromisoformat(value)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--archive", required=True)
    parser.add_argument("--output", default=str(Path(__file__).resolve().parent))
    args = parser.parse_args()
    root = Path(args.output)
    root.mkdir(parents=True, exist_ok=True)

    def git(*words):
        return subprocess.run(["git", "-C", args.repository, *words], check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE).stdout

    def tree(ref):
        result = {}
        for record in git("ls-tree", "-rz", ref).split(b"\0"):
            if record:
                meta, path = record.split(b"\t", 1)
                mode, kind, object_id = meta.decode().split()
                result[path.decode()] = {"mode": mode, "kind": kind, "git_blob": object_id}
        return result

    raw_archive = Path(args.archive).read_bytes()
    check(len(raw_archive) == 5374803, "archive", "exact original ZIP size")
    check(sha(raw_archive) == SHA256, "archive", "exact original ZIP SHA256")
    metadata = json.loads((root / "api-metadata.json").read_text())
    artifacts = json.loads((root / "api-artifacts.json").read_text())["artifacts"]
    artifact = next(x for x in artifacts if x["id"] == 16532138940)
    check(artifact["digest"] == "sha256:" + SHA256 and artifact["size_in_bytes"] == len(raw_archive), "api", "GitHub artifact size/digest")
    check(metadata["run"]["id"] == 48806086882 and metadata["run"]["head_sha"] == CANDIDATE and metadata["run"]["conclusion"] == "success", "api", "exact run identity and conclusion")
    check(len(metadata["jobs"]) == 1 and metadata["jobs"][0]["id"] == 150056698072 and metadata["jobs"][0]["conclusion"] == "success", "api", "exact job identity and conclusion")

    tree_maps = {}
    for role, ref in [("parent", PARENT), ("candidate", CANDIDATE)]:
        check(git("rev-parse", ref + "^{tree}").decode().strip() == TREES[role], "git", role + " exact published tree")
        tree_maps[role] = tree(ref)
    candidate_commit_headers = git("cat-file", "-p", CANDIDATE).decode().split("\n\n", 1)[0]
    candidate_parents = [line[7:] for line in candidate_commit_headers.splitlines() if line.startswith("parent ")]
    check(candidate_parents == [PARENT], "git", "direct parent relation from commit bytes, independent of shallow traversal boundary")
    changed = sorted(p for p in tree_maps["parent"].keys() | tree_maps["candidate"].keys() if tree_maps["parent"].get(p) != tree_maps["candidate"].get(p))
    check(changed == [REACTOR, MANIFEST], "git", "only reactor and manifest change")
    base_map = tree(BASE)
    product_paths = [p for p in tree_maps["parent"] if (p.startswith("src/") or (p.startswith("crates/") and "/src/" in p) or p.endswith("Cargo.toml") or p == "Cargo.lock")]
    for p in product_paths:
        check(tree_maps["parent"][p] == base_map.get(p), "eager_base", p)

    commands = []
    executions = []
    signatures = {}
    profiles = {}
    sources = {}
    source_counts = {}
    supplemental = []
    source_manifests = {}
    generated = {}
    compiler_records = {}
    with zipfile.ZipFile(args.archive) as archive:
        names = archive.namelist()
        check(len(names) == len(set(names)) == 1072, "archive", "member count and unique paths")
        check(archive.testzip() is None, "archive", "all member CRCs")
        check(all(not Path(n).is_absolute() and ".." not in Path(n).parts for n in names), "archive", "member paths")

        def raw(name):
            return archive.read(name)

        def obj(name):
            return json.loads(raw(name))

        inventory = obj("inventory.json")
        missing = sorted(set(inventory) - set(names))
        check(missing == ["candidate/source/" + WORKFLOW, "parent/source/" + WORKFLOW], "archive", "explicit two missing hidden workflows")
        check(set(names) - set(inventory) == {"inventory.json"}, "archive", "no undocumented extra members")
        check(len(inventory) == 1073, "archive", "inventory count")
        for name, expected in inventory.items():
            if name in names:
                b = raw(name)
                check(len(b) == expected["bytes"], "inventory", name + " bytes")
                check(sha(b) == expected["sha256"], "inventory", name + " SHA256")

        comparison = obj("comparison.json")
        check(comparison["parent"] == PARENT and comparison["candidate"] == CANDIDATE and comparison["base"] == BASE, "source", "recorded immutable identities")
        for role, ref in [("parent", PARENT), ("candidate", CANDIDATE)]:
            roster = obj(role + "/sources.json")
            sources[role] = {}
            check(len(roster) == 484, "source", role + " source roster count")
            for path, expected in roster.items():
                member = role + "/source/" + path
                if member in names:
                    b = raw(member)
                else:
                    check(path == WORKFLOW, "source", "only workflow may use Git supplement")
                    b = git("show", ref + ":" + path)
                    destination = root / "supplemental" / role / "d-completion-count-correctness.yml"
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    destination.write_bytes(b)
                    supplemental.append({"role": role, "ref": ref, "source": "native git show frozen ref:path", "path": str(destination.relative_to(root)), "bytes": len(b), "sha256": sha(b), "was_in_original_zip": False})
                sources[role][path] = b
                check(len(b) == expected["bytes"], "source", role + ":" + path + " size")
                check(sha(b) == expected["sha256"], "source", role + ":" + path + " SHA256")
                check(git_blob(b) == tree_maps[role][path]["git_blob"], "git_source_blob", role + ":" + path)
            source_counts[role] = {"roster": len(roster), "original_snapshot_present": len(roster) - 1, "git_supplemental": 1}
            manifest = json.loads(sources[role][MANIFEST])
            source_manifests[role] = manifest
            check(len(manifest["files"]) == 2430, "manifest", role + " manifest row count")
            for path, b in sources[role].items():
                if path != MANIFEST:
                    check(manifest["files"].get(path) == {"bytes": len(b), "sha256": sha(b)}, "manifest", role + ":" + path)

            receipt = obj(role + "/receipt.json")
            check(receipt["sha"] == ref, "execution_identity", role + " receipt SHA")
            check(receipt.get("passed") is True and "error" not in receipt, "execution_identity", role + " gate finished without source/ELF guard error")
            check(raw(role + "/identity/stdout").decode().strip() == ref, "execution_identity", role + " raw checkout SHA")
            actual_tree_fields = raw(role + "/tree/stdout").decode().split()
            check(actual_tree_fields[:2] == [ref, TREES[role]], "execution_identity", role + " raw checkout SHA/tree")
            check("release: 1.100.0" in raw(role + "/rustc/stdout").decode(), "profile", role + " actual rustc 1.100.0")
            build = obj(role + "/build/command.json")
            check(all(x in build["argv"] for x in ["+1.100.0", "--all-features", "--locked", "--no-run", "-vv"]), "profile", role + " build flags")
            artifacts = []
            for line in raw(role + "/build/stdout").decode().splitlines():
                try:
                    value = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if isinstance(value, dict) and value.get("reason") == "compiler-artifact":
                    artifacts.append(value)
            check(len(artifacts) == 167, "cargo", role + " 167 actual artifacts")
            check(artifacts == obj(role + "/cargo-artifacts.json"), "cargo", role + " recorded artifacts equal parsed raw Cargo stdout")
            signatures[role] = Counter()
            feature_rosters = {}
            profile_roster = Counter()
            for item in artifacts:
                target = item["target"]
                package_identity = item["package_id"].rsplit("#", 1)[-1]
                package_name = package_identity.split("@", 1)[0] if "@" in package_identity else Path(item["manifest_path"]).parent.name
                sig = {"package_name": package_name, "name": target["name"], "kind": target["kind"], "crate_types": target["crate_types"], "features": item["features"], "profile": item["profile"]}
                signatures[role][json.dumps(sig, sort_keys=True)] += 1
                feature_rosters.setdefault(package_name, []).append(item["features"])
                profile = item["profile"]
                profile_roster[(profile["debuginfo"], ",".join(target["kind"]))] += 1
                check(profile["opt_level"] == "0" and profile["debug_assertions"] and profile["overflow_checks"], "profile", role + " actual artifact " + target["name"])
                check(profile["debuginfo"] in [0, 1], "profile", role + " retained artifact debug level " + target["name"])
                if package_name == "nazo-state-server":
                    check(profile["debuginfo"] == (0 if target["kind"] == ["custom-build"] else 1), "profile", role + " actual server debug level " + target["name"])
            check(dict(profile_roster) == {(0, "lib"): 15, (0, "custom-build"): 25, (1, "lib"): 116, (0, "proc-macro"): 8, (1, "bin"): 1, (1, "test"): 2}, "profile", role + " full raw Cargo debug-level distribution")
            for package, features in [("nazo-state-server", FULL), ("nazo-state", CORE), ("omnilua", ["coroutine", "debug"]), ("lua-stdlib", ["coroutine", "debug"])]:
                check(package in feature_rosters, "features", role + " package present " + package)
                check(all(x == features for x in feature_rosters.get(package, [])), "features", role + " actual features " + package)

            actual = obj(role + "/actual-compiler-commands.json")
            raw_commands = []
            for line in raw(role + "/build/stderr").decode().splitlines():
                stripped = line.strip()
                if stripped.startswith("Running `") and stripped.endswith("`"):
                    raw_commands.append(shlex.split(stripped[len("Running `"):-1]))
            check(len(actual) == 4, "compiler", role + " four target rustc commands")
            build_identity = obj(role + "/build-identity.json")
            check(build_identity == receipt["build"], "compiler", role + " matching build identity receipts")
            server_executables = [a["executable"] for a in artifacts if a["target"]["name"] == "nazo-state-server" and a["target"]["kind"] == ["bin"]]
            check(server_executables == [build_identity["server_binary"]["path"]], "elf_binding", role + " bound server is actual Cargo binary artifact")
            check(sorted(b["test_target"] for b in build_identity["test_server_bindings"]) == ["lua_runtime", "tcp"] and all(b["server"] == build_identity["server_binary"] for b in build_identity["test_server_bindings"]), "elf_binding", role + " both test bindings retain same server ELF identity")
            compiler_records[role] = []
            for argv in actual:
                check(argv in raw_commands, "compiler", role + " exact compiler argv in verbose raw log")
                codegen = {}
                for i, item in enumerate(argv):
                    option = argv[i + 1] if item == "-C" else item[2:] if item.startswith("-C") else None
                    if option:
                        key, _, value = option.partition("=")
                        codegen[key] = value
                check(codegen.get("opt-level", "0") == "0" and codegen.get("debuginfo") == "1" and codegen.get("lto") == "off" and codegen.get("codegen-units") == "128", "compiler", role + " actual rustc profile")
                name = argv[argv.index("--crate-name") + 1]
                if "--test" in argv:
                    binding = "CARGO_BIN_EXE_nazo-state-server=" + build_identity["server_binary"]["path"]
                    check(binding in argv, "elf_binding", role + " " + name + " actual server binding")
                compiler_records[role].append({"crate_name": name, "test": "--test" in argv, "codegen": codegen, "argv_sha256": sha(json.dumps(argv).encode())})
            profiles[role] = {"cargo_artifacts": len(artifacts), "server_features": FULL, "core_features": CORE, "artifact_debug_levels": [{"debuginfo": key[0], "kind": key[1], "count": count} for key, count in sorted(profile_roster.items())], "environment": receipt["environment"], "server_binary_runner_record": build_identity["server_binary"]}
            generated[role] = {}
            for path, expected in receipt["generated_sources"].items():
                b = raw(role + "/generated-source/" + path)
                check({"bytes": len(b), "sha256": sha(b)} == expected, "generated", role + " " + path)
                generated[role][Path(path).name] = expected
            check(len(generated[role]) == 3, "generated", role + " three generated catalogs")

            for index, (target, name, filtered) in enumerate(TESTS, 1):
                prefix = role + "/test-" + str(index)
                cmd = obj(prefix + "/command.json")
                text = raw(prefix + "/stdout").decode()
                test = receipt["tests"][index - 1]
                check(cmd["argv"] == [test["elf"]["path"], name, "--exact", "--nocapture", "--test-threads=1", "--color=never"], "test", prefix + " exact actual argv")
                check(test["artifact"] in artifacts and test["artifact"]["executable"] == cmd["argv"][0], "elf_binding", prefix + " actual Cargo executable to invocation")
                check(test["name"] == name and test["target"] == target and test["elf"]["bytes"] > 0 and re.fullmatch(r"[a-f0-9]{64}", test["elf"]["sha256"]), "elf_binding", prefix + " selected test ELF runner record")
                check(text.count("running 1 test") == 1 and text.count("test " + name + " ... ok") == 1, "test", prefix + " unique named execution")
                pattern = r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; " + str(filtered) + r" filtered out; finished in ([0-9.]+)s"
                match = re.search(pattern, text)
                check(match is not None and float(match.group(1)) > 0, "test", prefix + " actual summary")
                check(raw(prefix + "/stderr") == b"", "test", prefix + " empty stderr")
                listing = raw(role + "/list-" + str(index) + "/stdout").decode()
                listed = [line[:-6] for line in listing.splitlines() if line.endswith(": test")]
                check(len(listed) == filtered + 1 and len(set(listed)) == len(listed) and name in listed, "test", prefix + " matching actual test binary listing")
                executions.append({"role": role, "name": name, "target": target, "passed": 1, "failed": 0, "ignored": 0, "filtered": filtered, "stdout_seconds": float(match.group(1)) if match else None, "started": cmd["started"], "finished": cmd["finished"], "test_elf_runner_record": test["elf"], "server_elf_runner_record": build_identity["server_binary"]})

        check(signatures["parent"] == signatures["candidate"], "cargo", "all normalized compiler signatures equal across arms")
        check(generated["parent"] == generated["candidate"], "generated", "all generated catalogs identical")
        check(sources["parent"].keys() == sources["candidate"].keys(), "source", "same source roster")
        snapshot_changes = sorted(p for p in sources["parent"] if sources["parent"][p] != sources["candidate"][p])
        check(snapshot_changes == [REACTOR, MANIFEST], "source", "only two changed actual source snapshots")
        pm, cm = source_manifests["parent"], source_manifests["candidate"]
        check(pm.keys() == cm.keys() and all(pm[k] == cm[k] for k in pm if k != "files"), "manifest", "manifest metadata unchanged")
        check(sorted(p for p in pm["files"].keys() | cm["files"].keys() if pm["files"].get(p) != cm["files"].get(p)) == [REACTOR], "manifest", "only reactor manifest row changed")

        before = sources["parent"][REACTOR].decode()
        after = sources["candidate"][REACTOR].decode()
        difference = list(difflib.unified_diff(before.splitlines(True), after.splitlines(True), fromfile=PARENT + "/reactor.rs", tofile=CANDIDATE + "/reactor.rs", n=3))
        additions = sum(line.startswith("+") and not line.startswith("+++") for line in difference)
        deletions = sum(line.startswith("-") and not line.startswith("---") for line in difference)
        check((additions, deletions) == (10, 1), "production_delta", "exact reactor +10/-1")
        restored = after.replace("    let mut script_pending = 0usize;\n", "", 1)
        restored = restored.replace("        let completed = if script_pending == 0 {\n            Vec::new()\n        } else {\n            script_completions.take()\n        };\n        for finished in completed {\n            script_pending -= 1;", "        for finished in script_completions.take() {", 1)
        restored = restored.replace("                    free.push(index);\n                } else {\n                    script_pending += 1;\n", "                    free.push(index);\n", 1)
        check(restored == before, "production_delta", "three independent inverse edits exactly restore parent")
        (root / "production.diff").write_text("".join(difference))

        for name in names:
            if name.endswith("/command.json"):
                cmd = obj(name)
                prefix = name[:-len("command.json")]
                check(sha(raw(prefix + "stdout")) == cmd["stdout_sha256"] and sha(raw(prefix + "stderr")) == cmd["stderr_sha256"], "command", name + " raw output digests")
                check(cmd["exit_code"] == 0 and not cmd["timed_out"], "command", name + " status")
                check(stamp(cmd["finished"]) >= stamp(cmd["started"]), "command", name + " monotonic interval")
                commands.append({"path": name, "argv": cmd["argv"], "started": cmd["started"], "finished": cmd["finished"], "exit_code": cmd["exit_code"], "timed_out": cmd["timed_out"]})
        check(stamp(executions[1]["finished"]) < stamp(obj("candidate/build/command.json")["started"]), "ordering", "parent exact tests complete before candidate build")
        check(stamp(executions[0]["finished"]) <= stamp(executions[1]["started"]) and stamp(executions[2]["finished"]) <= stamp(executions[3]["started"]), "ordering", "test invocations do not overlap")
        check(not any("revert" in c["path"] or "counter" in c["path"] for c in commands), "scope", "this run contains positive comparisons, no production rollback experiment")

        common_path = "tools/redis_compat/completion_count_gate/common.py"
        common = sources["candidate"][common_path].decode()
        lines = common.splitlines(keepends=True)
        functions = {node.name: "".join(lines[node.lineno - 1:node.end_lineno]).encode() for node in ast.parse(common).body if isinstance(node, ast.FunctionDef)}
        provenance = json.loads(sources["candidate"]["tools/redis_compat/completion_count_gate/common-provenance.json"])
        check(provenance == comparison["common_provenance"], "tool_provenance", "frozen helper provenance")
        for name, expected in provenance["copied_functions"].items():
            check(sha(functions[name]) == expected, "tool_provenance", "retained AST function " + name)

        gate = sources["candidate"]["tools/redis_compat/completion_count_gate/run.py"].decode()
        for guard in ["if digest(binary['path']) != binary['sha256'] or digest(identity['server_binary']['path']) != identity['server_binary']['sha256']:", "if any(digest(source / path) != value['sha256'] for path, value in retained.items()):", "raise RuntimeError('source changed during the build or execution')", "raise RuntimeError('executed test or server ELF changed during the gate')"]:
            check(guard in gate, "tool_provenance", "frozen runtime guard: " + guard)

        tcp = sources["candidate"]["crates/nazo-state-server/tests/protocol/lua_completions.rs"].decode()
        embedded = sources["candidate"]["crates/nazo-state-server/tests/lua_runtime.rs"].decode().split("\n#[test]", 2)[1]
        required_tcp = ['for version in [RespVersion::Resp2, RespVersion::Resp3]', 'for mode in [None, Some("write"), Some("sync")]', 'for round in 0..4', 'let mut clients = (0..4)', 'assert_eq!(actual, expected);', 'b"SHUTDOWN", b"NOW"', 'status.code(), Some(0)', 'shutdown_normally(server, version);', 'shutdown_normally(reopened, version);', 'let reopened = Server::start_mode(path, mode)', 'b"FCALL", b"owned", b"1", b"owned/0"', 'b"*2\\r\\n:13\\r\\n$2\\r\\n13\\r\\n"']
        for requirement in required_tcp:
            check(requirement in tcp, "scope", "public TCP assertion: " + requirement)
        for requirement in ['for version in [RespVersion::Resp2, RespVersion::Resp3]', 'ByteStore::new(4)', 'EmbeddedCommands::memory(&memory)', 'EmbeddedCommands::write(&write)', 'EmbeddedCommands::sync(&sync)', 'drop(write)', 'drop(sync)', 'b"MGET", b"eval", b"function"']:
            check(requirement in embedded, "scope", "public Embedded assertion: " + requirement)
        fixture = sources["candidate"]["crates/nazo-state-server/tests/tcp.rs"].decode()
        check('Command::new(env!("CARGO_BIN_EXE_nazo-state-server"))' in fixture and 'set_read_timeout(Some(Duration::from_secs(5)))' in fixture, "scope", "real bound server spawn and bounded TCP reads")

    receipt = {
        "schema": "pr158.completion-evidence.new-environment-independent-audit.v1",
        "audited_at_utc": datetime.now(timezone.utc).isoformat(),
        "current_environment_recalculation": True,
        "checks": sum(checks.values()), "checks_by_category": dict(checks), "errors": errors,
        "scoped_evidence_verified": not errors,
        "original_zip_inventory_complete": False,
        "missing_original_members": missing,
        "supplemental_git_evidence": supplemental,
        "archive": {"path": str(Path(args.archive).resolve()), "bytes": len(raw_archive), "sha256": sha(raw_archive), "members": 1072, "indexed_members_verified": 1071, "inventory_entries": 1073},
        "source": {"parent": PARENT, "candidate": CANDIDATE, "base": BASE, "trees": TREES, "changed_files": changed, "actual_source_rosters": source_counts, "production_additions": additions, "production_deletions": deletions, "eager_base_product_paths_checked": len(product_paths), "manifest_rows_each": 2430, "historical_manifest_payloads_rehashed": False, "manifest_scope": "All archived build source inputs rehashed to manifest and frozen Git blob IDs; unchanged historical evidence payloads outside archived inputs were not downloaded or rehashed."},
        "profile_and_runner_records": profiles,
        "actual_compiler_commands_summary": compiler_records,
        "executions": executions,
        "commands": commands,
        "coverage": {"tcp_initial_servers_per_arm": 6, "tcp_normal_reopens_per_arm": 4, "tcp_restored_function_invoked": True, "embedded_normal_reopens_per_arm": 4, "embedded_restored_function_invoked": False, "protocols": [2, 3], "storage_modes": ["Memory", "Write", "Sync"], "pending_gt_one_observed": False, "completion_batch_gt_one_observed": False, "dispatch_rejection_worker_panic_registration_failure_observed": False, "product_rollback_counterexample_executed": False, "crash_or_power_loss_executed": False},
        "limitations": ["Original archive lacks exactly two hidden workflow files; separate Git supplemental copies do not repair the original upload retroactively.", "ELF bodies absent: runner records and raw compiler/executable binding are cross-checked, not locally rehashed.", "Raw outputs give named test results, not per-server PIDs or RESP journals; detailed positive coverage derives from frozen reachable assertions plus executed passes.", "No observed pending count or completion batch cardinality; overlapping sockets are not that observation.", "No production-failure injection, performance, CPU/RSS/P99, ThinLTO, latest A integration, cross-platform or power-loss conclusion.", "Old 12,983-check audit is inherited context only; this receipt reports its own fresh checks and narrower historical-manifest payload scope.", "Only Python/Git/archive/API reads executed by this audit; no Rust/product/test/performance workload."],
    }
    (root / "receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({"checks": receipt["checks"], "errors": errors, "scoped_evidence_verified": not errors, "missing_original_members": missing, "executed_tests": len(executions), "commands": len(commands), "actual_source_files_each": 484, "production_delta": [additions, deletions]}, ensure_ascii=False))
    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())

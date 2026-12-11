"""Independent Hot24 exact source, actual compiler and retained ELF bindings.

Uses the previously reviewed native Git Objects helper through an injected
instance. Imports no producer or benchmark module and executes no product.
"""
import datetime as dt
import json
import posixpath
from pathlib import PurePosixPath
import re
import tomllib

from hot_evidence_v1 import decode_json, need, sha

BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
MEASUREMENT = "29da91b047ee113be2d4ee661a7c3764e0109b0e47e32caad89763311217f35e"
CONTRACT_SHA = "f4295bb1dfc0665bbbe9d33c5c9f2d68fddea5fe34b09ebda70010aa5d7265c6"
PREFIX = "research/pr158-session-g/ts-bind-hot-study-20261211/"
DRIVER_FLAGS = ["--edition=2024", "-C", "opt-level=3", "-C", "lto=thin", "-C", "codegen-units=1", "-C", "debuginfo=1", "-C", "debug-assertions=off"]
ROLES = {"baseline": {"native-driver", "commands-driver", "wire-driver", "network-driver", "server"},
         "candidate": {"native-driver", "commands-driver", "server"}}
PRODUCTS = {"baseline": BASE, "candidate": CANDIDATE}
TARGETS = {
    "core": ("nazo_state", "lib", "src/lib.rs", "Cargo.toml"),
    "service-library": ("nazo_state_server", "lib", "crates/nazo-state-server/src/lib.rs", "crates/nazo-state-server/Cargo.toml"),
    "server": ("nazo-state-server", "bin", "crates/nazo-state-server/src/main.rs", "crates/nazo-state-server/Cargo.toml"),
}


def codegen(argv):
    options, cfg, outdirs = [], [], []
    for i, value in enumerate(argv):
        if value == "-C":
            need(i + 1 < len(argv), "complete actual -C option")
            options.append(argv[i + 1])
        elif value.startswith("-C") and len(value) > 2:
            options.append(value[2:])
        elif value == "--cfg":
            cfg.append(argv[i + 1])
        elif value.startswith("--cfg="):
            cfg.append(value.split("=", 1)[1])
        elif value == "--out-dir":
            outdirs.append(argv[i + 1])
        elif value.startswith("--out-dir="):
            outdirs.append(value.split("=", 1)[1])
    effective = {}
    for option in options:
        if "=" in option:
            key, value = option.split("=", 1)
        else:
            need(option in ("debug-assertions", "overflow-checks", "lto", "linker-plugin-lto",
                            "embed-bitcode", "prefer-dynamic", "no-prepopulate-passes"),
                 "unsupported bare actual codegen option cannot be ignored")
            key, value = option, "yes"
        effective[key] = value
    features = {json.loads(x.split("=", 1)[1]) for x in cfg if x.startswith("feature=")}
    return options, effective, cfg, features, outdirs


def stripped_taskset(argv):
    return argv[3:] if argv[:2] == ["taskset", "-c"] else argv


class Sources:
    def __init__(self, evidence, objects, identity):
        self.e, self.o, self.identity = evidence, objects, identity
        self.checks = 0
        self.report = dict(complete=False, study_verified=False, builds={}, aliases={}, unknown=[])
        self.commands = {}
        self.output_root = self.work = self.study_root = None
        self.cfg = None
        self.original_maps = {}

    def check(self, value, label):
        self.checks += 1
        need(value, label)

    def member(self, path):
        p = PurePosixPath(path)
        root = PurePosixPath(self.output_root)
        self.check(p.is_absolute() and ".." not in p.parts and p.is_relative_to(root), "exact original output-relative evidence path")
        return p.relative_to(root).as_posix()

    def command(self, folder, *, expected=None, cwd=None, success=True, own_group=None):
        start = self.e.json(folder + "/command.json")
        done = self.e.json(folder + "/completion.json")
        for key, value in start.items():
            self.check(done.get(key) == value, "unaltered original command fields: " + folder + "/" + key)
        self.check(type(done["pid"]) is int and done["pid"] > 0
                   and done["ended_ns"] >= done["started_ns"], "actual command PID/monotonic completion")
        if success:
            self.check(done["exit_code"] == 0 and done.get("timed_out", False) is False, "actual successful command: " + folder)
        if expected is not None:
            self.check(stripped_taskset(done["argv"]) == expected, "exact original argv: " + folder)
        if cwd is not None:
            self.check(done["cwd"] == cwd, "exact command cwd: " + folder)
        if own_group is not None:
            self.check(done["own_process_group"] is own_group, "actual command group ownership")
            if own_group:
                self.check(done["inherited_process_group"] is None, "outer group is not silently inherited")
            else:
                self.check(type(done["inherited_process_group"]) is int and done["inherited_process_group"] > 0,
                           "inner Git/compiler belongs to actual build stage process group")
                parts = folder.split("/")
                self.check(len(parts) >= 3 and parts[0] == "builds" and parts[1] in PRODUCTS,
                           "inner process is a declared original build command")
                parent = self.commands["commands/build-" + parts[1]]
                self.check(done["inherited_process_group"] == parent["pid"],
                           "inner build inherited process group equals actual outer build PID")
                self.check(parent["started_ns"] <= done["started_ns"] <= done["ended_ns"] <= parent["ended_ns"],
                           "inner build command lifetime is contained by its actual outer build interval")
        self.commands[folder] = done
        return done

    def study(self):
        identity = self.identity
        active, prepared = identity["active_sha"], identity["prepared_sha"]
        self.o.prepare_digests((active, prepared, BASE, CANDIDATE))
        self.check(self.o.git("rev-parse", active + "^{tree}").decode().strip() == identity["active_tree"]
                   and self.o.git("rev-parse", prepared + "^{tree}").decode().strip() == identity["prepared_tree"], "frozen published active/prepared Git trees")
        self.check(self.o.git("rev-parse", active + "^").decode().strip() == prepared
                   and self.o.git("rev-parse", prepared + "^").decode().strip() == identity["prepared_parent"], "exact published study chain, no local SHA substitution")
        source = self.e.json("study-source.json")
        original = self.o.receipt(source, active)
        self.check(source["ignored_files"] == [] and PurePosixPath(source["path"]).is_absolute(), "clean complete original study source without ignored inputs")
        self.study_root = source["path"]
        contract_body = self.o.blob(active, PREFIX + "contract.json")
        self.check(sha(contract_body) == CONTRACT_SHA, "frozen corrected-source full contract body")
        self.cfg = decode_json(contract_body)
        self.check(self.e.json("measurement-contract.json") == self.cfg, "normalized archived measurement contract is exact original source")
        self.check(sha(json.dumps(self.cfg["measurement"], sort_keys=True, separators=(",", ":")).encode())
                   == self.cfg["measurement_sha256"] == MEASUREMENT, "frozen numerical/roster measurement unchanged")
        auth = self.e.json("authorization.json")
        self.check(auth == decode_json(self.o.blob(active, PREFIX + "authorization.json")), "exact published activation body")
        self.check(auth["execution_enabled"] is True and auth["baseline"] == BASE and auth["candidate"] == CANDIDATE
                   and auth["measurement_sha256"] == MEASUREMENT and auth["prepared_commit"] == prepared,
                   "correct source pair, measurement and actual prepared authorization")
        self.check(auth["runtime_sources"] == identity["runtime_sources"] and len(auth["runtime_sources"]) == 12,
                   "actual runtime set equals separately frozen reviewed map")
        for path, expected in identity["runtime_sources"].items():
            self.check(original[path]["sha256"] == expected, "actual original runtime body: " + path)
        self.check(len(auth["independent_reviews"]) >= 2 and len({r["reviewer"] for r in auth["independent_reviews"]}) >= 2,
                   "two distinct source-review identities")
        for review in auth["independent_reviews"]:
            body = self.o.blob(active, review["path"])
            value = decode_json(body)
            self.check(sha(body) == review["sha256"] and value["blocking_findings"] == []
                       and value["runtime_sources"] == identity["runtime_sources"], "exact-body reviewed runtime acceptance")
        self.check(self.o.git("rev-parse", CANDIDATE + "^").decode().strip() == BASE, "independent direct-parent product pair")
        self.report.update(study_verified=True, source_commit=active, source_tree=identity["active_tree"],
                           study_files=len(original), prepared_sha=prepared, measurement_sha256=MEASUREMENT)
        return self.cfg

    def output_paths(self):
        launch = self.e.json("commands/build-baseline/command.json")
        argv = stripped_taskset(launch["argv"])
        self.check(len(argv) == 10 and argv[1] == self.study_root + "/" + PREFIX + "build.py"
                   and argv[2] == "--repo" and argv[3] == self.study_root and argv[4] == "--output"
                   and argv[6] == "--work" and argv[8:] == ["--arm", "baseline"], "source-bound actual first build invocation")
        self.output_root, self.work = argv[5], argv[7]
        roots = [PurePosixPath(x) for x in (self.output_root, self.work, self.study_root)]
        self.check(all(p.is_absolute() and ".." not in p.parts for p in roots)
                   and all(a != b and not a.is_relative_to(b) and not b.is_relative_to(a)
                           for i,a in enumerate(roots) for b in roots[i+1:]), "distinct external source/work/evidence roots")
        self.report.update(output_root=self.output_root, work_root=self.work, study_root=self.study_root)

    def inherited(self):
        actual = self.e.json("inherited-sources.json")
        declarations = self.cfg["inheritance"]
        self.check(set(actual) == set(declarations), "entire frozen helper source roster")
        local = set()
        for role, declared in declarations.items():
            row = actual[role]
            for field, value in declared.items():
                self.check(row[field] == value, "actual inherited field: " + role + "/" + field)
            raw = self.o.blob(declared["commit"], declared["path"])
            self.check(row["bytes"] == len(raw) and row["sha256"] == sha(raw), "actual original helper Git bytes: " + role)
            path = PurePosixPath(row["local_path"])
            self.check(path.is_absolute() and ".." not in path.parts and path.is_relative_to(PurePosixPath(self.work) / "inherited")
                       and str(path) not in local, "collision-free inherited helper destination")
            local.add(str(path))
        self.helpers = actual
        preflight = self.command("source-preflight-command", cwd=self.study_root, own_group=True)
        argv = stripped_taskset(preflight["argv"])
        self.check(argv[1:] == [self.study_root + "/" + PREFIX + "preflight.py", "--repo", self.study_root,
                               "--output", self.output_root + "/source-preflight.json"], "actual source preflight arguments")
        report = self.e.json("source-preflight.json")
        self.check(report["passed"] is True and report["executed_product"] is False and report["measured"] is False,
                   "actual pure source preflight completed before builds")
        self.check(report["preflight_sha256"] == self.identity["runtime_sources"][PREFIX + "preflight.py"], "source preflight exact executed body")
        proof = decode_json(self.o.blob(self.identity["active_sha"], PREFIX + "source-bound-proof.json"))
        self.report["source_bound_proof"] = proof
        # The complete original source map below binds every proof input; its
        # concrete single-Put/batch bound is recomputed in the outer model tests.
        self.report["inherited_helpers"] = actual

    def actual_compiler(self, arm, role, state, cargo, receipts):
        name, kind, rust_source, manifest = TARGETS[role]
        source_root, target_root = self.work + "/source", self.work + "/target"
        expected_source, expected_manifest = source_root + "/" + rust_source, source_root + "/" + manifest
        self.check(cargo["target"]["name"] == name and kind in cargo["target"]["kind"]
                   and cargo["target"]["src_path"] == expected_source and cargo["manifest_path"] == expected_manifest,
                   "actual Cargo artifact binds exact original product source and manifest")
        candidates = []
        for path, value in receipts.items():
            args = value["argv"]
            if "--crate-name" not in args or args[args.index("--crate-name") + 1] != name.replace("-", "_") or "--test" in args:
                continue
            sources = [x for x in args[1:] if x.endswith(".rs")]
            if len(sources) == 1 and posixpath.normpath(posixpath.join(value["cwd"], sources[0])) == expected_source:
                candidates.append((path, value))
        self.check(len(candidates) == 1, "one exact actual rustc invocation: " + arm + "/" + role)
        path, value = candidates[0]
        args = value["argv"]
        self.check(args[0] == state["toolchain"]["path"] and PurePosixPath(value["cwd"]).is_absolute()
                   and PurePosixPath(value["cwd"]).is_relative_to(PurePosixPath(source_root)), "actual pinned rustc and source cwd")
        options, effective, cfg, features, outdirs = codegen(args)
        for key, wanted in (("opt-level", "3"), ("codegen-units", "1"), ("debuginfo", "1")):
            self.check(effective.get(key) == wanted, "actual last-effective default release option: " + key)
        if role == "server":
            self.check(effective.get("lto") == "thin", "actual linked service thin LTO")
        self.check(effective.get("debug-assertions", "off") in ("off", "no", "false"), "actual release debug assertions disabled")
        wanted = self.cfg["products"]["core_features_exact_for_server_dependency" if role == "core" else "server_features_exact_default"]
        self.check(features == set(wanted), "exact complete default feature closure")
        profile = cargo["profile"]
        self.check(profile["opt_level"] == "3" and profile["debuginfo"] == 1
                   and profile["debug_assertions"] is False and profile["test"] is False, "Cargo's actual release profile agrees")
        env = value["environment"]
        self.check(env["CARGO_TARGET_DIR"] == target_root and not any(
            k.startswith("CARGO_PROFILE_") or k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_BOOTSTRAP") for k in env), "no hidden profile/flag override")
        self.check(len(outdirs) == 1 and PurePosixPath(outdirs[0]).is_absolute()
                   and PurePosixPath(outdirs[0]).is_relative_to(PurePosixPath(target_root) / "release")
                   and not any(x == "-o" or x.startswith("-o=") for x in args), "actual release emission path without layout assumptions")
        extra = effective.get("extra-filename", "")
        self.check(extra == "" or re.fullmatch("-[0-9a-f]+", extra), "actual Cargo output suffix")
        emitted = str(PurePosixPath(outdirs[0]) / (("lib" if kind == "lib" else "") + name.replace("-", "_") + extra + (".rlib" if kind == "lib" else "")))
        if kind == "lib":
            files = [x for x in cargo["filenames"] if x.endswith(".rlib")]
            self.check(len(files) == 1, "one original Cargo library output")
            output = files[0]
        else:
            output = cargo["executable"]
            self.check(output in cargo["filenames"], "actual Cargo linked ELF path")
        self.check(PurePosixPath(output).is_absolute() and PurePosixPath(output).is_relative_to(PurePosixPath(target_root) / "release"), "original Cargo output under same target")
        summary = state["compiler_receipts"][role]
        self.check(self.member(summary["receipt"]) == path
                   and {k: summary[k] for k in ("bytes", "sha256")} == {k: self.e.body(path)[k] for k in ("bytes", "sha256")}, "recorded compiler selector binds actual original receipt bytes")
        binding = summary["source_binding"]
        expected_binding = dict(role=role, actual_cwd=value["cwd"], source_root=source_root,
                                actual_source=expected_source, original_manifest=expected_manifest,
                                target_root=target_root, actual_out_dir=outdirs[0])
        for field, wanted_value in expected_binding.items():
            self.check(binding[field] == wanted_value, "independently reconstructed compiler/source binding: " + field)
        proof = binding["output"]
        self.check(proof["actual_rustc_output"] == emitted and proof["cargo_output"] == output
                   and proof["actual_body"] == proof["cargo_body"] and type(proof["same_inode"]) is bool,
                   "source-bound actual rustc emission and Cargo body identity")
        # The frozen producer records every raw -C option above, but its
        # derived effective view keeps only options containing '='. Rebuild
        # that exact representation independently. All actual profile gates
        # above still use the full last-effective map, including bare booleans.
        producer_effective = dict(option.split("=", 1) for option in options if "=" in option)
        self.check(summary["actual_codegen_options"] == options and summary["effective_codegen"] == producer_effective
                   and summary["actual_cfg"] == cfg and summary["exact_features"] == sorted(features)
                   and summary["resolved_source"] == expected_source and summary["linked"] is (role == "server"),
                   "producer compiler view agrees with independent original argv parse")
        return proof["cargo_body"]

    def build(self, arm):
        folder, expected_sha = "builds/" + arm, PRODUCTS[arm]
        state = self.e.json(folder + "/manifest.json")
        self.check(state["schema"] == "pr158.g.ts-hot.default-build.v1" and state["complete"] is True
                   and state["arm"] == arm and state["sha"] == state["source"] == expected_sha,
                   "actual completed exact arm build")
        outer = self.command("commands/build-" + arm, cwd=self.study_root, own_group=True)
        args = stripped_taskset(outer["argv"])
        self.check(args[1:] == [self.study_root + "/" + PREFIX + "build.py", "--repo", self.study_root,
                               "--output", self.output_root, "--work", self.work, "--arm", arm], "same-path source-bound build stage")
        active, target = self.work + "/source", self.work + "/target"
        self.command(folder + "/checkout", expected=["git", "worktree", "add", "--detach", active, expected_sha], cwd=self.study_root, own_group=False)
        before, after = self.e.json(folder + "/original-source.json"), self.e.json(folder + "/source-after-build.json")
        self.original_maps[arm] = self.o.receipt(before, expected_sha)
        self.check(before == after and before["path"] == active and before["ignored_files"] == [], "complete original source unchanged before/after build, including ignored inputs")
        self.check(state["tree"] == before["tree"] == self.cfg["products"][arm]["tree"], "actual arm original tree")
        original_manifest = self.o.blob(expected_sha, "docs/convergence/source-manifest.json")
        self.check(self.e.read(folder + "/original-source-manifest.json") == original_manifest, "unmodified exact original source manifest body")
        manifest = self.command(folder + "/original-manifest-check", cwd=active, own_group=False)
        self.check(manifest["argv"][1:] == ["tools/source_manifest.py", "check"], "original manifest gate actually executed")
        release = tomllib.loads(self.o.blob(expected_sha, "Cargo.toml").decode())["profile"]["release"]
        self.check(release.get("opt-level", 3) == 3 and release["lto"] == "thin" and release["codegen-units"] == 1 and release["debug"] == 1,
                   "unchanged genuine default root release profile")
        self.check("release: 1.100.0\n" in state["toolchain"]["version"]
                   and "host: x86_64-unknown-linux-gnu\n" in state["toolchain"]["version"]
                   and state["cargo"].startswith("cargo 1.100.0 "), "actual pinned compiler/Cargo version")
        cargo_command = self.command(folder + "/cargo-build", expected=["cargo", "+1.100.0", "build", "--release", "--locked", "-p", "nazo-state-server", "--lib", "--bin", "nazo-state-server", "--message-format=json-render-diagnostics", "-j", "2"], cwd=active, own_group=False)
        env = cargo_command["environment"]
        self.check(env.get("CARGO_TARGET_DIR") == target
                   and env.get("RUSTC_WORKSPACE_WRAPPER") == self.helpers["default_release_observer"]["local_path"]
                   and env.get("G_RUSTC_RECEIPTS") == self.output_root + "/" + folder + "/rustc-argv"
                   and not any(k.startswith("CARGO_PROFILE_") or k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER") for k in env),
                   "original actual Cargo environment has only declared observation/target settings")
        artifacts = []
        for line in self.e.read(folder + "/cargo-build/stdout.log").splitlines():
            try:
                value = decode_json(line)
            except (ValueError, AssertionError):
                continue
            if isinstance(value, dict) and value.get("reason") == "compiler-artifact":
                artifacts.append(value)
        self.check(artifacts == state["cargo_artifacts"], "all actual original Cargo JSON artifacts retained unchanged")
        receipts = {path: self.e.json(path) for path in self.e.names if path.startswith(folder + "/rustc-argv/") and path.endswith(".json")}
        proof_bodies = {}
        for role, (name, kind, _, _) in TARGETS.items():
            choices = [x for x in artifacts if x["target"]["name"] == name and kind in x["target"]["kind"]]
            self.check(len(choices) == 1, "one original selected Cargo target: " + role)
            proof_bodies[role] = self.actual_compiler(arm, role, state, choices[0], receipts)
        for library, role in (("nazo_state", "core"), ("nazo_state_server", "service-library")):
            value = state["libraries"][library]
            self.check({k: value[k] for k in ("bytes", "sha256")} == proof_bodies[role]
                       and value["path"] == state["compiler_receipts"][role]["source_binding"]["output"]["cargo_output"], "direct-driver original library/body receipt linkage")
        self.check(set(state["binaries"]) == ROLES[arm], "entire required actual ELF alias roster")
        dependency_dirs = sorted({str(PurePosixPath(f).parent) for x in artifacts for f in x["filenames"]})
        for role, binary in state["binaries"].items():
            self.check(binary["source_arm"] == arm and binary["role"] == role
                       and binary["retained_body"] == "bodies/" + binary["sha256"]
                       and binary["path"] == self.output_root + "/" + binary["retained_body"], "content-addressed actual ELF alias")
            body = self.e.body(binary["retained_body"])
            self.check(body["first4_hex"] == "7f454c46"
                       and {k: body[k] for k in ("bytes", "sha256")} == {k: binary[k] for k in ("bytes", "sha256")}
                       and binary["execution_stat"]["size"] == binary["bytes"], "actual retained ELF body, not a receipt-only fallback")
            if role == "server":
                self.check({k: binary[k] for k in ("bytes", "sha256")} == proof_bodies["server"]
                           and binary["original_path"] == state["compiler_receipts"]["server"]["source_binding"]["output"]["cargo_output"], "retained server body is actual compiler-linked output")
            else:
                helper = self.helpers["network_driver" if role == "network-driver" else "shared_driver"]
                expected = [state["toolchain"]["path"], *DRIVER_FLAGS, "--crate-name", role.replace("-", "_")]
                if role != "network-driver":
                    expected += ["--check-cfg", "cfg(wire_only)", "--check-cfg", "cfg(embedded_commands)"]
                    if role in ("wire-driver", "commands-driver"):
                        expected += ["--cfg", "wire_only" if role == "wire-driver" else "embedded_commands"]
                    if role != "wire-driver":
                        expected += ["--extern", "nazo_state=" + state["libraries"]["nazo_state"]["path"]]
                    if role == "commands-driver":
                        expected += ["--extern", "nazo_state_server=" + state["libraries"]["nazo_state_server"]["path"]]
                    for directory in dependency_dirs:
                        expected += ["-L", "dependency=" + directory]
                expected += [helper["local_path"], "-o", self.work + "/" + role]
                self.command(folder + "/build-" + role, expected=expected, cwd=active, own_group=False)
                self.check(binary["source"] == helper["local_path"] and binary["source_sha256"] == helper["sha256"]
                           and binary["direct_profile_flags"] == DRIVER_FLAGS and binary["original_path"] == self.work + "/" + role
                           and self.member(binary["actual_command"]) == folder + "/build-" + role + "/command.json", "actual direct Rust driver source, linkage and default profile")
            self.report["aliases"][arm + "/" + role] = binary
        moved = self.work + "/finished-source-" + arm
        self.command(folder + "/move-source", expected=["git", "worktree", "move", active, moved], cwd=self.study_root, own_group=False)
        relocation = self.e.json(folder + "/relocation.json")
        self.check(relocation["source_before"] == active and relocation["source_after"] == moved
                   and relocation["target_before"] == target and relocation["target_after"] == self.work + "/finished-target-" + arm,
                   "actual complete native relocation preserves identical next-arm absolute source/target paths")
        self.check(state["profile"] == "actual-default-release-o3-thin-cgu1-debug1" and state["full_default_features"] is True,
                   "source-bound actual complete profile state")
        self.report["builds"][arm] = dict(complete=True, sha=expected_sha, source_files=len(self.original_maps[arm]),
            tree=before["tree"], compiler=state["toolchain"], aliases=sorted(state["binaries"]),
            original_start=outer["started_ns"], original_end=outer["ended_ns"],
            actual_rlib_bodies_archived=False, rlib_scope="original rustc/Cargo identity receipts and actual linked ELF bodies")

    def verify_build_affinity(self, cfg):
        allowed = cfg["allowed_cpus"]
        self.check(isinstance(allowed, list) and len(allowed) >= 4
                   and all(type(x) is int and x >= 0 for x in allowed)
                   and allowed == sorted(set(allowed)), "actual allowed build CPU set")
        for arm in ("baseline", "candidate"):
            value = self.commands["commands/build-" + arm]
            self.check(value["affinity_cpus"] == allowed
                       and value["argv"][:3] == ["taskset", "-c", ",".join(map(str, allowed))],
                       "actual build affinity and taskset equal the entire frozen allowed CPU set")

    def finish(self):
        self.check(self.commands["commands/build-baseline"]["ended_ns"] <= self.commands["commands/build-candidate"]["started_ns"], "no overlapping two-arm build, identical original paths")
        index = self.e.json("actual-elf-index.json")
        aliases = self.report["aliases"]
        bodies = {x["sha256"]: dict(path=x["retained_body"], bytes=x["bytes"]) for x in aliases.values()}
        self.check(len(aliases) == 8 and index["aliases"] == aliases and index["bodies"] == bodies
                   and index["unique_bodies"] == len(bodies) and index["hash_completed_before_timing"] is True,
                   "all eight logical aliases bind every actual unique body exactly once")
        self.check({x for x in self.e.names if x.startswith("bodies/")} == {x["path"] for x in bodies.values()}, "no missing or unbound actual ELF body")
        cfg = self.e.json("run-config.json")
        self.verify_build_affinity(cfg)
        self.check(cfg["baseline"] == BASE and cfg["candidate"] == CANDIDATE and cfg["measurement_sha256"] == MEASUREMENT
                   and cfg["no_more_builds"] is True, "actual post-build run configuration")
        roles = cfg["affinity"]
        self.check(set(roles) == {"coordinator", "peer", "client", "controller"}
                   and all(isinstance(x,list) and len(x) == 1 and type(x[0]) is int for x in roles.values())
                   and len({x[0] for x in roles.values()}) == 4 and all(x[0] in cfg["allowed_cpus"] for x in roles.values()), "disjoint actual declared logical CPU roles")
        topology = self.e.json("cpu-topology.json")
        self.check(topology["roles"] == roles and topology["allowed"] == cfg["allowed_cpus"]
                   and topology["physical_host_exclusivity_claimed"] is False, "actual role binding without host-exclusivity claim")
        lua_path = "crates/nazo-state-server/src/timeseries_cluster/query.lua"
        query = self.o.blob(BASE, lua_path)
        self.check(query == self.o.blob(CANDIDATE, lua_path)
                   and cfg["transport_source"] == dict(path=lua_path, query_lua_sha256=sha(query), bytes=len(query), equal_between_arms=True), "actual unchanged EVAL_RO transport source")
        proof = self.report["source_bound_proof"]
        self.check(proof["baseline"] == BASE and proof["candidate"] == CANDIDATE
                   and proof["driver_sha256"] == self.helpers["shared_driver"]["sha256"]
                   and proof["not_performance"] is True and len(proof["files"]) == 12,
                   "source-v1 proof has exact current pair and original shared driver")
        for path, expected in proof["files"].items():
            self.check(expected["identical_between_arms"] is True, "proof declares unchanged original input")
            for arm, commit in PRODUCTS.items():
                self.check(self.o.tree(commit)[path]["git_blob"] == expected["git_blob"]
                           and self.original_maps[arm][path] == {k: expected[k] for k in ("bytes", "sha256")},
                           "independently hashed original source-v1 proof input: " + arm + "/" + path)
        # For this exact empty DB0/no-index/no-expiry fixture, Postcard writes a
        # one-element sequence, one variant, one-byte lengths, key/value bytes,
        # None and no_evict. Both SETs are distinct ordinary WAL frames.
        single_put = 20 + 1 + 1 + 1 + 4 + 1 + 32 + 1 + 1
        missing_delete = 20 + 1 + 1 + 1 + 4
        shape = dict(batch_put_bytes=2 * single_put, batch_sets=2, database=0,
            declared_get_per_batch=0, declared_get_setup=8192, declared_set_per_batch=256,
            declared_set_setup=1048576, file_magic_bytes=8, indexes=0, key_bytes=4,
            key_hex=b"g:kv".hex(), missing_delete_conservative_bytes=missing_delete,
            ordinary_frame_header_bytes=20, setup_plus_missing_delete_and_three_wire_batches_max_bytes=
            8 + missing_delete + single_put + 3 * 2 * single_put,
            single_put_bytes=single_put, ttl=None, value_bytes=32)
        self.check(proof["kv_shape"] == shape and shape["single_put_bytes"] == 62
                   and shape["batch_put_bytes"] == 124 and shape["setup_plus_missing_delete_and_three_wire_batches_max_bytes"] == 469,
                   "independent ordinary-WAL exact fixture arithmetic")
        self.report["independent_WAL_shape"] = shape
        self.report.update(complete=True, run_config=cfg, query_lua_sha256=sha(query), actual_elf_aliases=8,
                           actual_elf_bodies=len(bodies), checks=self.checks,
                           source_gate="exact full original Git/manifest/actual rustc/ELF; per-process linkage still required")
        return self.report

    def run(self):
        self.study()
        self.output_paths()
        self.inherited()
        for arm in ("baseline", "candidate"):
            self.build(arm)
        return self.finish()

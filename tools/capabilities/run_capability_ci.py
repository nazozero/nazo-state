#!/usr/bin/env python3
"""Serial, exact-artifact correctness matrix. No Cargo or server without --execute.

The JSON plan names real source tests; a source-name audit is preparation only.
Runtime coverage requires a listed test, one executed test, and the actual Cargo
artifact feature sets. The negative API cell accepts one specific E0599 only.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import shutil
import subprocess
import sys
import time
import tomllib
from datetime import datetime, timezone


HERE = Path(__file__).resolve().parent
CORE = "nazo-state"
SERVICE = "nazo-state-server"
FIXTURE = "nazo-replication-feature-union"
CAPABILITIES = {"replication", "cluster", "sentinel", "vector", "timeseries", "probabilistic"}


class ContractError(RuntimeError):
    pass


def require(condition, message):
    if not condition:
        raise ContractError(message)


def utc():
    return datetime.now(timezone.utc).isoformat()


def clock_source():
    return "github-actions-runner-utc" if os.environ.get("GITHUB_ACTIONS") == "true" else "local-runner-utc"


def sha256(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def save(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True, ensure_ascii=False) + "\n")
    temporary.replace(path)


def read_toml(path):
    with Path(path).open("rb") as stream:
        return tomllib.load(stream)


def rust_channel(repo):
    pin = read_toml(repo / "rust-toolchain.toml")["toolchain"]["channel"]
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", pin), "Rust requires an exact release")
    return pin


def select_matrix(repo, path, selected):
    matrix = json.loads(path.read_text())
    require(matrix.get("schema") == "nazo-capability-ci/v1", "unknown matrix schema")
    pin = rust_channel(repo)
    require(matrix.get("toolchain", pin) == pin, "matrix toolchain differs from rust-toolchain.toml")
    matrix["toolchain"] = pin
    if selected:
        ids = set(selected)
        require(len(selected) == len(ids), "duplicate --case")
        matrix["cases"] = [case for case in matrix["cases"] if case["id"] in ids]
        missing = ids - {case["id"] for case in matrix["cases"]}
        require(not missing, f"unknown matrix cases {sorted(missing)}")
    seen = set()
    for case in matrix["cases"]:
        if "requires" in case:
            require(case["requires"] in seen, f"{case['id']} requires earlier case {case['requires']}")
        seen.add(case["id"])
    return matrix


def feature_closure(document, requested, defaults=False):
    """Local declared features only; cross-package edges are handled separately."""
    table = document.get("features", {})
    pending = list(requested) + (["default"] if defaults and "default" in table else [])
    found = set()
    while pending:
        feature = pending.pop()
        require(feature in table, f"unknown declared feature {feature!r}")
        if feature in found:
            continue
        found.add(feature)
        for edge in table[feature]:
            if "/" not in edge and not edge.startswith("dep:"):
                pending.append(edge)
    return found


def forwarded(document, features, package):
    prefix = package + "/"
    return {edge[len(prefix):] for feature in features
            for edge in document["features"][feature] if edge.startswith(prefix)}


def dependency_features(document, package):
    dep = document["dependencies"][package]
    require(isinstance(dep, dict), f"{package}: expected explicit path dependency")
    require(dep.get("default-features") is False, f"{package}: default features must be disabled")
    return set(dep.get("features", []))


def feature_contract(case, documents):
    core, service, fixture = (documents[name] for name in (CORE, SERVICE, FIXTURE))
    if case["kind"] == "core":
        return {CORE: sorted(feature_closure(core, case["features"], case["default_features"]))}
    service_input = set()
    core_input = dependency_features(service, CORE)
    if case["kind"] == "service":
        for feature in case["features"]:
            if feature.startswith(CORE + "/"):
                core_input.add(feature.removeprefix(CORE + "/"))
            else:
                service_input.add(feature)
        service_defaults = case["default_features"]
    else:
        fixture_features = feature_closure(fixture, case["features"], case["default_features"])
        service_input.update(dependency_features(fixture, SERVICE))
        service_input.update(forwarded(fixture, fixture_features, SERVICE))
        core_input.update(dependency_features(fixture, CORE))
        core_input.update(forwarded(fixture, fixture_features, CORE))
        service_defaults = False
    service_features = feature_closure(service, service_input, service_defaults)
    core_input.update(forwarded(service, service_features, CORE))
    core_features = feature_closure(core, core_input)
    result = {CORE: sorted(core_features), SERVICE: sorted(service_features)}
    if case["kind"] in ("union", "compile-fail"):
        result[FIXTURE] = sorted(fixture_features)
        require(not service_features, "union fixture must keep service features empty")
        require(("replication" in core_features) == (case["kind"] == "union"),
                "union positive/off API witness core feature is wrong")
    return result


MANIFESTS = {CORE: "crates/nazo-state/Cargo.toml", SERVICE: "crates/nazo-state-server/Cargo.toml",
             FIXTURE: "crates/nazo-state/tests/fixtures/replication_feature_union/Cargo.toml"}


def manifests(repo):
    return {name: read_toml(repo / path) for name, path in MANIFESTS.items()}


def check_inherited_gates(workflow, commands):
    """Audit standalone run steps in the correctness job. No runtime claim."""
    job = re.search(r"(?ms)^  correctness:\s*\n(.*?)(?=^  \S|\Z)", workflow)
    require(job, "missing correctness job")
    _, steps, body = job[1].partition("    steps:\n")
    require(steps, "missing correctness steps")
    # Accept a named step and a literal command block. Other jobs, comments,
    # conditional steps and a command embedded in a shell script do not count.
    found = set()
    for step in re.split(r"(?m)^      - ", body)[1:]:
        match = re.fullmatch(r"(?:name: [^\n]*\n        )?run: (?:\|[-+]?\n          )?([^\n]+)", step.strip())
        if match:
            found.add(match[1])
    for command in commands:
        require(command in found, f"inherited CI gate disappeared: {command}")


def audit_sources(repo, matrix, require_search_json=False):
    documents = manifests(repo)
    core, service = documents[CORE], documents[SERVICE]
    require(core["features"].get("replication") == [], "core replication must be an independent empty feature")
    require("replication" in core["features"].get("default", []), "core defaults must preserve replica policy")
    require(service["features"].get("replication") == ["nazo-state/replication"],
            "service replication must own the core forwarding edge")
    require(service["features"].get("cluster") == ["replication"], "cluster must imply service replication")
    require(service["features"].get("sentinel") == [], "sentinel must remain independent")
    base = dependency_features(service, CORE)
    require("replication" not in feature_closure(core, base), "service base dependency enables core replication")
    for name, document in ((CORE, core), (SERVICE, service)):
        for feature in ("search", "json", "timeseries", "persistence", "fixed-clock", "disk"):
            if feature not in document.get("features", {}):
                continue
            closure = feature_closure(document, [feature])
            require(not {"replication", "cluster"} & closure,
                    f"{name}/{feature} reverse-enables distributed features")
            if name == SERVICE:
                forwarded_core = feature_closure(core, base | forwarded(service, closure, CORE))
                require("replication" not in forwarded_core, f"service/{feature} reverse-enables core replication")
    if require_search_json:
        require({"search", "json"} <= service["features"].keys(),
                "--require-search-json needs the integrated service Search and JSON features")
    rows, observed_sources = [], {}
    seen_ids = set()
    for case in matrix["cases"]:
        require(case["id"] not in seen_ids, f"duplicate cell {case['id']}")
        seen_ids.add(case["id"])
        optional = case.get("only_if_feature")
        if optional and optional not in service["features"]:
            rows.append({"id": case["id"], "state": "not-applicable-feature-not-exposed",
                         "feature": optional, "runtime_coverage": False})
            continue
        expected = feature_contract(case, documents)
        listed = set()
        for group in case["tests"]:
            path = repo / group["source"]
            require(path.is_file(), f"missing test source: {group['source']}")
            content = path.read_text()
            observed_sources[group["source"]] = sha256(path)
            for exact in group["exact"]:
                leaf = exact.rsplit("::", 1)[-1]
                require(re.search(r"\bfn\s+" + re.escape(leaf) + r"\s*\(", content),
                        f"test source name missing: {exact} in {group['source']}")
                key = group["target"], exact
                require(key not in listed, f"duplicate selected test: {key}")
                listed.add(key)
        if case["kind"] == "compile-fail":
            error = case["expected_error"]
            content = (repo / error["source"]).read_text()
            require(content.count(error["witness"]) == 1, "negative API witness must be unique")
            observed_sources[error["source"]] = sha256(repo / error["source"])
        rows.append({"id": case["id"], "state": "planned", "runtime_coverage": False,
                     "expected_artifact_features": expected, "exact_tests": len(listed)})
    for relative in (*MANIFESTS.values(), "rust-toolchain.toml", "Cargo.toml", "Cargo.lock", "crates/nazo-state/tests/fixtures/replication_feature_union/Cargo.lock",
                     "tools/redis_compat/timeseries_async.py", "tools/redis_compat/wire.py", ".github/workflows/ci.yml"):
        require((repo / relative).is_file(), f"missing required source: {relative}")
        observed_sources[relative] = sha256(repo / relative)
    inherited = matrix["inherited_ci"]
    check_inherited_gates((repo / inherited["source"]).read_text(), inherited["commands"])
    return {"schema": "nazo-capability-preflight/v1", "scope": "static plan only; no build/runtime result",
            "cases": rows, "source_sha256": observed_sources, "documents": documents,
            "inherited_ci": matrix["inherited_ci"], "interfaces": matrix["interfaces"]}


def json_lines(path):
    result = []
    for index, line in enumerate(Path(path).read_text(errors="replace").splitlines(), 1):
        if not line.strip():
            continue
        try:
            result.append(json.loads(line))
        except json.JSONDecodeError as error:
            raise ContractError(f"non-JSON Cargo stdout at {path}:{index}: {error}") from error
    return result


def artifact_feature_gate(messages, package_names, expected, *, service_log=False):
    found = {name: [] for name in expected}
    for row in messages:
        if row.get("reason") != "compiler-artifact":
            continue
        package = package_names.get(row["package_id"])
        if package not in (CORE, SERVICE, FIXTURE):
            continue
        kind = row["target"]["kind"]
        if kind == ["custom-build"]:
            continue
        require(package in expected, f"unexpected compiled product package: {package}")
        actual = sorted(row.get("features", []))
        require(actual == expected[package],
                f"actual {package} features {actual} != required {expected[package]}")
        if service_log:
            require("lib" in kind and row["target"]["name"] == package.replace("-", "_"),
                    f"unexpected library for {package}")
        else:
            profile = row.get("profile", {})
            require(profile.get("opt_level") == "0" and profile.get("debuginfo") == 0
                    and profile.get("debug_assertions") is True,
                    f"unexpected correctness compilation profile for {package}: {profile}")
        found[package].append(row)
    for package, rows in found.items():
        # A compile-fail witness itself has no final artifact; callers omit it.
        require(rows, f"no actual Cargo artifact for {package}; metadata alone is not evidence")
    require(any(row.get("reason") == "build-finished" for row in messages), "missing Cargo build-finished record")
    return found


def service_cases(service):
    """Full-service builds, distinct from the selected tests in matrix.json."""
    defaults = set(service["features"]["default"])
    require(defaults == CAPABILITIES | {"json", "search", "disk", "server-jemalloc"}, "service defaults changed")
    full = defaults - {"server-jemalloc"}
    cases = {"minimal": set(), "default": set()}
    for feature in sorted(full):
        # Cargo enables replication whenever cluster is enabled.
        excluded = {feature, "cluster"} if feature == "replication" else {feature}
        cases["without-" + feature] = full - excluded
    cases["without-json-and-search"] = full - {"json", "search"}
    cases["core-search-union"] = cases["without-json-and-search"] | {CORE + "/search"}
    return cases


def verify_service_log(repo, directory, name):
    """Verify the service suite's mixed cargo test output, including independent policy checks."""
    documents = manifests(repo)
    service = documents[SERVICE]
    # Derive the expectation from the case name, never the arguments passed to Cargo.
    cases = service_cases(service)
    require(name in cases, f"unknown service capability case: {name}")
    requested = cases[name]
    use_default = name == "default"
    defaults = set(service["features"]["default"])
    selected = {name for name in requested if "/" not in name}
    if use_default:
        selected |= defaults | {"default"}
    case = {"kind": "service", "features": requested, "default_features": use_default}
    expected = feature_contract(case, documents)
    require(set(expected[SERVICE]) == selected, "unrequested service feature (cluster requires replication)")
    base = {"fixed-clock", "key-watch", "persistence"}
    require(feature_closure(documents[CORE], dependency_features(service, CORE)) == base, "core base changed")
    for feature in defaults:
        required = set() if feature in {"server-jemalloc", "cluster", "sentinel"} else {feature}
        require(forwarded(service, [feature], CORE) == required, f"unexpected forwarding for {feature}")
    require(feature_closure(documents[CORE], ["search"]) == {"search", "json", "key-watch"},
            "core search feature closure changed")
    messages, compiled, packages = [], set(), {}
    by_path = {str(repo / path): name for name, path in MANIFESTS.items()}
    with (directory / "service.log").open(errors="replace") as stream:
        for line in stream:
            try:
                item = json.loads(line)
            except json.JSONDecodeError:
                continue
            if not isinstance(item, dict):
                continue
            if item.get("reason") == "build-finished":
                require(item["success"], "service build failed")
                messages.append(item)
            if item.get("reason") != "compiler-artifact":
                continue
            target = item["target"]
            compiled.add(target["name"])
            if "lib" in target["kind"] and target["name"] in {"nazo_state", "nazo_state_server"}:
                packages[item["package_id"]] = by_path[item["manifest_path"]]
                messages.append(item)
    products = artifact_feature_gate(messages, packages, expected, service_log=True)
    receipt = {"case": name, "requested": sorted(requested),
               "expected": {name.replace("-", "_"): values for name, values in expected.items()},
               "observed": {rows[0]["target"]["name"]: sorted(rows[0]["features"]) for rows in products.values()},
               "compiled_targets": sorted(compiled)}
    save(directory / "features.json", receipt)
    print(json.dumps(receipt, sort_keys=True))
    denied = {"omnilua", "lua_parse", "lua_gc", "lua_types", "lua_vm", "lua_stdlib", "lua_lex", "lua_code"}
    require(compiled.isdisjoint(denied), f"unexpected Lua targets {sorted(compiled & denied)}")


def parse_test_list(text):
    return {match.group(1) for match in re.finditer(r"^(.+): test$", text, flags=re.MULTILINE)}


def assert_one_test_passed(text):
    summaries = re.findall(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;.*$",
                           text, flags=re.MULTILINE)
    require(summaries and summaries[-1] == ("ok", "1", "0", "0", "0"),
            "exact invocation must run one passing, non-ignored test (not zero matches)")


def negative_gate(messages, returncode, case, fixture_id, repo):
    require(returncode == 101, f"negative API expected Cargo code 101, got {returncode}")
    errors = [row for row in messages if row.get("reason") == "compiler-message"
              and row.get("message", {}).get("level") == "error"]
    require(len(errors) == 1, f"negative API expected one compiler error, got {len(errors)}")
    row, expected = errors[0], case["expected_error"]
    diagnostic = row["message"]
    require(row.get("package_id") == fixture_id, "negative error did not originate in the fixture")
    require((diagnostic.get("code") or {}).get("code") == expected["code"], "negative API diagnostic is not E0599")
    require(expected["method"] in diagnostic["message"], "negative diagnostic names another method")
    source = repo / expected["source"]
    witness_line = next(index for index, line in enumerate(source.read_text().splitlines(), 1)
                        if expected["witness"] in line)
    fixture_root = (repo / case["manifest"]).parent
    matched = False
    for span in diagnostic.get("spans", []):
        if not span.get("is_primary"):
            continue
        path = Path(span["file_name"])
        candidates = [path] if path.is_absolute() else [repo / path, fixture_root / path]
        if source.resolve() not in [candidate.resolve() for candidate in candidates]:
            continue
        if span["line_start"] <= witness_line <= span["line_end"]:
            matched = True
    require(matched, "negative E0599 must point at the exact top-level fixture setter call")
    require(any(row.get("reason") == "build-finished" and row.get("success") is False for row in messages),
            "negative compilation lacks a failed build-finished record")
    return {"accepted_error": diagnostic, "warning_count": sum(
        row.get("reason") == "compiler-message" and row.get("message", {}).get("level") == "warning"
        for row in messages)}


def live_group(pgid):
    members = []
    for path in Path("/proc").glob("[0-9]*/stat"):
        try:
            text = path.read_text()
            tail = text.rsplit(")", 1)[1].split()
            if int(tail[2]) == pgid and tail[0] != "Z":
                members.append({"pid": int(path.parent.name), "state": tail[0]})
        except (OSError, ValueError, IndexError):
            continue
    return members


def stop_group(pgid):
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(pgid, sig)
        except ProcessLookupError:
            return
        until = time.monotonic() + 2
        while live_group(pgid) and time.monotonic() < until:
            time.sleep(0.05)


class Runner:
    def __init__(self, args, environment):
        self.args, self.environment = args, environment
        self.deadline = time.monotonic() + args.deadline_seconds
        self.steps = []
        self.process = None

    def run(self, name, command, timeout, cwd=None, allow_failure=False):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "study deadline exhausted")
        step_id = f"{len(self.steps):04d}-{name}"
        stdout = self.args.output / "logs" / (step_id + ".stdout")
        stderr = self.args.output / "logs" / (step_id + ".stderr")
        stdout.parent.mkdir(parents=True, exist_ok=True)
        step = {"name": name, "command": [str(item) for item in command], "started_utc": utc(),
                "clock_source": clock_source(), "cwd": str(cwd or self.args.repo),
                "stdout": str(stdout.relative_to(self.args.output)),
                "stderr": str(stderr.relative_to(self.args.output)), "state": "running"}
        self.steps.append(step)
        save(self.args.output / "steps.json", self.steps)
        start = time.monotonic()
        timed_out = False
        try:
            with stdout.open("wb") as out, stderr.open("wb") as err:
                self.process = subprocess.Popen(step["command"], cwd=cwd or self.args.repo,
                                                env=self.environment, stdout=out, stderr=err,
                                                stdin=subprocess.DEVNULL, start_new_session=True)
                try:
                    self.process.wait(timeout=min(timeout, remaining))
                except subprocess.TimeoutExpired:
                    timed_out = True
                    stop_group(self.process.pid)
                    self.process.wait(timeout=5)
                step["returncode"] = self.process.returncode
                descendants = live_group(self.process.pid)
                step["remaining_owned_processes"] = descendants
                if descendants:
                    stop_group(self.process.pid)
                require(not timed_out, f"step exceeded deadline: {name}")
                require(not descendants, f"step left live owned descendants: {name}")
                if not allow_failure:
                    require(self.process.returncode == 0, f"step failed: {name}; see {stderr}")
            step["state"] = "completed"
        except BaseException as error:
            if self.process is not None:
                stop_group(self.process.pid)
                try:
                    step["returncode"] = self.process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    step["cleanup_timeout"] = True
            step["state"] = "failed"
            step["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            self.process = None
            step["elapsed_seconds"] = time.monotonic() - start
            step["finished_utc"] = utc()
            step["timed_out"] = timed_out
            save(self.args.output / "steps.json", self.steps)
        return {**step, "stdout_path": stdout, "stderr_path": stderr}


def cargo_command(matrix, verb, args, case=None):
    command = ["cargo", "+" + matrix["toolchain"], verb]
    if case:
        command += ["--manifest-path", str(args.repo / case["manifest"]), "-p", case["package"]]
        if not case["default_features"]:
            command += ["--no-default-features"]
        if case["features"]:
            command += ["--features", ",".join(case["features"])]
    command += ["--locked", "--offline"]
    return command


def identify_source(repo, expected):
    def git(*arguments):
        return subprocess.check_output(["git", "-C", str(repo), *arguments], text=True).strip()
    head = git("rev-parse", "HEAD")
    require(head == expected, f"checkout is {head}, expected {expected}")
    require(Path(git("rev-parse", "--show-toplevel")).resolve() == repo, "--repo must be the Git worktree root")
    status = git("status", "--porcelain=v1", "--untracked-files=all")
    require(not status, "source must be clean and committed; do not execute against mutable WIP")
    return {"head": head, "tree": git("rev-parse", "HEAD^{tree}"), "clean": True}


def product_receipt(rows):
    receipts = []
    for row in rows:
        files = []
        for filename in row.get("filenames", []):
            path = Path(filename)
            if path.is_file():
                files.append({"path": str(path), "bytes": path.stat().st_size, "sha256": sha256(path)})
        receipts.append({"package_id": row["package_id"], "target": row["target"],
                         "features": row["features"], "profile": row["profile"],
                         "fresh": row.get("fresh"), "executable": row.get("executable"), "files": files})
    return receipts


def select_test_executable(messages, package_names, package, target):
    matches = []
    for row in messages:
        if row.get("reason") != "compiler-artifact" or package_names.get(row["package_id"]) != package:
            continue
        if not row.get("executable") or not row.get("profile", {}).get("test"):
            continue
        spec = row["target"]
        if (target == "lib" and "lib" in spec["kind"]) or ("test" in spec["kind"] and spec["name"] == target):
            matches.append(Path(row["executable"]))
    require(len(set(matches)) == 1, f"expected one test executable for {package}/{target}, got {matches}")
    return matches[0]


def core_test_executable(repo, target, stdout):
    messages = [json.loads(line) for line in stdout.splitlines() if line.strip()]
    finished = [row["success"] for row in messages if row.get("reason") == "build-finished"]
    require(finished == [True], "expected one successful Cargo build")
    manifest = str(repo / MANIFESTS[CORE])
    packages = {row["package_id"]: CORE for row in messages
                if row.get("reason") == "compiler-artifact" and row["manifest_path"] == manifest}
    return select_test_executable(messages, packages, CORE, target)


def configure_environment(args):
    environment = dict(os.environ)
    removed = []
    for key in list(environment):
        if (key.startswith("CARGO_PROFILE_") or key in {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTDOCFLAGS",
                "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTFLAGS", "RUST_TEST_THREADS"}
                or (key.startswith("CARGO_TARGET_") and key.endswith("_RUSTFLAGS"))):
            removed.append(key)
            del environment[key]
    settings = {"CARGO_TARGET_DIR": str(args.target), "CARGO_BUILD_JOBS": str(args.jobs),
                "CARGO_INCREMENTAL": "0", "CARGO_TERM_COLOR": "never", "RUST_BACKTRACE": "1",
                "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0",
                "CARGO_PROFILE_DEV_CODEGEN_UNITS": "128", "CARGO_PROFILE_TEST_CODEGEN_UNITS": "128",
                "CARGO_PROFILE_DEV_OPT_LEVEL": "0", "CARGO_PROFILE_TEST_OPT_LEVEL": "0",
                "CARGO_PROFILE_DEV_DEBUG_ASSERTIONS": "true", "CARGO_PROFILE_TEST_DEBUG_ASSERTIONS": "true",
                "CARGO_PROFILE_DEV_OVERFLOW_CHECKS": "true", "CARGO_PROFILE_TEST_OVERFLOW_CHECKS": "true",
                "RUSTFLAGS": "", "CARGO_ENCODED_RUSTFLAGS": "", "PYTHONDONTWRITEBYTECODE": "1",
                "PYTHONOPTIMIZE": "0",
                "TMPDIR": str(args.output / "temporary")}
    Path(settings["TMPDIR"]).mkdir(parents=True, exist_ok=True)
    environment.update(settings)
    return environment, {"explicit": settings, "cleared_inherited_names": sorted(removed),
                         "profile_scope": "correctness dev/test; not a performance build contract"}


def execute(args, matrix, preflight):
    import fcntl

    args.target.mkdir(parents=True, exist_ok=True)
    identity = identify_source(args.repo, args.expected_sha)
    for relative in ("Cargo.toml", "Cargo.lock", "crates/nazo-state/Cargo.toml", "crates/nazo-state-server/Cargo.toml",
                     "crates/nazo-state/tests/fixtures/replication_feature_union/Cargo.toml",
                     "crates/nazo-state/tests/fixtures/replication_feature_union/Cargo.lock"):
        destination = args.output / "source-inputs" / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(args.repo / relative, destination)
    save(args.output / "harness-identity.json", {path.name: sha256(path) for path in
         (HERE / "run_capability_ci.py", HERE / "capability_probe.py", args.matrix)})
    environment, environment_receipt = configure_environment(args)
    runner = Runner(args, environment)
    report = {"schema": "nazo-capability-results/v1", "state": "running", "source": identity,
              "started_utc": utc(), "clock_source": clock_source(), "environment": environment_receipt,
              "runtime_coverage": False, "cases": [], "inherited_ci": matrix["inherited_ci"],
              "limitations": [matrix["interfaces"]["replay_limit"],
                  "Only recorded exact tests and probes are runtime coverage; no exhaustive distributed convergence claim.",
                  "Existing all-features/Clippy CI status is separate and is not inferred from this study."]}
    lock_path = args.target.parent / (args.target.name + ".capability-ci.lock")
    with lock_path.open("a+b") as lock:
        try:
            fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise ContractError(f"another harness owns target lock: {lock_path}") from error
        save(args.output / "results.json", report)
        try:
            runner.run("rustc-version", ["rustc", "+" + matrix["toolchain"], "--version", "--verbose"], 60)
            runner.run("cargo-version", ["cargo", "+" + matrix["toolchain"], "--version", "--verbose"], 60)
            for relative in ("Cargo.toml", "crates/nazo-state/tests/fixtures/replication_feature_union/Cargo.toml"):
                if not args.offline:
                    runner.run("fetch-" + ("root" if relative == "Cargo.toml" else "fixture"),
                               ["cargo", "+" + matrix["toolchain"], "fetch", "--locked", "--manifest-path",
                                args.repo / relative], args.fetch_seconds)
            identify_source(args.repo, args.expected_sha)
            root_meta = runner.run("root-package-metadata", cargo_command(matrix, "metadata", args) +
                                   ["--manifest-path", args.repo / "Cargo.toml", "--format-version", "1", "--no-deps"], 120)
            packages = json.loads(root_meta["stdout_path"].read_text())["packages"]
            package_names = {package["id"]: package["name"] for package in packages}
            planned = {row["id"]: row for row in preflight["cases"]}
            passed = set()
            for case in matrix["cases"]:
                row = {"id": case["id"], "scope": case["scope"], "state": "running", "tests": [], "probes": []}
                report["cases"].append(row)
                if planned[case["id"]]["state"] != "planned":
                    row.update(planned[case["id"]])
                    save(args.output / "results.json", report)
                    continue
                identify_source(args.repo, args.expected_sha)
                expected = planned[case["id"]]["expected_artifact_features"]
                row["expected_artifact_features"] = expected
                save(args.output / "results.json", report)
                if case["kind"] in ("union", "compile-fail"):
                    command = ["cargo", "+" + matrix["toolchain"], "metadata", "--locked", "--offline",
                               "--manifest-path", args.repo / case["manifest"], "--format-version", "1"]
                    if not case["default_features"]:
                        command += ["--no-default-features"]
                    metadata_step = runner.run(case["id"] + "-metadata", command, 120)
                    metadata = json.loads(metadata_step["stdout_path"].read_text())
                    package_names.update({package["id"]: package["name"] for package in metadata["packages"]})
                    for package, features in expected.items():
                        nodes = [node for node in metadata["resolve"]["nodes"] if package_names[node["id"]] == package]
                        require(len(nodes) == 1 and sorted(nodes[0]["features"]) == features,
                                f"independent fixture metadata differs for {package}")
                    row["union_metadata"] = metadata_step["stdout"]
                if case["kind"] == "compile-fail":
                    require(case["requires"] in passed, "positive fixture must pass before negative API compilation")
                    # The strict oracle consumes compiler-message records from stdout.
                    # json-render-diagnostics renders them to stderr instead.
                    command = cargo_command(matrix, "check", args, case) + ["--lib", "--message-format=json"]
                    step = runner.run(case["id"], command, args.build_seconds, allow_failure=True)
                    messages = json_lines(step["stdout_path"])
                    fixture_ids = [key for key, name in package_names.items() if name == FIXTURE]
                    require(len(fixture_ids) == 1, "expected one independent fixture package ID")
                    row["negative_oracle"] = negative_gate(messages, step["returncode"], case, fixture_ids[0], args.repo)
                    products = artifact_feature_gate(messages, package_names,
                                                     {key: value for key, value in expected.items() if key != FIXTURE})
                    row["product_artifacts"] = {name: product_receipt(rows) for name, rows in products.items()}
                else:
                    targets = sorted({group["target"] for group in case["tests"]})
                    command = cargo_command(matrix, "test", args, case) + ["--no-run", "--message-format=json-render-diagnostics"]
                    for target in targets:
                        command += ["--lib"] if target == "lib" else ["--test", target]
                    step = runner.run(case["id"] + "-build-tests", command, args.build_seconds)
                    messages = json_lines(step["stdout_path"])
                    products = artifact_feature_gate(messages, package_names, expected)
                    row["product_artifacts"] = {name: product_receipt(rows) for name, rows in products.items()}
                    server = None
                    server_hash = None
                    if case["kind"] == "service":
                        command = cargo_command(matrix, "build", args, case) + ["--bin", SERVICE, "--message-format=json-render-diagnostics"]
                        binary_step = runner.run(case["id"] + "-build-server", command, args.build_seconds)
                        binary_messages = json_lines(binary_step["stdout_path"])
                        binary_products = artifact_feature_gate(binary_messages, package_names, expected)
                        binaries = [item for item in binary_products[SERVICE] if "bin" in item["target"]["kind"]
                                    and not item["profile"].get("test") and item.get("executable")]
                        require(len(binaries) == 1, "expected one normal service executable")
                        server = Path(binaries[0]["executable"])
                        server_hash = sha256(server)
                        row["server_artifacts"] = product_receipt(binaries)
                    for target in targets:
                        executable = select_test_executable(messages, package_names, case["package"], target)
                        executable_hash = sha256(executable)
                        listing = runner.run(case["id"] + "-list-" + target, [executable, "--list"], 60)
                        names = parse_test_list(listing["stdout_path"].read_text())
                        selected = [name for group in case["tests"] if group["target"] == target for name in group["exact"]]
                        require(set(selected) <= names, f"{case['id']}/{target} missing real tests: {sorted(set(selected)-names)}")
                        for index, exact in enumerate(selected):
                            test_step = runner.run(f"{case['id']}-{target}-{index:03d}",
                                                   [executable, exact, "--exact", "--nocapture", "--test-threads=1"],
                                                   args.test_seconds)
                            assert_one_test_passed(test_step["stdout_path"].read_text())
                            row["tests"].append({"target": target, "exact": exact, "state": "passed",
                                                 "executable": str(executable), "executable_sha256": executable_hash,
                                                 "stdout": test_step["stdout"], "stderr": test_step["stderr"]})
                            save(args.output / "results.json", report)
                        require(sha256(executable) == executable_hash, "test executable changed while testing")
                    for probe in case.get("probes", []):
                        require(server is not None, "probe requires a verified service artifact")
                        probe_dir = args.output / "probes" / case["id"] / probe
                        probe_dir.mkdir(parents=True, exist_ok=True)
                        if probe == "timeseries-async":
                            command = [sys.executable, args.repo / "tools/redis_compat/timeseries_async.py",
                                       "--nazo-server", server, "--output", probe_dir / "observations.jsonl"]
                        else:
                            command = [sys.executable, HERE / "capability_probe.py", "--repo", args.repo,
                                       "--binary", server, "--output", probe_dir, "--mode", probe,
                                       "--cluster", "on" if "cluster" in expected[SERVICE] else "off"]
                        probe_step = runner.run(case["id"] + "-" + probe, command, args.probe_seconds, cwd=probe_dir)
                        if probe == "timeseries-async":
                            observations = [json.loads(line) for line in (probe_dir / "observations.jsonl").read_text().splitlines()]
                            summary = json.loads(probe_step["stdout_path"].read_text())
                            mandatory = {"explicit local test topology", "every pending task returns an explicit error",
                                         "whole-request deadlines bound admitted and queued work",
                                         "nonresponding shard leaves reactor live", "fanout connections remain bounded",
                                         "queue rejects excess work", "admitted timeout uses the module reply",
                                         "topology can be refreshed after a stalled batch",
                                         "query service remains usable after saturation",
                                         "each async, rejected and local query counted once",
                                         "async errors reach command diagnostics"}
                            require(summary.get("checks") == len(observations) and len(observations) >= 91
                                    and all(item.get("passed") is True for item in observations)
                                    and mandatory <= {item.get("case") for item in observations},
                                    "inherited TimeSeries async oracle did not report its full passing scope")
                        else:
                            probe_receipt = json.loads((probe_dir / "results.json").read_text())
                            require(probe_receipt.get("state") == "passed" and probe_receipt.get("checks", 0) > 0,
                                    "new probe did not record passing checks")
                        row["probes"].append({"probe": probe, "state": "passed", "stdout": probe_step["stdout"],
                                              "stderr": probe_step["stderr"], "server_sha256": server_hash})
                        save(args.output / "results.json", report)
                    if server is not None:
                        require(sha256(server) == server_hash, "server artifact changed while testing")
                identify_source(args.repo, args.expected_sha)
                row["state"] = "passed"
                passed.add(case["id"])
                save(args.output / "results.json", report)
            report["state"] = "passed"
            report["runtime_coverage"] = True
            report["source_after"] = identify_source(args.repo, args.expected_sha)
        except BaseException as error:
            report["state"] = "failed"
            report["error"] = f"{type(error).__name__}: {error}"
            if report["cases"] and report["cases"][-1]["state"] == "running":
                report["cases"][-1]["state"] = "failed"
            raise
        finally:
            report["finished_utc"] = utc()
            report["executed_exact_tests"] = sum(len(row.get("tests", [])) for row in report["cases"])
            save(args.output / "results.json", report)


def parser():
    result = argparse.ArgumentParser(description=__doc__)
    result.add_argument("--repo", required=True, type=Path)
    result.add_argument("--output", required=True, type=Path)
    result.add_argument("--target", type=Path)
    result.add_argument("--matrix", type=Path, default=HERE / "matrix.json")
    result.add_argument("--case", action="append", help="select a case ID, repeat in any order to run a subset in plan order")
    result.add_argument("--expected-sha")
    result.add_argument("--execute", action="store_true")
    result.add_argument("--offline", action="store_true", help="skip fetch; all Cargo build/metadata steps remain locked/offline")
    result.add_argument("--require-search-json", action="store_true")
    result.add_argument("--jobs", type=int, default=2)
    result.add_argument("--deadline-seconds", type=float, default=9000)
    result.add_argument("--fetch-seconds", type=float, default=600)
    result.add_argument("--build-seconds", type=float, default=1800)
    result.add_argument("--test-seconds", type=float, default=180)
    result.add_argument("--probe-seconds", type=float, default=120)
    return result


def main(argv=None):
    args = parser().parse_args(argv)
    args.repo, args.output, args.matrix = (path.resolve() for path in (args.repo, args.output, args.matrix))
    if args.target:
        args.target = args.target.resolve()
    require(args.jobs >= 1, "--jobs must be positive")
    for name in ("deadline_seconds", "fetch_seconds", "build_seconds", "test_seconds", "probe_seconds"):
        require(math.isfinite(getattr(args, name)) and getattr(args, name) > 0, f"invalid deadline {name}")
    if args.execute:
        require(sys.platform.startswith("linux"), "runtime harness currently requires Linux process groups and /proc")
        require(args.expected_sha and re.fullmatch(r"[0-9a-f]{40}", args.expected_sha),
                "--execute requires a full --expected-sha")
        require(args.target is not None, "--execute requires a separate --target")
        for path in (args.output, args.target):
            require(not path.is_relative_to(args.repo), "output and target must be outside the source checkout")
        require(not args.target.is_relative_to(args.output) and not args.output.is_relative_to(args.target),
                "target and uploaded output must be separate trees")
    require(not args.output.exists() or not any(args.output.iterdir()), "output must be new/empty to preserve old evidence")
    matrix = select_matrix(args.repo, args.matrix, args.case)
    args.output.mkdir(parents=True, exist_ok=True)
    save(args.output / "matrix.json", matrix)
    try:
        preflight = audit_sources(args.repo, matrix, args.require_search_json)
        save(args.output / "preflight.json", {key: value for key, value in preflight.items() if key != "documents"})
        if args.execute:
            execute(args, matrix, preflight)
            print(json.dumps({"state": "passed", "results": str(args.output / "results.json")}))
        else:
            save(args.output / "results.json", {"state": "plan-only", "runtime_coverage": False,
                                                "preflight": "preflight.json", "clock_source": clock_source(),
                                                "recorded_utc": utc()})
            print(json.dumps({"state": "plan-only", "runtime_coverage": False, "cases": len(preflight["cases"])}))
    except BaseException as error:
        save(args.output / "failure.json", {"error": f"{type(error).__name__}: {error}", "recorded_utc": utc(),
                                           "clock_source": clock_source(), "execute_requested": args.execute})
        raise


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"received signal {signum}")
    signal.signal(signal.SIGTERM, interrupted)
    main()

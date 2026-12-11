"""Build the immutable full-feature products before any replication measurement.

This is a new harness implementation after the executor reset. Source uses one
absolute worktree path in serial; each arm has a new independent Cargo target.
The caller owns the study lock and retains every command's stdout and stderr.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess

PARENT = "b266f875110e982443b9a03512973e52739253b2"
CANDIDATE = "03faf3de748948bbdf0a33b5de83edbedd969618"
TOOLCHAIN = "1.100.0"
SOURCE_MANIFEST = "docs/convergence/source-manifest.json"
CORE_FEATURES = {"fixed-clock", "key-watch", "json", "search", "persistence", "replication",
                 "vector", "timeseries", "probabilistic"}
SERVICE_FEATURES = {"default", "replication", "cluster", "sentinel", "vector", "timeseries", "probabilistic"}
PRODUCTION_INPUTS = ("src", "crates", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-toolchain", ".cargo", "build.rs")
EXPECTED_DELTA = {"crates/nazo-state-server/src/replication/primary.rs",
                  "crates/nazo-state-server/src/replication/primary/backlog_tests.rs"}
TARGETS = {"core": "src/lib.rs", "service_lib": "crates/nazo-state-server/src/lib.rs",
           "service_bin": "crates/nazo-state-server/src/main.rs"}
CARGO_VERBOSE_BUILD_SCRIPT = re.compile(
    r"\[([A-Za-z0-9_-]+) ([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?)\] (.*)"
)


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def checked(command, *, cwd, env=None, timeout=60):
    return subprocess.check_output(command, cwd=cwd, env=env, timeout=timeout, text=True).strip()


def clean_environment(work, arm):
    require(arm in {"parent", "candidate"}, "unknown build arm")
    target = (Path(work) / "targets" / arm).resolve()
    require(not target.exists(), "each arm must begin with an absent, independent Cargo target")
    env = os.environ.copy()
    removed = []
    for key in list(env):
        if key.startswith(("CARGO_PROFILE_", "CARGO_BUILD_", "CARGO_TARGET_")) or key in {
                "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                "RUSTC_BOOTSTRAP", "RUSTUP_TOOLCHAIN", "CARGO_NET_OFFLINE", "CARGO", "RUSTC", "RUSTDOC"}:
            removed.append(key)
            del env[key]
    env.update(RUSTUP_TOOLCHAIN=TOOLCHAIN, CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="2",
               CARGO_INCREMENTAL="0", CARGO_PROFILE_RELEASE_OPT_LEVEL="3", CARGO_PROFILE_RELEASE_LTO="off",
               CARGO_PROFILE_RELEASE_DEBUG="0", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="128",
               CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS="false", CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS="false",
               CARGO_PROFILE_RELEASE_INCREMENTAL="false", CARGO_TERM_COLOR="never", PYTHONDONTWRITEBYTECODE="1")
    return env, {"removed_inherited_keys": sorted(removed), "target_was_absent": True,
                 "target": str(target), "set": {key: env[key] for key in sorted(env)
                 if key.startswith("CARGO_PROFILE_") or key in
                 {"CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "RUSTUP_TOOLCHAIN", "CARGO_TERM_COLOR"}}}


def source_hashes(source):
    paths = subprocess.check_output(["git", "ls-files", "-z", "--", *PRODUCTION_INPUTS], cwd=source).split(b"\0")
    result = {}
    for raw in paths:
        if not raw:
            continue
        name = raw.decode()
        path = source / name
        require(path.is_file() and not path.is_symlink(), "missing or symlinked production input: " + name)
        result[name] = digest(path)
    require(all(name in result for name in TARGETS.values()), "production source inventory is incomplete")
    return result


def parse_artifacts(path, source, verbose_output=None):
    artifacts, finished, errors = [], [], []
    with Path(path).open() as stream:
        for number, line in enumerate(stream, 1):
            if not line.strip():
                continue
            try:
                message = json.loads(line)
            except json.JSONDecodeError as error:
                # Cargo -vv multiplexes explicitly prefixed build-script output
                # onto stdout even with --message-format=json-render-diagnostics.
                # Retain that channel; malformed JSON and unknown text still fail.
                match = CARGO_VERBOSE_BUILD_SCRIPT.fullmatch(line.rstrip("\r\n"))
                if match is None:
                    raise RuntimeError("unrecognized non-JSON Cargo stdout at line " + str(number)) from error
                if verbose_output is not None:
                    verbose_output.append({"line": number, "package": match[1], "version": match[2],
                                           "text": line.rstrip("\r\n")})
                continue
            require(isinstance(message, dict), "unexpected JSON Cargo message type at line " + str(number))
            if message.get("reason") == "compiler-artifact":
                artifacts.append(message)
            elif message.get("reason") == "build-finished":
                finished.append(message)
            elif message.get("reason") == "compiler-message" and message.get("message", {}).get("level") == "error":
                errors.append(message)
    require(not errors and len(finished) == 1 and finished[0].get("success") is True,
            "Cargo did not report one successful error-free build")
    relevant = {}
    for name, relative in TARGETS.items():
        matches = [item for item in artifacts if Path(item["target"]["src_path"]).resolve() == source / relative]
        require(len(matches) == 1, "missing or ambiguous actual product artifact: " + name)
        item = matches[0]
        require(item.get("fresh") is False, "actual product source was not compiled in this arm: " + name)
        require(set(item["features"]) == (CORE_FEATURES if name == "core" else SERVICE_FEATURES),
                "actual complete default feature closure differs: " + name)
        profile = item["profile"]
        require(str(profile["opt_level"]) == "3" and profile["debuginfo"] == 0
                and profile["debug_assertions"] is False and profile["overflow_checks"] is False
                and profile["test"] is False, "actual research product profile differs: " + name)
        require("bin" in item["target"]["kind"] if name == "service_bin" else "lib" in item["target"]["kind"],
                "wrong actual product target kind: " + name)
        relevant[name] = item
    for item in artifacts:
        if Path(item["target"]["src_path"]).resolve().is_relative_to(source):
            require(item.get("fresh") is False, "a workspace source artifact was reused in a fresh arm")
    return artifacts, relevant


def parse_rustc(path, source):
    invocations = {name: [] for name in TARGETS}
    for line in Path(path).read_text(errors="replace").splitlines():
        line = line.strip()
        if not line.startswith("Running `") or not line.endswith("`"):
            continue
        command = line[len("Running `"):-1]
        tokens = shlex.split(command)
        if "--crate-name" not in tokens:
            continue
        for name, relative in TARGETS.items():
            if any(token.endswith(".rs") and (source / token).resolve() == source / relative for token in tokens):
                invocations[name].append((command, tokens))
    result = {}
    for name, matches in invocations.items():
        require(len(matches) == 1, "missing or ambiguous actual rustc invocation: " + name)
        command, tokens = matches[0]
        codegen, features = {}, []
        for index, token in enumerate(tokens):
            option = tokens[index + 1] if token == "-C" else token[2:] if token.startswith("-C") else None
            if option:
                key, _, value = option.partition("=")
                require(key not in codegen, "duplicate rustc codegen option: " + key)
                codegen[key] = value
            if token == "--cfg":
                match = re.fullmatch(r'feature="([^"]+)"', tokens[index + 1])
                if match:
                    features.append(match[1])
        require(codegen.get("opt-level") == "3" and codegen.get("codegen-units") == "128",
                "actual rustc optimization parameters differ: " + name)
        require(codegen.get("lto", "off") == "off" and codegen.get("debuginfo", "0") == "0",
                "actual rustc LTO/debug parameters differ: " + name)
        require("--test" not in tokens, "a product executable was replaced with a test build")
        result[name] = {"command": command, "tokens": tokens, "codegen": codegen, "features": sorted(features)}
    return result


def elf_identity(path):
    path = Path(path)
    with path.open("rb") as stream:
        require(stream.read(4) == b"\x7fELF", "actual executable is not a Linux ELF: " + str(path))
    return {"path": str(path), "bytes": path.stat().st_size, "sha256": digest(path)}


def build_all(repository, work, output, plan, step):
    """Return frozen per-arm server receipts plus one common ordinary client.

    step(label, command, cwd, env, timeout) must retain stdout/stderr, fail on
    nonzero exit, and return their two paths. No command is run through a shell.
    """
    repository, work, output = (Path(p).resolve() for p in (repository, work, output))
    require(plan["parent"] == PARENT and plan["candidate"] == CANDIDATE, "product SHA contract changed")
    require(plan["profile"] == {"opt_level": 3, "lto": "off", "debug": 0,
                               "codegen_units": 128, "default_features": True}, "frozen research profile changed")
    source = work / "source"
    require(not source.exists() and not output.exists(), "never reuse source/build output from an earlier run")
    output.mkdir(parents=True)
    for sha in (PARENT, CANDIDATE):
        require(checked(["git", "rev-parse", "--verify", sha + "^{commit}"], cwd=repository) == sha,
                "checkout does not contain the required immutable product commit")
    step("product-worktree", ["git", "worktree", "add", "--detach", str(source), PARENT], repository, None, 180)
    step("product-full-checkout", ["git", "sparse-checkout", "disable"], source, None, 180)
    builds = {}
    for arm in ("parent", "candidate"):
        sha = plan[arm]
        step(arm + "-checkout", ["git", "checkout", "--detach", sha], source, None, 180)
        require(checked(["git", "rev-parse", "HEAD"], cwd=source) == sha, "actual checkout SHA differs")
        require(not checked(["git", "status", "--porcelain=v1", "--untracked-files=all"], cwd=source),
                "original product worktree is not clean")
        env, environment = clean_environment(work, arm)
        destination = output / arm
        destination.mkdir()
        receipt = {"sha": sha, "tree": checked(["git", "rev-parse", "HEAD^{tree}"], cwd=source),
                   "source_path": str(source), "source_path_is_identical_between_arms": True,
                   "environment": environment, "complete": False,
                   "scope": "complete default service; O3/LTO-off/debug0/CGU128; not default ThinLTO",
                   "topology_binary_contract": "primary and replica use this arm's one frozen server ELF"}
        save(destination / "identity.json", receipt)
        try:
            manifest_logs = step(arm + "-source-manifest", ["python3", "-B", "tools/source_manifest.py", "check"],
                                 source, env, 180)
            manifest_check = json.loads(Path(manifest_logs[0]).read_text())
            require(manifest_check.get("passed") is True and manifest_check.get("failures") == [],
                    "original immutable product manifest did not pass")
            require(not checked(["git", "status", "--porcelain=v1", "--untracked-files=all"], cwd=source),
                    "manifest checking changed the original source")
            receipt.update(source_manifest_sha256=digest(source / SOURCE_MANIFEST),
                           source_manifest_check=manifest_check, sources=source_hashes(source))
            for tool, command in (("rustc", ["rustc", "-Vv"]), ("cargo", ["cargo", "--version"])):
                logs = step(arm + "-" + tool + "-version", command, source, env, 120)
                version = Path(logs[0]).read_text().strip()
                require(version.startswith(tool + " " + TOOLCHAIN + " "), "wrong actual " + tool + " toolchain")
                receipt[tool] = version
            save(destination / "identity.json", receipt)
            command = ["cargo", "build", "--locked", "--release", "-vv", "-p", "nazo-state-server",
                       "--bin", "nazo-state-server", "--message-format=json-render-diagnostics"]
            logs = step(arm + "-build", command, source, env, 2400)
            receipt.update(cargo_stdout_sha256=digest(logs[0]), cargo_stderr_sha256=digest(logs[1]),
                           cargo_verbose_build_script_lines=[])
            artifacts, relevant = parse_artifacts(logs[0], source, receipt["cargo_verbose_build_script_lines"])
            invocations = parse_rustc(logs[1], source)
            for name, artifact in relevant.items():
                require(invocations[name]["features"] == sorted(artifact["features"]),
                        "Cargo/rustc feature identities differ: " + name)
            binary = relevant["service_bin"].get("executable")
            require(binary is not None, "actual service executable is absent")
            original_elf = elf_identity(binary)
            shutil.copy2(binary, destination / "server")
            frozen_elf = elf_identity(destination / "server")
            require((original_elf["bytes"], original_elf["sha256"]) == (frozen_elf["bytes"], frozen_elf["sha256"]),
                    "frozen server differs from the actual Cargo executable")
            receipt.update(artifacts=list(relevant.values()), relevant_artifacts=relevant,
                           all_artifacts=artifacts, rustc_invocations=invocations,
                           artifact_sha256={name: digest(name) for item in artifacts for name in item["filenames"]
                                            if Path(name).is_file()},
                           server=str(destination / "server"), server_sha256=frozen_elf["sha256"],
                           original_elf=original_elf, frozen_elf=frozen_elf)
            require(source_hashes(source) == receipt["sources"], "production source changed during build")
            require(not checked(["git", "status", "--porcelain=v1", "--untracked-files=all"], cwd=source),
                    "build left source changes or nonignored generated files")
            require(digest(source / SOURCE_MANIFEST) == receipt["source_manifest_sha256"], "source manifest changed during build")
            receipt.update(sources_unchanged=True, final_git_status_clean=True, complete=True)
            builds[arm] = receipt
        except BaseException as error:
            receipt["failure"] = repr(error)
            raise
        finally:
            save(destination / "identity.json", receipt)
    changed = {name for name in builds["parent"]["sources"] | builds["candidate"]["sources"]
               if builds["parent"]["sources"].get(name) != builds["candidate"]["sources"].get(name)}
    require(changed == EXPECTED_DELTA, "production/test source delta differs from the frozen two-file change")
    save(output / "source-pair.json", {"parent": PARENT, "candidate": CANDIDATE,
         "changed": sorted(changed), "same_source_path": str(source), "independent_targets": True,
         "features_equal": all(builds["parent"]["relevant_artifacts"][name]["features"] ==
                               builds["candidate"]["relevant_artifacts"][name]["features"] for name in TARGETS)})
    step("product-source-diff", ["git", "diff", "--no-ext-diff", PARENT, CANDIDATE, "--", *PRODUCTION_INPUTS],
         source, None, 60)
    for arm in builds:
        require(digest(builds[arm]["server"]) == builds[arm]["server_sha256"], "server ELF changed after freezing")
    here = Path(__file__).resolve().parent
    driver_source = here / "driver.rs"
    driver_source_hash = digest(driver_source)
    driver = output / "driver"
    flags = ["rustc", "--edition=2024", "-C", "opt-level=3", "-C", "lto=off", "-C", "debuginfo=0",
             "-C", "codegen-units=128", "-C", "debug-assertions=off", "-C", "overflow-checks=off"]
    step("driver-tests-build", [*flags, "--test", str(driver_source), "-o", str(output / "driver-tests")],
         repository, env, 120)
    tested = step("driver-tests-run", [str(output / "driver-tests"), "--test-threads=1", "--color=never"],
                  repository, env, 60)
    summaries = re.findall(r"^test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in .+$",
                           Path(tested[0]).read_text(), re.MULTILINE)
    require(len(summaries) == 1 and int(summaries[0]) == 6, "the frozen six ordinary driver controls did not all execute and pass")
    step("driver-build", [*flags, str(driver_source), "-o", str(driver)], repository, env, 120)
    require(digest(driver_source) == driver_source_hash, "driver source changed during its builds")
    save(output / "driver-identity.json", {"source_sha256": driver_source_hash, "command_prefix": flags,
         "binary_sha256": digest(driver), "elf": elf_identity(driver),
         "unit_test_count": int(summaries[0]), "unit_test_elf": elf_identity(output / "driver-tests"),
         "unit_test_stdout_sha256": digest(tested[0]), "unit_test_stderr_sha256": digest(tested[1]),
         "rustc": builds["candidate"]["rustc"], "freshly_compiled": True})
    return builds, driver

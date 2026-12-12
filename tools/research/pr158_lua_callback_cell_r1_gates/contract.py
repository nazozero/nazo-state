"""Frozen public-callback contract; no product source, dependency or feature edits."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib

from owned import require

HERE = Path(__file__).resolve().parent
ORACLE_PATH = "tools/research/pr158_lua_callback_cell_r1/callback_contract.rs"
ORACLE_NAMES = sorted((
    "nested_coroutine_callbacks_restore_parent_arguments_and_gc_roots",
    "error_and_panic_restore_parent_state_with_traceback_capture",
    "unrooted_callback_releases_capture_once_after_gc",
    "last_function_handle_owns_state_without_a_callback_cycle",
    "scoped_callback_coroutine_calls_keep_invalidation_and_borrow_rules",
    "userdata_method_callbacks_keep_the_current_coroutine_stack",
    "retained_public_payload_after_owner_drop_keeps_original_fallback_error",
))
LUA_PATHS = {
    "lua-parse": "crates/nazo-lua-parser",
    "lua-gc": "crates/nazo-lua-gc",
    "lua-types": "crates/nazo-lua-types",
    "lua-vm": "crates/nazo-lua-vm",
    "lua-stdlib": "crates/nazo-lua-stdlib",
    "omnilua": "crates/nazo-lua-runtime",
    "lua-lex": "crates/nazo-lua-lexer",
}
ROOT_PACKAGE = "pr158-lua-callback-cell-oracle"
ROOT_TARGET = "pr158_callback_contract"
O0_PROFILE = {"opt_level": "0", "debuginfo": 0, "debug_assertions": True,
              "overflow_checks": True}


def identity(path):
    path = Path(path)
    with path.open("rb") as stream:
        return {"bytes": path.stat().st_size,
                "sha256": hashlib.file_digest(stream, "sha256").hexdigest()}


def source_pins():
    pins = json.loads((HERE / "product-pins.json").read_text())
    require(pins["frozen"] is True and set(pins["arms"]) == {"parent", "candidate"},
            "source pair is not frozen")
    for row in pins["arms"].values():
        for field in ("commit", "tree"):
            value = row[field]
            require(len(value) == 40 and set(value) <= set("0123456789abcdef"),
                    "unfrozen source identity")
    return pins


def helper_check(harness):
    rows = json.loads((HERE / "helper-pins.json").read_text())
    for relative, wanted in rows.items():
        require(identity(HERE / relative) == wanted, "gate helper changed: " + relative)
    workflow = source_pins()["workflow"]
    require(identity(HERE / workflow) == identity(harness / ".github/workflows" / workflow),
            "published workflow differs from frozen helper copy")
    normal = json.loads((HERE / "normal-helper-pins.json").read_text())
    for relative, wanted in normal.items():
        require(identity(harness / relative) == wanted,
                "inherited normal helper changed: " + relative)
    def git(*args):
        return subprocess.check_output(["git", "-C", str(harness), *args], text=True, timeout=60).strip()
    head, tree = git("rev-parse", "HEAD"), git("rev-parse", "HEAD^{tree}")
    require(not os.environ.get("GITHUB_SHA") or head == os.environ["GITHUB_SHA"],
            "checkout helper differs from workflow commit")
    require(not git("status", "--porcelain", "--untracked-files=all"), "helper checkout is dirty")
    return {"helper_pins": identity(HERE / "helper-pins.json"),
            "product_pins": identity(HERE / "product-pins.json"), "files": rows,
            "harness_commit": head, "harness_tree": tree, "normal_helper_files": normal}


def source_check(repo, role):
    wanted = source_pins()["arms"][role]
    def git(*args):
        return subprocess.check_output(["git", "-C", str(repo), *args], text=True, timeout=60).strip()
    head, tree = git("rev-parse", "HEAD"), git("rev-parse", "HEAD^{tree}")
    require(head == wanted["commit"] and tree == wanted["tree"], "source commit/tree mismatch")
    require(git("cat-file", "-p", "HEAD").split("\n\n", 1)[0].splitlines().count(
        "parent " + wanted["parent"]) == 1, "source does not name the frozen parent")
    parents = [line for line in git("cat-file", "-p", "HEAD").split("\n\n", 1)[0].splitlines()
               if line.startswith("parent ")]
    require(parents == ["parent " + wanted["parent"]], "source has extra/different parent")
    require(not git("status", "--porcelain", "--untracked-files=all"), "source checkout is dirty")
    actual = {}
    for relative, row in wanted["files"].items():
        actual[relative] = identity(repo / relative)
        require(actual[relative] == {key: row[key] for key in ("bytes", "sha256")},
                "source file mismatch: " + relative)
    manifest = json.loads((repo / "docs/convergence/source-manifest.json").read_text())
    require(len(manifest["files"]) == wanted["manifest_entries"] == 2727,
            "unexpected complete source manifest entry count")
    return {"commit": head, "tree": tree, "clean": True, "files": actual}


def configure_o0(target):
    removed = []
    for name in list(os.environ):
        if name.startswith(("CARGO_PROFILE_", "CARGO_TARGET_")) or name in {
            "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTDOC", "CARGO",
            "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTC_BOOTSTRAP", "RUSTUP_TOOLCHAIN",
            "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_RUSTDOCFLAGS",
        }:
            removed.append(name)
            del os.environ[name]
    values = {"CARGO_TARGET_DIR": str(target), "CARGO_BUILD_JOBS": "1", "CARGO_INCREMENTAL": "0",
              "CARGO_TERM_COLOR": "never", "RUST_BACKTRACE": "1", "PYTHONDONTWRITEBYTECODE": "1"}
    for profile in ("DEV", "TEST"):
        for name, value in {"OPT_LEVEL": "0", "DEBUG": "0", "CODEGEN_UNITS": "256", "LTO": "off",
                            "DEBUG_ASSERTIONS": "true", "OVERFLOW_CHECKS": "true"}.items():
            values["CARGO_PROFILE_" + profile + "_" + name] = value
    os.environ.update(values)
    return {"set": values, "removed_names": sorted(removed),
            "gc_quarantine": os.environ.get("LUA_RS_GC_QUARANTINE")}


def lock_registry(path):
    return sorted(({key: package[key] for key in ("name", "version", "source", "checksum")}
                   for package in tomllib.loads(Path(path).read_text())["package"]
                   if package.get("source", "").startswith("registry+")),
                  key=lambda row: (row["name"], row["version"], row["source"]))


def require_success(summary, role):
    require(summary.get("complete") is True and summary.get("contracts_validated") is True,
            "semantic arm is incomplete: " + role)
    require(summary.get("role") == role and summary.get("scope") == "external-o0-semantics",
            "wrong semantic arm/scope")
    require(summary.get("performance_executions") == 0 and summary.get("failures") == [],
            "unexpected semantic execution/failure state")
    require(summary.get("all_owned_groups_quiescent") is True, "semantic processes not quiescent")
    for stage in summary["stages"]:
        require(stage.get("complete") is True and stage.get("exit_code") == 0
                and stage.get("waited") is True and stage.get("quiescent") is True,
                "semantic stage did not finish cleanly: " + stage["name"])
    wanted = source_pins()["arms"][role]
    for key in ("source_before", "source_after"):
        require(summary[key]["commit"] == wanted["commit"] and summary[key]["tree"] == wanted["tree"]
                and summary[key]["clean"] is True, "semantic source identity differs")
    require(summary["source_before"] == summary["source_after"], "source changed across gate")
    tests = summary.get("test_runs", [])
    require(len(tests) == 1 and tests[0].get("complete") is True
            and tests[0].get("listed_names") == ORACLE_NAMES
            and tests[0].get("announced_tests") == [7]
            and tests[0].get("actual_summary") == [["ok", "7", "0", "0", "0", "0"]]
            and tests[0].get("exit_code") == 0, "actual seven-test result absent or different")
    require(set(summary["elf_bodies"]) == {"callback-contract"}
            and summary["elf_bodies"]["callback-contract"]["roundtrip_verified"] is True,
            "actual lossless semantic ELF body absent")
    require(summary["build"]["fresh_all_local"] is True, "fresh first-party producer proof absent")
    require(summary["wrapper_before"] == summary["wrapper_after"], "wrapper input changed")
    return summary

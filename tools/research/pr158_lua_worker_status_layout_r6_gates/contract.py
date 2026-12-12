"""Frozen c721 lazy owner source leaves, full-default tests and no-Lua build contract."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib

from owned import require

HERE = Path(__file__).resolve().parent
WORK_PREFIX = "script::work::tests::"
LIFECYCLE_PREFIX = "script::work::lifecycle_tests::"
TARGET_NAME = LIFECYCLE_PREFIX + "unused_real_tcp_owner_has_no_worker_channel_or_extra_source_lease"
HEALTHY_NAME = WORK_PREFIX + "healthy_task_releases_runtime_delivery_and_task_tails_before_the_next_receive"
NEW_NAMES = [LIFECYCLE_PREFIX + name for name in (
    "real_bind_defers_only_network_owner_resources_and_preserves_first_and_warm_script_routes",
    "two_reactors_share_one_first_owner_while_source_prelude_reenters_shutdown_and_blocks",
    "real_first_handoff_source_panic_retires_the_socket_and_keeps_terminal_sender_disconnected",
    "linux_first_worker_keeps_bind_affinity_when_its_real_reactor_is_narrowed",
    "terminal_shutdown_keeps_the_unused_network_owner_absent",
    "real_spawn_refusal_exposes_its_activation_boundary_and_releases_every_owner",
    "linux_capture_refusal_keeps_original_bind_time_inheritance_available",
    "linux_equal_inherited_mask_never_attempts_an_affinity_set",
    "linux_startup_refusal_reaps_the_thread_outside_shutdown_lock_before_retry",
)]
EMBEDDED_NAME = "embedded::worker_lifecycle_tests::embedded_command_and_request_lua_keep_the_network_executor_unconfigured"
ORIGINAL_NAMES = [WORK_PREFIX + name for name in (
    "panicking_worker_disconnects_before_releasing_its_claim",
    "failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions",
    "failed_dispatch_keeps_reactor_connections_alive",
    "accepted_task_is_retired_when_source_panics_before_entering_its_view",
    "healthy_task_releases_runtime_delivery_and_task_tails_before_the_next_receive",
)]
TEST_NAMES = [TARGET_NAME, *NEW_NAMES, EMBEDDED_NAME, *ORIGINAL_NAMES]
SERVER_FEATURES = ["cluster", "default", "json", "lua", "probabilistic", "replication",
                   "search", "sentinel", "timeseries", "vector"]
NO_LUA_SERVER_FEATURES = [name for name in SERVER_FEATURES if name not in ("default", "lua")]
CORE_FEATURES = ["fixed-clock", "json", "key-watch", "persistence", "probabilistic",
                 "replication", "search", "timeseries", "vector"]
CORE_PACKAGES = {"nazo-state", "nazo-state-server", "nazo-linux-io", "nazo-regex"}
LUA_PACKAGES = {"nazo-lua-libraries", "omnilua", "lua-vm", "lua-types", "lua-gc",
                "lua-stdlib", "lua-parse", "lua-lex"}
O0_PROFILE = {"opt_level": "0", "debuginfo": 0, "debug_assertions": True,
              "overflow_checks": True}


def identity(path):
    path = Path(path)
    with path.open("rb") as stream:
        return {"bytes": path.stat().st_size,
                "sha256": hashlib.file_digest(stream, "sha256").hexdigest()}


def source_pins():
    pins = json.loads((HERE / "product-pins.json").read_text())
    require(pins["frozen"] is True, "source identities are placeholders; root must freeze both manifests/commits")
    require(set(pins["arms"]) == {"parent", "candidate"}, "unexpected source arms")
    for row in pins["arms"].values():
        for field in ("commit", "tree", "sole_parent"):
            value = row[field]
            require(len(value) == 40 and set(value) <= set("0123456789abcdef"), "unfrozen source identity")
    return pins


def helper_check(harness):
    rows = json.loads((HERE / "helper-pins.json").read_text())
    for relative, wanted in rows.items():
        require(identity(HERE / relative) == wanted, "gate helper changed: " + relative)
    pins = source_pins()
    workflow = pins["workflow"]
    require(identity(HERE / workflow) == identity(harness / ".github/workflows" / workflow),
            "published workflow differs from the frozen helper copy")
    require(identity(HERE / "engine-ci.yml") == identity(harness / ".github/workflows/ci.yml"),
            "ordinary CI source differs from the reviewed copy")
    head = subprocess.check_output(["git", "-C", str(harness), "rev-parse", "HEAD"], text=True, timeout=60).strip()
    tree = subprocess.check_output(["git", "-C", str(harness), "rev-parse", "HEAD^{tree}"], text=True, timeout=60).strip()
    require(not os.environ.get("GITHUB_SHA") or head == os.environ["GITHUB_SHA"], "checkout helper differs from workflow commit")
    return {"helper_pins": identity(HERE / "helper-pins.json"),
            "product_pins": identity(HERE / "product-pins.json"), "files": rows,
            "harness_commit": head, "harness_tree": tree}


def source_check(repo, role):
    wanted = source_pins()["arms"][role]
    def git(*args):
        return subprocess.check_output(["git", "-C", str(repo), *args], text=True, timeout=60).strip()
    head, tree = git("rev-parse", "HEAD"), git("rev-parse", "HEAD^{tree}")
    require(head == wanted["commit"] and tree == wanted["tree"], "source commit/tree mismatch")
    require(git("rev-parse", "HEAD^") == wanted["sole_parent"], "source sole parent differs")
    require(len(git("rev-list", "--parents", "-n", "1", "HEAD").split()) == 2, "source is not a single-parent leaf")
    status = git("status", "--porcelain", "--untracked-files=all")
    require(not status, "source checkout is not clean")
    actual = {}
    for relative, row in wanted["files"].items():
        actual[relative] = identity(repo / relative)
        require(actual[relative] == {key: row[key] for key in ("bytes", "sha256")},
                "source file mismatch: " + relative)
        require(git("rev-parse", "HEAD:" + relative) == row["git_blob"], "source blob differs: " + relative)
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
              "CARGO_TERM_COLOR": "never", "NAZO_NETWORK_IO": "epoll", "RUST_BACKTRACE": "1",
              "PYTHONDONTWRITEBYTECODE": "1"}
    for profile in ("DEV", "TEST"):
        for name, value in {"OPT_LEVEL": "0", "DEBUG": "0", "CODEGEN_UNITS": "256", "LTO": "off",
                            "DEBUG_ASSERTIONS": "true", "OVERFLOW_CHECKS": "true"}.items():
            values["CARGO_PROFILE_" + profile + "_" + name] = value
    os.environ.update(values)
    return {"set": values, "removed_names": sorted(removed)}


def local_package(repo, source):
    source = Path(source).resolve()
    require(source.is_relative_to(repo), "local source outside frozen checkout")
    directory = source.parent
    while directory.is_relative_to(repo):
        manifest = directory / "Cargo.toml"
        if manifest.is_file():
            parsed = tomllib.loads(manifest.read_text())
            if "package" in parsed:
                return parsed["package"]["name"], manifest
        directory = directory.parent
    raise ValueError("no local manifest owns " + str(source))


def lock_registry(repo):
    return sorted(({key: package[key] for key in ("name", "version", "source", "checksum")}
                   for package in tomllib.loads((repo / "Cargo.lock").read_text())["package"]
                   if package.get("source", "").startswith("registry+")),
                  key=lambda row: (row["name"], row["version"], row["source"]))

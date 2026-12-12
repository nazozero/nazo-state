"""Fixed U/D source and full-default diagnostic correctness contract."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib

from owned import require

HERE = Path(__file__).resolve().parent
GATE_COMMANDS = json.loads((HERE / "GATE_COMMANDS.json").read_text())
DIAGNOSTIC_CFG = "nazo_research_lua_stages"
DIAGNOSTIC_FLAGS = GATE_COMMANDS["diagnostic_rustflags"]
COMMON_ORACLE_FILES = ["crates/nazo-state-server/tests/lua_runtime.rs",
                       "crates/nazo-state-server/tests/protocol/lua_bootstrap.rs"]
RUNTIME_INVENTORY = [
    "function_state_and_cached_callbacks_move_between_workers",
    "script_and_function_settings_share_only_their_own_lifecycle",
    "lua51_constants_preserve_first_zero_sign_per_function",
    "lua_collection_at_its_quota_preserves_weak_tables_and_suspended_upvalues",
]


def arm_contract(role):
    return GATE_COMMANDS["arms"][role]


SERVER_FEATURES = ["cluster", "default", "json", "lua", "probabilistic", "replication",
                   "search", "sentinel", "timeseries", "vector"]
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
    require(pins["frozen"] is True, "source identities must be real frozen objects")
    require(set(pins["arms"]) == {"parent", "native"}, "unexpected source arms")
    for row in pins["arms"].values():
        for field in ("commit", "tree"):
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
    normal = json.loads((HERE / "normal-helper-pins.json").read_text())
    for relative, wanted in normal.items():
        require(identity(harness / relative) == wanted, "inherited normal helper changed: " + relative)
    require(not subprocess.check_output(["git", "-C", str(harness), "status", "--porcelain", "--untracked-files=all"],
                                        text=True, timeout=60).strip(), "helper checkout is dirty")
    head = subprocess.check_output(["git", "-C", str(harness), "rev-parse", "HEAD"], text=True, timeout=60).strip()
    tree = subprocess.check_output(["git", "-C", str(harness), "rev-parse", "HEAD^{tree}"], text=True, timeout=60).strip()
    require(not os.environ.get("GITHUB_SHA") or head == os.environ["GITHUB_SHA"], "checkout helper differs from workflow commit")
    return {"helper_pins": identity(HERE / "helper-pins.json"),
            "product_pins": identity(HERE / "product-pins.json"), "files": rows,
            "harness_commit": head, "harness_tree": tree, "normal_helper_files": normal}


def source_check(repo, role):
    wanted = source_pins()["arms"][role]
    def git(*args):
        return subprocess.check_output(["git", "-C", str(repo), *args], text=True, timeout=60).strip()
    head, tree = git("rev-parse", "HEAD"), git("rev-parse", "HEAD^{tree}")
    require(head == wanted["commit"] and tree == wanted["tree"], "source commit/tree mismatch")
    parents = git("rev-list", "--parents", "-n", "1", "HEAD").split()[1:]
    require(parents == wanted["parents"], "source actual parent chain differs")
    status = git("status", "--porcelain", "--untracked-files=all")
    require(not status, "source checkout is not clean")
    actual = {}
    for relative, row in wanted["files"].items():
        actual[relative] = identity(repo / relative)
        require(actual[relative] == {key: row[key] for key in ("bytes", "sha256")},
                "source file mismatch: " + relative)
        require(git("rev-parse", "HEAD:" + relative) == row["git_blob"], "source blob differs: " + relative)
    for relative in wanted["absent_files"]:
        result = subprocess.run(["git", "-C", str(repo), "cat-file", "-e", "HEAD:" + relative],
                                capture_output=True, timeout=60)
        require(result.returncode != 0 and not (repo / relative).exists(),
                "unexpected diagnostic-only file in U: " + relative)
    return {"commit": head, "tree": tree, "parents": parents, "clean": True,
            "files": actual, "absent_files": wanted["absent_files"]}


def configure_o0(target, role):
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
              "PYTHONDONTWRITEBYTECODE": "1", "NAZO_LUA_STAGE_WINDOW": "off"}
    os.environ.pop("NAZO_LUA_STAGE_DIR", None)
    if role == "native":
        values["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(DIAGNOSTIC_FLAGS)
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

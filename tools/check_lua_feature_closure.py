#!/usr/bin/env python3
"""Verify a fresh, selected normal server build; never launches Cargo or products."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SERVER = ROOT / "crates/nazo-state-server"
VM_PACKAGES = {
    "omnilua", "nazo-lua-libraries", "lua-code", "lua-gc", "lua-lex",
    "lua-parse", "lua-stdlib", "lua-types", "lua-vm",
}
EXTRA_FEATURES = {"json", "vector", "probabilistic", "sentinel"}
FORBIDDEN_OVERRIDES = (
    "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_TARGET",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return {"sha256": h.hexdigest(), "bytes": path.stat().st_size}


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def source():
    require(not git("status", "--porcelain", "--untracked-files=no"), "tracked source is dirty")
    return {
        "head": git("rev-parse", "HEAD"),
        "tree": git("rev-parse", "HEAD^{tree}"),
        "files": {name: digest(ROOT / name) for name in (
            "Cargo.toml", "Cargo.lock", "crates/nazo-state-server/Cargo.toml",
            "crates/nazo-state-server/build.rs", "docs/convergence/source-manifest.json",
            "tools/check_lua_feature_closure.py",
        )},
    }


def save(output, receipt):
    pending = output / "receipt.json.tmp"
    pending.write_text(json.dumps(receipt, indent=2) + "\n")
    pending.replace(output / "receipt.json")


def verify(output, target, features, receipt):
    require(receipt["source"] == source(), "source changed after prepare")
    require(receipt["target"] == str(target) and receipt["features"] == features, "prepare contract changed")
    require(receipt["target_created_empty_by_prepare"] is True, "missing fresh-target anchor")
    require((output / "rustc-version.txt").read_text().startswith("rustc 1.100.0 "), "wrong rustc")
    require((output / "cargo-version.txt").read_text().startswith("cargo 1.100.0 "), "wrong Cargo")
    rows = []
    finished = []
    for line in (output / "build.jsonl").read_text().splitlines():
        if not line.strip():
            continue
        item = json.loads(line)
        if item.get("reason") == "compiler-artifact":
            rows.append(item)
        elif item.get("reason") == "build-finished":
            finished.append(item.get("success"))
    require(finished == [True] and rows, "normal build did not finish successfully")
    identities = {}
    artifacts = []
    package_names = set()
    native_features = {"fixed-clock", "json", "key-watch", "persistence", "search"}
    native_features.update(set(features) & {"vector", "probabilistic"})
    required = {"server_library": [], "server_binary": [], "native_library": []}
    for row in rows:
        require(row["fresh"] is False, "fresh target unexpectedly reused an artifact")
        require(row["profile"]["test"] is False, "test artifact cannot prove a normal closure")
        kind = row["target"]["kind"]
        require(not ({"test", "bench", "example"} & set(kind)), "non-normal target in build")
        manifest = Path(row["manifest_path"]).resolve(strict=True)
        package = tomllib.loads(manifest.read_text())["package"]["name"]
        package_names.add(package)
        require(package not in VM_PACKAGES, f"Lua implementation package in normal closure: {package}")
        files = []
        for filename in row["filenames"]:
            file = Path(filename).resolve(strict=True)
            require(file.is_relative_to(target) and file.is_file(), "artifact escaped the fresh target")
            key = str(file)
            if key not in identities:
                identities[key] = digest(file)
            files.append({"reported_path": filename, "resolved_path": key})
        record = {
            "package_id": row["package_id"], "package_name": package,
            "manifest_path": str(manifest), "manifest_identity": digest(manifest),
            "target": row["target"], "features": row["features"],
            "profile": row["profile"], "fresh": row["fresh"],
            "files": files, "executable": row["executable"],
        }
        artifacts.append(record)
        if package == "nazo-state-server":
            require(manifest == SERVER / "Cargo.toml", "server manifest is not this checkout")
            require(sorted(row["features"]) == features, "server feature union changed")
            path = Path(row["target"]["src_path"]).resolve(strict=True)
            if kind == ["lib"]:
                require(path == SERVER / "src/lib.rs" and row["target"]["name"] == "nazo_state_server", "wrong normal server library")
                require(any(Path(name).suffix == ".rlib" for name in row["filenames"]), "server library has no rlib")
                required["server_library"].append(record)
            elif kind == ["bin"]:
                require(path == SERVER / "src/main.rs" and row["target"]["name"] == "nazo-state-server", "wrong normal server binary")
                require(row["executable"] is not None, "server binary has no executable")
                require(str(Path(row["executable"]).resolve(strict=True)) in identities, "server executable lacks identity")
                required["server_binary"].append(record)
        if package == "nazo-state" and kind == ["lib"]:
            require(manifest == ROOT / "Cargo.toml", "native manifest is not this checkout")
            require(Path(row["target"]["src_path"]).resolve(strict=True) == ROOT / "src/lib.rs", "wrong native library source")
            require(set(row["features"]) == native_features, "native feature union changed")
            required["native_library"].append(record)
    require(all(len(value) == 1 for value in required.values()), "missing or duplicate required normal target")
    tree_lines = (output / "normal-build-tree.txt").read_text().splitlines()
    tree_names = {line.split()[0] for line in tree_lines if line.strip() and not line.startswith("[")}
    require("nazo-state-server" in tree_names, "selected tree has no server root")
    require(not (tree_names & VM_PACKAGES), "supporting normal/build tree includes Lua packages")
    require(receipt["source"] == source(), "source changed while verifying")
    receipt.update(
        complete=True, phase="verified", normal_artifacts=artifacts,
        artifact_identities=identities, actual_packages=sorted(package_names),
        selected_targets=required, forbidden_packages=sorted(VM_PACKAGES),
        forbidden_packages_observed=[], supporting_tree_packages=sorted(tree_names),
        tree_scope="Selected normal/build tree is supplementary; actual normal compiler-artifact rows are the closure evidence.",
        evidence_files={name: digest(output / name) for name in (
            "build.jsonl", "build.stderr.log", "normal-build-tree.txt", "tree.stderr.log",
            "rustc-version.txt", "cargo-version.txt",
        )},
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=["prepare", "check"])
    parser.add_argument("--features", default="")
    parser.add_argument("--target-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    words = args.features.split(",") if args.features else []
    require(len(words) == len(set(words)), "duplicate feature")
    features = sorted(words)
    require(set(features) in (set(), EXTRA_FEATURES), "only the two explicit no-Lua configurations are accepted")
    target = args.target_dir.resolve()
    output = args.output.resolve()
    require(not target.is_relative_to(ROOT) and not output.is_relative_to(ROOT), "CI evidence and target must be outside the source checkout")
    require(not target.is_relative_to(output) and not output.is_relative_to(target), "evidence cannot contain product artifacts")
    overrides = {name: os.environ.get(name) for name in FORBIDDEN_OVERRIDES}
    require(not any(overrides.values()), "compiler/target environment override is not allowed")
    if args.phase == "prepare":
        require(not output.exists() and not args.output.is_symlink(), "output already exists")
        require(not target.exists() and not args.target_dir.is_symlink(), "target already exists")
        output.mkdir(parents=True)
        receipt = {"version": 1, "complete": False, "phase": "preparing", "features": features, "target": str(target)}
    else:
        receipt = json.loads((output / "receipt.json").read_text())
        require(receipt["phase"] == "prepared" and receipt["complete"] is False, "prepare receipt is not usable")
    try:
        if args.phase == "prepare":
            target.mkdir(parents=True)
            require(not any(target.iterdir()), "new target is not empty")
            receipt.update(
                phase="prepared", source=source(), target_created_empty_by_prepare=True,
                normal_command=["cargo", "+1.100.0", "build", "--locked", "-p", "nazo-state-server", "--no-default-features"] + (["--features", args.features] if features else []) + ["--lib", "--bin", "nazo-state-server", "--message-format=json", "--target-dir", str(target)],
                environment={name: os.environ.get(name) for name in (*FORBIDDEN_OVERRIDES, "CARGO_INCREMENTAL", "CARGO_BUILD_JOBS", "CARGO_TARGET_DIR")},
                platform=platform.platform(), executable_products_run_by_verifier=False,
            )
        else:
            verify(output, target, features, receipt)
        save(output, receipt)
    except BaseException as error:
        receipt.update(complete=False, failure={"type": type(error).__name__, "message": str(error)})
        save(output, receipt)
        raise
    print(json.dumps({"complete": receipt["complete"], "phase": receipt["phase"], "receipt": str(output / "receipt.json")}))


if __name__ == "__main__":
    main()

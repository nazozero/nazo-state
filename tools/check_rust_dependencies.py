#!/usr/bin/env python3
"""Audit the locked product graph for native implementation build paths.

This is a reproducible source/dependency check, not a claim that static analysis
can prove the behavior of arbitrary build scripts. Rust bindings to operating
system interfaces are allowed. Standalone test probes are outside the product
graph and are deliberately excluded from the workspace source scan.
"""
import argparse
from collections import deque
import hashlib
import json
import os
from pathlib import Path
import subprocess


NATIVE_BUILD_PACKAGES = {"cc", "cmake", "cxx", "cxx-build", "autotools", "vcpkg"}
OS_LINKS = {"c", "m", "dl", "rt", "pthread", "resolv", "System"}
# This Rust crate uses Cargo's single-version `links` identity for its macro/CLI
# wire schema. Its pinned build.rs only emits schema hashes and Rust env vars;
# it does not compile or link a native implementation. Keep other versions and
# packages subject to the ordinary link check.
RUST_METADATA_IDENTITIES = {("wasm-bindgen-shared", "0.2.130", "wasm_bindgen")}
NATIVE_SUFFIXES = {".c", ".cc", ".cpp", ".cxx", ".m", ".mm", ".a", ".lib", ".so"}
SUPPORTED_TARGETS = ("x86_64-unknown-linux-gnu", "x86_64-apple-darwin", "aarch64-apple-darwin", "x86_64-pc-windows-msvc")
TEST_DIRECTORIES = {"tests", "test", "benches", "examples"}


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def audit(metadata, target_triple, active):
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    roots = sorted(metadata["workspace_members"])
    paths = {root: [root] for root in roots}
    pending = deque(roots)
    while pending:
        node = pending.popleft()
        for dependency in nodes[node]["deps"]:
            if not any(kind["kind"] in (None, "build") for kind in dependency["dep_kinds"]):
                continue
            child = dependency["pkg"]
            # Metadata can include inactive weak feature edges (e.g. ring?/alloc).
            # Ask Cargo which packages actually build for this target.
            package = packages[child]
            if (package["name"], package["version"]) not in active:
                continue
            if child not in paths:
                paths[child] = paths[node] + [child]
                pending.append(child)

    covered = {(packages[p]["name"], packages[p]["version"]) for p in paths}
    if not active or active - covered:
        raise ValueError(f"Cargo tree and metadata disagree on {target_triple}: {active - covered}")

    def label(package_id):
        package = packages[package_id]
        return f"{package['name']}@{package['version']}"

    violations = []
    build_scripts = []
    workspace = Path(metadata["workspace_root"])
    for package_id in sorted(paths, key=label):
        package = packages[package_id]
        dependency_path = list(map(label, paths[package_id]))
        if package["name"] in NATIVE_BUILD_PACKAGES:
            violations.append({"kind": "native implementation toolchain", "path": dependency_path})
        metadata_identity = (package["name"], package["version"], package.get("links"))
        if (package.get("links") and package["links"] not in OS_LINKS
                and metadata_identity not in RUST_METADATA_IDENTITIES):
            violations.append({"kind": "non-OS native link", "path": dependency_path,
                               "links": package["links"]})
        for target in package["targets"]:
            if "custom-build" in target["kind"]:
                source = Path(target["src_path"])
                build_scripts.append({"package": label(package_id), "file": source.name,
                                      "sha256": sha256(source)})
        package_root = Path(package["manifest_path"]).parent
        # These are implementation source directories, not the independent
        # reference checkouts installed in the repository root by behavior CI.
        sources = [path for path in package_root.iterdir() if path.is_file()]
        for directory in ("src", "vendor", "native", "include"):
            for current, children, files in os.walk(package_root / directory):
                children[:] = [name for name in children if name not in TEST_DIRECTORIES
                               and name not in {"target", ".git"}]
                sources.extend(Path(current) / name for name in files)
        for source in sorted(sources):
            if source.suffix not in NATIVE_SUFFIXES or not source.is_file():
                continue
            relative = source.relative_to(package_root)
            if any(part in TEST_DIRECTORIES or part in {"target", ".git", "research", "tools"}
                   for part in relative.parts[:-1]):
                continue
            violations.append({"kind": "native implementation source or precompiled library",
                               "path": dependency_path, "file": str(relative),
                               "sha256": sha256(source)})
    lock = workspace / "Cargo.lock"
    return {"passed": not violations,
            "scope": "all workspace members and transitive dependencies; all features; normal and build dependencies",
            "target": target_triple,
            "os_interface_bindings": "allowed; native implementations beyond OS interfaces require removal",
            "rust_metadata_identities": sorted([list(identity) for identity in RUST_METADATA_IDENTITIES]),
            "excluded": "dev dependency edges and standalone tests, benchmarks, examples, tools, research",
            "cargo_lock_sha256": sha256(lock),
            "product_packages": sorted(map(label, paths)),
            "build_scripts": build_scripts, "violations": violations}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--target", action="append", help="target triple; repeat to audit several, or use all to include every target edge")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    results = []
    for target in args.target or SUPPORTED_TARGETS:
        command = ["cargo", "metadata", "--format-version", "1", "--locked", "--all-features"]
        if args.offline:
            command.append("--offline")
        if target != "all":
            command += ["--filter-platform", target]
        tree = ["cargo", "tree", "--workspace", "--locked", "--all-features",
                "--target", target, "--edges", "normal,build", "--prefix", "none", "--format", "{p}"]
        if args.offline:
            tree.append("--offline")
        rows = subprocess.check_output(tree, text=True).splitlines()
        active = {(name, version.removeprefix("v")) for name, version, *_ in
                  (row.split() for row in rows if row.strip())}
        results.append(audit(json.loads(subprocess.check_output(command, text=True)), target, active))
    result = {"passed": all(row["passed"] for row in results),
              "scope": "the selected native deployment targets only; --target all also audits inactive platform branches",
              "unsupported_platforms": "WASI is not validated: getrandom -> wasip2 -> wit-bindgen currently contains a C component-ABI allocator archive; --target all rejects it",
              "targets": results}
    rendered = json.dumps(result, indent=2, sort_keys=True) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered)
    print(rendered, end="")
    return int(not result["passed"])


if __name__ == "__main__":
    raise SystemExit(main())

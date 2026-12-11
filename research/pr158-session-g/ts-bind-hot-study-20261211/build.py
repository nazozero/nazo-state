#!/usr/bin/env python3
"""Build one untouched exact product at common absolute paths, default release only."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import traceback

from common import (BASE, CANDIDATE, HERE, command, contract, digest, executable_stat,
                    git, inherited_lock, load, require, source_receipt, utc, write)

DRIVER_FLAGS = ["--edition=2024", "-C", "opt-level=3", "-C", "lto=thin",
                "-C", "codegen-units=1", "-C", "debuginfo=1", "-C", "debug-assertions=off"]


def materialize_helpers(repo, work, evidence):
    """Native Git single-file extraction; no source archives or context transfer."""
    root = work / "inherited"
    root.mkdir(parents=True, exist_ok=False)
    bindings = contract()["inheritance"]
    receipts = {}
    for name, value in bindings.items():
        if name == "default_release_profile_logic":
            continue
        prefix = "cf95" if value["commit"].startswith("cf95") else "713" if value["commit"].startswith("713") else "default"
        path = root / prefix / value["path"]
        body = git(repo, "show", value["commit"] + ":" + value["path"], raw=True)
        require(hashlib.sha256(body).hexdigest() == value["sha256"], "inherited source digest differs: " + name)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body)
        receipts[name] = dict(**value, local_path=str(path), bytes=len(body))
    # Original default profile selector is kept for transparent review of its
    # generalized binary/library selector below; it is never used to run tests.
    value = bindings["default_release_profile_logic"]
    path = root / "default" / value["path"]
    path.write_bytes(git(repo, "show", value["commit"] + ":" + value["path"], raw=True))
    receipts["default_release_profile_logic"] = dict(**value, local_path=str(path), **digest(path))
    write(evidence / "inherited-sources.json", receipts)
    return receipts


def artifacts(path):
    result = []
    for line in path.read_text().splitlines():
        try:
            value = json.loads(line)
        except ValueError:
            continue
        if value.get("reason") == "compiler-artifact":
            result.append(value)
    return result


def actual_compiler(receipts, artifact, expected_rustc, features, *, linked, source_root, target_root, role):
    """Generalize 4a2 actual_compiler selection; preserve actual argv/last -C/cfg logic.

    Cargo may defer LTO for an rlib to its final linker. We require the unchanged
    root release declaration and actual thin LTO on every linked ELF, while
    recording rlib LTO/bitcode flags exactly instead of inventing --test/--lto.
    """
    source_root, target_root = Path(source_root).resolve(), Path(target_root).resolve()
    expected = {
        "core": ("nazo_state", "src/lib.rs", "Cargo.toml", "lib"),
        "service-library": ("nazo_state_server", "crates/nazo-state-server/src/lib.rs", "crates/nazo-state-server/Cargo.toml", "lib"),
        "server": ("nazo-state-server", "crates/nazo-state-server/src/main.rs", "crates/nazo-state-server/Cargo.toml", "bin"),
    }
    require(role in expected, "unknown actual compiler role")
    cargo_name, relative_source, relative_manifest, kind = expected[role]
    name = cargo_name.replace("-", "_")
    target = source_root / relative_source
    manifest = source_root / relative_manifest
    require(artifact["target"]["name"] == cargo_name and kind in artifact["target"]["kind"]
            and Path(artifact["target"]["src_path"]).is_absolute()
            and Path(artifact["target"]["src_path"]).resolve() == target
            and Path(artifact["manifest_path"]).is_absolute()
            and Path(artifact["manifest_path"]).resolve() == manifest,
            "Cargo target source/manifest is not the declared original product path")
    found = []
    for path in sorted(Path(receipts).glob("*.json")):
        value = load(path)
        argv = value["argv"]
        if "--crate-name" not in argv or argv[argv.index("--crate-name") + 1] != name or "--test" in argv:
            continue
        source = [Path(value["cwd"]) / x for x in argv[1:] if x.endswith(".rs")]
        if len(source) == 1 and source[0].resolve() == target:
            found.append((path, value))
    require(len(found) == 1, f"need one actual rustc invocation for {target}: {len(found)}")
    path, value = found[0]
    argv = value["argv"]
    require(Path(value["cwd"]).is_absolute() and Path(value["cwd"]).resolve().is_relative_to(source_root),
            "actual rustc cwd must be inside the declared original source worktree")
    require(Path(value["environment"]["CARGO_TARGET_DIR"]).is_absolute()
            and Path(value["environment"]["CARGO_TARGET_DIR"]).resolve() == target_root,
            "actual rustc target environment differs from declared target")
    require(Path(argv[0]).resolve() == Path(expected_rustc).resolve(), "actual rustc is not pinned 1.100.0")
    opts = []
    for index, word in enumerate(argv):
        if word == "-C":
            opts.append(argv[index + 1])
        elif word.startswith("-C") and len(word) > 2:
            opts.append(word[2:])
    effective = dict(x.split("=", 1) for x in opts if "=" in x)
    expected = {"opt-level": "3", "codegen-units": "1", "debuginfo": "1"}
    if linked:
        expected["lto"] = "thin"
    require(all(effective.get(k) == v for k, v in expected.items()), "actual release flags differ")
    require(effective.get("debug-assertions", "off") in ("off", "no", "false"), "debug assertions enabled")
    cfg = [argv[i + 1] for i, x in enumerate(argv[:-1]) if x == "--cfg"]
    observed = {json.loads(x[len("feature="):]) for x in cfg if x.startswith("feature=")}
    require(observed == set(features), "actual feature cfg differs from exact closure")
    require(artifact["profile"]["opt_level"] == "3" and artifact["profile"]["debuginfo"] == 1
            and not artifact["profile"]["debug_assertions"] and not artifact["profile"]["test"],
            "Cargo artifact profile disagrees")
    outdirs = [argv[i + 1] for i, word in enumerate(argv[:-1]) if word == "--out-dir"]
    outdirs += [word[len("--out-dir="):] for word in argv if word.startswith("--out-dir=")]
    require(len(outdirs) == 1 and Path(outdirs[0]).is_absolute()
            and Path(outdirs[0]).resolve().is_relative_to(target_root / "release"),
            "actual rustc output must remain in the declared release target (no deps-layout assumption)")
    require(not any(word == "-o" or word.startswith("-o=") for word in argv), "undeclared direct rustc output")
    extra = effective.get("extra-filename", "")
    require(extra == "" or re.fullmatch(r"-[0-9a-f]+", extra), "unexpected actual Cargo extra-filename")
    emitted = Path(outdirs[0]).resolve() / (("lib" if kind == "lib" else "") + name + extra + (".rlib" if kind == "lib" else ""))
    if kind == "lib":
        files = [Path(x) for x in artifact["filenames"] if x.endswith(".rlib")]
        require(len(files) == 1, "one Cargo rlib output required")
        cargo_output = files[0]
    else:
        cargo_output = Path(artifact["executable"])
        require(str(cargo_output) in artifact["filenames"], "Cargo ELF missing from actual filenames")
    require(cargo_output.is_absolute() and cargo_output.resolve().is_relative_to(target_root / "release"),
            "Cargo output escaped original release target")
    emitted_body = digest(emitted)
    same_inode = os.path.samefile(emitted, cargo_output)
    cargo_body = emitted_body if same_inode else digest(cargo_output)
    require(cargo_body == emitted_body, "Cargo published output is not byte-identical to actual rustc emission")
    output_proof = dict(actual_rustc_output=str(emitted), cargo_output=str(cargo_output),
                        actual_body=emitted_body, cargo_body=cargo_body, same_inode=same_inode,
                        binding="actual rustc output path plus identical Cargo published bytes")
    return dict(receipt=str(path), **digest(path), actual_codegen_options=opts,
                effective_codegen=effective, actual_cfg=cfg, resolved_source=str(target),
                exact_features=sorted(observed), linked=linked,
                source_binding=dict(role=role, actual_cwd=value["cwd"], source_root=str(source_root),
                                    actual_source=str(target), original_manifest=str(manifest),
                                    target_root=str(target_root), actual_out_dir=outdirs[0], output=output_proof))


def preserve_elf(path, evidence, original_path, arm, role):
    path = Path(path)
    with path.open("rb") as stream:
        require(stream.read(4) == b"\x7fELF", "expected actual ELF body")
    item = digest(path)
    body = evidence / "bodies" / item["sha256"]
    body.parent.mkdir(exist_ok=True)
    if not body.exists():
        shutil.copyfile(path, body)
        body.chmod(0o555)
        require(digest(body) == item, "retained ELF differs from built body")
    return dict(**item, path=str(body), retained_body=str(body.relative_to(evidence)),
                original_path=str(original_path), source_arm=arm, role=role,
                execution_stat=executable_stat(body))


def build(args):
    inherited_lock()
    repo, out, work = args.repo.resolve(), args.output.resolve(), args.work.resolve()
    arm, sha = args.arm, BASE if args.arm == "baseline" else CANDIDATE
    target, active = work / "target", work / "source"
    folder = out / "builds" / arm
    folder.mkdir(parents=True, exist_ok=False)
    state = dict(schema="pr158.g.ts-hot.default-build.v1", arm=arm, sha=sha,
                 started_at=utc(), complete=False, binaries={})
    write(folder / "manifest.incomplete.json", state)
    env = os.environ.copy()
    overridden = [k for k in env if k.startswith("CARGO_PROFILE_") or k.endswith("RUSTFLAGS") or k in
                  ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTC", "RUSTC_BOOTSTRAP")]
    require(not overridden, "undeclared profile/compiler overrides: " + repr(overridden))
    inherited = load(out / "inherited-sources.json")
    try:
        require(not active.exists() and not target.exists(), "common build paths must start empty")
        command(["git", "worktree", "add", "--detach", str(active), sha], repo, env, folder / "checkout", 180, own_group=False)
        before = source_receipt(active)
        require(not before["ignored_files"], "original product checkout contains ignored input files")
        require(before["sha"] == sha and before["tree"] == contract()["products"][arm]["tree"], "wrong original source")
        write(folder / "original-source.json", before)
        shutil.copyfile(active / "docs/convergence/source-manifest.json", folder / "original-source-manifest.json")
        command([sys.executable, "tools/source_manifest.py", "check"], active, env, folder / "original-manifest-check", 180, own_group=False)
        compiler = subprocess.check_output(["rustup", "which", "--toolchain", "1.100.0", "rustc"], text=True).strip()
        version = subprocess.check_output([compiler, "-vV"], text=True)
        require("release: 1.100.0\n" in version and "host: x86_64-unknown-linux-gnu\n" in version, "wrong Rust compiler")
        state["toolchain"] = dict(path=compiler, version=version, **digest(compiler))
        state["cargo"] = subprocess.check_output(["cargo", "+1.100.0", "-V"], text=True).strip()
        wrapper = Path(inherited["default_release_observer"]["local_path"])
        wrapper.chmod(0o755)
        receipts = folder / "rustc-argv"
        build_env = env | {"CARGO_TARGET_DIR": str(target), "RUSTC_WORKSPACE_WRAPPER": str(wrapper),
                           "G_RUSTC_RECEIPTS": str(receipts), "CARGO_INCREMENTAL": "0"}
        argv = ["cargo", "+1.100.0", "build", "--release", "--locked", "-p", "nazo-state-server",
                "--lib", "--bin", "nazo-state-server", "--message-format=json-render-diagnostics", "-j", "2"]
        raw = command(argv, active, build_env, folder / "cargo-build", 3600, own_group=False)
        built = artifacts(raw)
        state["cargo_artifacts"] = built

        def select(name, kind):
            found = [x for x in built if x["target"]["name"] == name and kind in x["target"]["kind"]]
            require(len(found) == 1, f"expected one {name}/{kind} Cargo artifact")
            return found[0]

        native, service, binary = select("nazo_state", "lib"), select("nazo_state_server", "lib"), select("nazo-state-server", "bin")
        products = contract()["products"]
        for name, item, features, linked in (("core", native, products["core_features_exact_for_server_dependency"], False),
                                             ("service-library", service, products["server_features_exact_default"], False),
                                             ("server", binary, products["server_features_exact_default"], True)):
            state.setdefault("compiler_receipts", {})[name] = actual_compiler(receipts, item, compiler, features, linked=linked,
                source_root=active, target_root=target, role=name)

        def rlib(item):
            values = [Path(x) for x in item["filenames"] if x.endswith(".rlib")]
            require(len(values) == 1, "one actual rlib required")
            return values[0]

        libs = {"nazo_state": rlib(native), "nazo_state_server": rlib(service)}
        state["libraries"] = {name: dict(path=str(path), **state["compiler_receipts"][role]["source_binding"]["output"]["cargo_body"])
                              for name, path, role in (("nazo_state", libs["nazo_state"], "core"),
                                                       ("nazo_state_server", libs["nazo_state_server"], "service-library"))}
        dirs = sorted({str(Path(f).parent) for row in built for f in row["filenames"]})
        shared = Path(inherited["shared_driver"]["local_path"])
        jobs = [("native-driver", shared, None), ("commands-driver", shared, "embedded_commands")]
        if arm == "baseline":
            jobs += [("wire-driver", shared, "wire_only"),
                     ("network-driver", Path(inherited["network_driver"]["local_path"]), None)]
        for role, source, cfg in jobs:
            output = work / role
            cmd = [compiler, *DRIVER_FLAGS, "--crate-name", role.replace("-", "_")]
            if role != "network-driver":
                cmd += ["--check-cfg", "cfg(wire_only)", "--check-cfg", "cfg(embedded_commands)"]
                if cfg:
                    cmd += ["--cfg", cfg]
                if cfg != "wire_only":
                    cmd += ["--extern", "nazo_state=" + str(libs["nazo_state"])]
                if cfg == "embedded_commands":
                    cmd += ["--extern", "nazo_state_server=" + str(libs["nazo_state_server"])]
                for directory in dirs:
                    cmd += ["-L", "dependency=" + directory]
            cmd += [str(source), "-o", str(output)]
            # Direct rustc argv is itself the actual launched command. The pinned
            # workspace wrapper is not misrepresented as observing external drivers.
            command(cmd, active, env, folder / ("build-" + role), 600, own_group=False)
            receipt = preserve_elf(output, out, output, arm, role)
            receipt.update(source=str(source), source_sha256=digest(source)["sha256"],
                           actual_command=str(folder / ("build-" + role) / "command.json"),
                           direct_profile_flags=DRIVER_FLAGS)
            state["binaries"][role] = receipt
            output.unlink()
        state["binaries"]["server"] = preserve_elf(binary["executable"], out, binary["executable"], arm, "server")
        require({k: state["binaries"]["server"][k] for k in ("bytes", "sha256")}
                == state["compiler_receipts"]["server"]["source_binding"]["output"]["cargo_body"],
                "retained server ELF differs from actual compiler/Cargo output")
        after = source_receipt(active)
        write(folder / "source-after-build.json", after)
        require(before == after, "product source changed during build")
        moved_source, moved_target = work / ("finished-source-" + arm), work / ("finished-target-" + arm)
        command(["git", "worktree", "move", str(active), str(moved_source)], repo, env, folder / "move-source", 180, own_group=False)
        target.rename(moved_target)
        write(folder / "relocation.json", dict(source_before=str(active), source_after=str(moved_source),
                target_before=str(target), target_after=str(moved_target),
                reason="next arm uses same original source and target absolute paths; original manifests unchanged"))
        state.update(complete=True, finished_at=utc(), source=before["sha"], tree=before["tree"],
                     profile="actual-default-release-o3-thin-cgu1-debug1", full_default_features=True)
        write(folder / "manifest.json", state)
    except BaseException as error:
        state.update(error=repr(error), finished_at=utc())
        write(folder / "manifest.failed.json", state)
        (folder / "failure.log").write_text(traceback.format_exc())
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--arm", choices=("baseline", "candidate"), required=True)
    build(parser.parse_args())

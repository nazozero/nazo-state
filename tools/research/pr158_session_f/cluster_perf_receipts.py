"""Read build-owner receipts without reclassifying their compilation contracts.

No compiler or server is executed here. Session B's full-service manifest is
distinct from pr158_performance/build.py's bounded profile (whose service CGU
is 256). Its driver_source_sha256 describes the native probe, not driver.rs.
"""

import hashlib
import json
from pathlib import Path


B_SCHEMA = "session-b-full-v1"
LEGACY_SCHEMA = "pr158-performance-build-v1"
COMPACT_SCHEMA = "external-compact-v1"
WIRE_SCHEMA = "pr158-std-wire-v1"
B_PROFILE_ENV = {
    "CARGO_PROFILE_RELEASE_OPT_LEVEL": "3",
    "CARGO_PROFILE_RELEASE_LTO": "off",
    "CARGO_PROFILE_RELEASE_DEBUG": "0",
    "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "128",
}
WIRE_CODEGEN = {"opt-level": "3", "lto": "off", "debuginfo": "0", "codegen-units": "128"}


def require(condition, explanation):
    if not condition:
        raise RuntimeError(explanation)


def sha256(value):
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)


def compiler_identity(value):
    require(isinstance(value, str) and value.startswith("rustc "), "receipt lacks rustc -Vv identity")
    fields = dict(line.split(": ", 1) for line in value.splitlines() if ": " in line)
    require(all(fields.get(k) for k in ("commit-hash", "host", "release", "LLVM version")),
            "compiler identity must retain commit-hash, host, release and LLVM version")
    return value.strip()


def feature_list(value, label):
    require(isinstance(value, list) and value and all(isinstance(v, str) and v for v in value),
            f"missing complete feature list: {label}")
    require(len(value) == len(set(value)), f"duplicate feature in {label}")
    return sorted(value)


def schema(receipt):
    # B's original manifest has no schema tag. Recognize its own field family,
    # including incomplete B receipts, before considering legacy adapters.
    if any(k in receipt for k in ("source_diff_sha256", "frozen_dependencies", "core_rlib", "service_rlib")):
        return B_SCHEMA
    if "comparison_contract" in receipt:
        return COMPACT_SCHEMA
    return LEGACY_SCHEMA


def b_contract(receipt):
    required = ("head", "head_tree", "source_sha256", "source_diff_sha256", "rustc", "command",
                "environment", "artifacts", "server", "core_rlib", "service_rlib",
                "frozen_dependencies", "dependency_directory")
    require(all(k in receipt for k in required), "incomplete session B full-service receipt")
    require(receipt.get("exit_code") == 0 and receipt.get("sources_unchanged") is True,
            "session B build failed or did not preserve source identity")
    for key in ("head", "head_tree"):
        value = receipt[key]
        require(isinstance(value, str) and len(value) in (40, 64)
                and all(c in "0123456789abcdef" for c in value), f"invalid session B {key}")
    sources = receipt["source_sha256"]
    require(isinstance(sources, dict) and sources and all(sha256(v) for v in sources.values())
            and sha256(sources.get("Cargo.lock")) and sha256(sources.get("Cargo.toml"))
            and sha256(receipt["source_diff_sha256"]), "session B source hashes are incomplete")
    env = receipt["environment"]
    require(isinstance(env, dict) and all(isinstance(k, str) and isinstance(v, str) for k, v in env.items()),
            "session B environment must contain the original recorded string values")
    require(all(env.get(k) == v for k, v in B_PROFILE_ENV.items()),
            "session B requires the recorded O3/LTO-off/debug-0/global-CGU-128 overrides")
    require(not any(v for k, v in env.items() if k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER")),
            "extra rustc flags/wrappers require a new explicit contract, not the session B adapter")
    require(not any(k.startswith("CARGO_PROFILE_") and k not in B_PROFILE_ENV for k in env),
            "additional Cargo profile overrides require an explicit new contract")
    command = receipt["command"]
    require(isinstance(command, list) and len(command) > 1 and all(isinstance(v, str) for v in command),
            "session B command must be the original argument array")
    require(command[1] == "build" and all(v in command for v in ("--release", "--offline", "--locked")),
            "session B receipt must identify a locked offline release build")
    require(not any(v in ("--config", "--profile", "--no-default-features")
                    or v.startswith(("--config=", "--profile=")) for v in command),
            "profile/package overrides cannot be relabelled as the session B global-CGU-128 contract")
    artifacts = receipt["artifacts"]
    require(isinstance(artifacts, list), "session B artifacts must be its flat Cargo artifact list")
    targets = {"nazo_state": "lib", "nazo_state_server": "lib", "nazo-state-server": "bin"}
    normalized = []
    selected = {}
    for name, kind in targets.items():
        matches = [a for a in artifacts if a.get("target", {}).get("name") == name
                   and a.get("target", {}).get("kind") == [kind]]
        require(len(matches) == 1, f"expected exactly one actual compiler artifact for {name}")
        artifact = matches[0]
        profile = artifact.get("profile", {})
        require(str(profile.get("opt_level")) == "3" and profile.get("debuginfo") == 0
                and profile.get("debug_assertions") is False and profile.get("test") is False,
                f"artifact profile contradicts O3/debug-0 release: {name}")
        features = feature_list(artifact.get("features"), name)
        require(artifact.get("target", {}).get("edition") == "2024", f"unexpected edition: {name}")
        normalized.append(dict(target=name, kind=[kind], edition="2024", features=features, profile=profile))
        selected[name] = artifact
    for role, name in (("core_rlib", "nazo_state"), ("service_rlib", "nazo_state_server")):
        library = receipt[role]
        require(isinstance(library, dict) and bool(library.get("path")) and sha256(library.get("sha256")),
                f"session B {role} lacks its artifact path/hash")
        require(feature_list(library.get("features"), role) == feature_list(selected[name]["features"], name),
                f"{role} features differ from its actual Cargo artifact")
        require(Path(library["path"]).name in {Path(p).name for p in selected[name]["filenames"]
                                              if p.endswith(".rlib")},
                f"{role} is not bound to the recorded Cargo artifact")
    require(selected["nazo-state-server"].get("executable"), "missing actual server compiler artifact")
    require(feature_list(selected["nazo_state_server"]["features"], "service lib")
            == feature_list(selected["nazo-state-server"]["features"], "server binary")
            and "default" in selected["nazo-state-server"]["features"],
            "full-service binary/library feature unions disagree or omit the default feature")
    dependencies = receipt["frozen_dependencies"]
    require(isinstance(dependencies, dict) and dependencies and receipt["dependency_directory"],
            "session B receipt must freeze its actual dependency artifacts")
    require(all(isinstance(k, str) and Path(k).name == k and k.endswith((".rlib", ".so"))
                and sha256(v) for k, v in dependencies.items()), "invalid frozen dependency filename/hash")
    outputs = {Path(receipt[k]["path"]).name: receipt[k]["sha256"] for k in ("core_rlib", "service_rlib")}
    require(len(outputs) == 2 and all(dependencies.get(k) == v for k, v in outputs.items()),
            "core/service artifacts must also match the original frozen dependency map")
    # These two outputs may change because they contain the implementation under
    # test. Every other recorded dependency must be byte-identical between arms.
    dependencies = {k: v for k, v in dependencies.items() if k not in outputs}
    require(dependencies, "session B receipt omitted the dependency closure beyond first-party outputs")
    ignored = {"CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "RUSTC"}
    return dict(schema=B_SCHEMA,
                profile=dict(opt_level=3, lto="off", debuginfo=0, codegen_units=128,
                             codegen_units_scope="global Cargo release override; no package override command"),
                profile_evidence="original recorded Cargo environment plus first-party Cargo artifact profiles; not a per-rustc invocation trace",
                rustc=compiler_identity(receipt["rustc"]),
                compiler_environment={k: v for k, v in env.items() if k not in ignored},
                command_arguments=command[1:], artifacts=normalized,
                cargo_lock_sha256=sources["Cargo.lock"], frozen_dependency_sha256=dependencies)


def receipt_contract(receipt):
    kind = schema(receipt)
    if kind == B_SCHEMA:
        return b_contract(receipt)
    if kind == COMPACT_SCHEMA:
        contract = receipt["comparison_contract"]
        require(isinstance(contract, dict), "comparison_contract must be an object")
        require(all(k in contract for k in ("profile", "rustc", "features", "compiler_environment")),
                "compact receipt must explicitly declare profile, rustc, features and compiler_environment")
        require(bool(contract["profile"]) and bool(contract["rustc"]),
                "compact receipt must identify profile and compiler")
        require(isinstance(contract["features"], list) and isinstance(contract["compiler_environment"], dict),
                "compact features must be a list and compiler_environment an object")
        return dict(schema=kind, declared_contract=contract)
    keys = ("profile", "checked_in_release_profile", "rustc", "service_codegen_units",
            "driver_source_sha256", "wrapper_sha256")
    require(all(k in receipt for k in keys), "incomplete build.py compilation contract")
    contract = {k: receipt[k] for k in keys}
    ignored = {"CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "RUSTC", "RUSTC_WRAPPER"}
    contract["compiler_environment"] = {
        k: v for k, v in receipt["environment"].items()
        if k not in ignored and not k.startswith(("CARGO_PROFILE_DEV_", "CARGO_PROFILE_TEST_"))
    }
    artifacts = receipt.get("artifacts", {}).get("server", [])
    require(any(a.get("target", {}).get("name") == "nazo-state-server" and a.get("executable")
                for a in artifacts), "build.py receipt lacks the actual server compiler artifact")
    normalized = [{"target": a["target"]["name"], "kind": a["target"]["kind"],
                   "features": sorted(a["features"]), "profile": a["profile"]}
                  for a in artifacts]
    contract["artifacts"] = sorted(normalized, key=lambda row: json.dumps(row, sort_keys=True))
    return dict(schema=kind, declared_contract=contract)


def read_receipt(path):
    raw = path.read_bytes()
    value = json.loads(raw)
    require(isinstance(value, dict), f"receipt must be a JSON object: {path}")
    return value, hashlib.sha256(raw).hexdigest()


def identify(binary, receipt_path, h):
    receipt, receipt_sha = read_receipt(receipt_path)
    require(receipt.get("complete") is True, f"build receipt is incomplete: {receipt_path}")
    kind = schema(receipt)
    contract = receipt_contract(receipt)
    checked = {}
    if kind == B_SCHEMA:
        expected = receipt["server"].get("sha256")
        source = {k: receipt[k] for k in ("head", "head_tree", "source_diff_sha256", "source_sha256")}
        directory = Path(receipt["dependency_directory"])
        for name, declared in receipt["frozen_dependencies"].items():
            path = directory / name
            require(h.common.digest(path) == declared, f"frozen dependency differs from receipt: {path}")
            checked[str(path)] = declared
        for role in ("core_rlib", "service_rlib"):
            library = receipt[role]
            path = Path(library["path"])
            require(path.resolve() == (directory / path.name).resolve(),
                    f"{role} must reference its verified frozen dependency file")
        wire_sha = None  # B's driver_source_sha256 is the native probe source.
    else:
        source = receipt.get("source")
        require(bool(source), f"build receipt must identify its source: {receipt_path}")
        expected = receipt.get("server_sha256") or receipt.get("binaries", {}).get("server", {}).get("sha256")
        require(receipt.get("driver_source_sha256") == h.common.digest(h.paths[-1]),
                f"receipt driver source differs from the unmodified shared driver: {receipt_path}")
        wire_sha = receipt.get("wire_driver_sha256") or receipt.get("binaries", {}).get("wire-driver", {}).get("sha256")
    actual = h.common.digest(binary)
    require(sha256(expected) and actual == expected, f"server ELF differs from build receipt: {binary}")
    return dict(binary=str(binary), sha256=actual, receipt_schema=kind, source=source,
                receipt_path=str(receipt_path), receipt_sha256=receipt_sha, receipt=receipt,
                contract=contract, verified_dependency_files=checked, wire_driver_sha256=wire_sha)


def require_comparable(identities):
    left, right = (identities[k]["contract"] for k in ("baseline", "candidate"))
    require(left["schema"] == right["schema"],
            "build receipt schemas differ; provide two matching explicit contracts, never relabel B as bounded/compact")
    changed = sorted(k for k in left.keys() | right.keys() if left.get(k) != right.get(k))
    require(not changed, "baseline/candidate compilation contracts differ in: " + ", ".join(changed))


def std_wire_command(receipt):
    command = receipt.get("command")
    require(isinstance(command, list) and len(command) > 1 and all(isinstance(v, str) for v in command)
            and Path(command[0]).name == "rustc", "wire receipt must record a direct rustc argument array")
    codegen, cfgs, edition, positional, output = {}, [], None, [], None
    args = iter(command[1:])
    for arg in args:
        if arg == "-C" or arg.startswith("-C"):
            value = next(args, "") if arg == "-C" else arg[2:]
            key, sep, value = value.partition("=")
            require(sep and key not in codegen, "ambiguous or duplicate wire codegen option")
            codegen[key] = value
        elif arg == "--cfg" or arg.startswith("--cfg="):
            cfgs.append(next(args, "") if arg == "--cfg" else arg.split("=", 1)[1])
        elif arg == "--edition" or arg.startswith("--edition="):
            require(edition is None, "duplicate wire edition option")
            edition = next(args, "") if arg == "--edition" else arg.split("=", 1)[1]
        elif arg == "--check-cfg":
            require(next(args, ""), "missing --check-cfg value")
        elif arg.startswith("--check-cfg="):
            pass
        elif arg == "-o":
            require(output is None, "duplicate wire output")
            output = next(args, "")
        elif arg.startswith("-"):
            raise RuntimeError(f"wire command option needs an explicit contract extension: {arg}")
        else:
            positional.append(arg)
    require(edition == "2024" and cfgs == ["wire_only"],
            "unmodified driver.rs must be compiled with edition 2024 and exactly --cfg wire_only")
    require(all(codegen.get(k) == v for k, v in WIRE_CODEGEN.items())
            and set(codegen) <= WIRE_CODEGEN.keys() | {"debug-assertions"}
            and codegen.get("debug-assertions", "off") in ("off", "no", "false"),
            "wire command must explicitly use O3/LTO-off/debug-0/CGU-128 without debug assertions")
    require(positional == [receipt["source"]["path"]] and output == receipt["binary"]["path"],
            "wire command source/output do not match the independent wire receipt")
    return dict(edition=edition, cfg=cfgs, codegen=codegen)


def identify_wire(binary, receipt_path, identities, h):
    actual = h.common.digest(binary)
    source_sha = h.common.digest(h.paths[-1])
    if receipt_path is None:
        roles = [k for k, v in identities.items() if v["wire_driver_sha256"] == actual]
        require(roles, "shared wire ELF lacks a matching legacy binding; B manifests require --wire-receipt")
        return dict(binary=str(binary), sha256=actual, source_sha256=source_sha,
                    receipt_schema="legacy-wire-binding", bound_to_server_receipts=roles)
    receipt, receipt_sha = read_receipt(receipt_path)
    require(receipt.get("schema") == WIRE_SCHEMA and receipt.get("complete") is True
            and receipt.get("exit_code") == 0 and receipt.get("source_unchanged") is True,
            f"independent wire receipt must be a successful, source-stable {WIRE_SCHEMA} build")
    require(isinstance(receipt.get("source"), dict) and isinstance(receipt.get("binary"), dict),
            "independent wire receipt must identify its source and binary")
    require(receipt["source"].get("sha256") == source_sha,
            "independent wire receipt source differs from the original pr158_performance/driver.rs")
    require(receipt["binary"].get("sha256") == actual, "wire ELF differs from independent wire receipt")
    require(isinstance(receipt.get("environment"), dict), "wire receipt must retain its compiler environment")
    profile = std_wire_command(receipt)
    return dict(binary=str(binary), sha256=actual, source_sha256=source_sha, receipt_schema=WIRE_SCHEMA,
                receipt_path=str(receipt_path), receipt_sha256=receipt_sha, receipt=receipt,
                contract=dict(profile=profile, rustc=compiler_identity(receipt.get("rustc")),
                              compiler_environment=receipt["environment"]))


def retain_receipts(directory, identities, wire_identity):
    """Retain original bytes, in addition to parsed receipts inside metadata."""
    directory.mkdir()
    entries = dict(identities)
    if "receipt_path" in wire_identity:
        entries["wire"] = wire_identity
    for role, identity in entries.items():
        raw = Path(identity["receipt_path"]).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == identity["receipt_sha256"],
                f"{role} receipt changed after validation")
        target = directory / (role + ".json")
        target.write_bytes(raw)
        identity["retained_receipt_path"] = str(target)

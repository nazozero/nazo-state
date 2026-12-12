#!/usr/bin/env python3
"""Link the unchanged S1 EmbeddedCommands driver to one default Cargo build.

Call immediately after the corresponding service build, before another arm can
overwrite its libraries. The controller supplies exact Cargo artifact paths;
it also supplies the actual final binary rustc invocation's ordered dependency
and native search paths. This helper neither invokes Cargo nor searches for an
rlib. The controller must own an external timeout for this process group,
including rustc and its linker.

Runtime: DRIVER memory UNUSED get|hash50 MS, COMMAND_API=commands|request.
Memory uses ByteStore::new; no FixedClock is instantiated on that path. The
supplied service/core libraries retain their actual default feature closure.
CPU and memory measurements cover the driver and EmbeddedCommands together.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time


SOURCE_SHA256 = "e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75"
TOOLCHAIN = "1.100.0"
HOST = "aarch64-unknown-linux-gnu"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def describe(path):
    stat = path.stat()
    return dict(path=str(path), bytes=stat.st_size, mtime_ns=stat.st_mtime_ns,
                sha256=digest(path))


def save(path, record):
    path.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")


def validated_search_paths(values):
    require(values, "missing actual rustc search paths")
    for value in values:
        kind, separator, directory = value.partition("=")
        require(separator and kind in ("dependency", "native") and directory,
                "search path must be dependency=DIR or native=DIR: " + value)
        path = Path(directory)
        require(path.is_absolute() and path.is_dir(),
                "actual rustc search directory is missing or relative: " + directory)
    # Preserve the compiler's spelling, order and duplicates without guessing a
    # Cargo output layout or adding the explicit --extern libraries' parents.
    return list(values)


def build(args):
    receipt = args.receipt.resolve()
    output = args.output.resolve()
    stdout = receipt.with_name(receipt.stem + ".rustc.stdout.log")
    stderr = receipt.with_name(receipt.stem + ".rustc.stderr.log")
    inputs = {name: getattr(args, name).resolve()
              for name in ("source", "core_rlib", "server_rlib")}
    require(len(set(inputs.values()) | {output, receipt, stdout, stderr}) == 7,
            "input/output/evidence paths overlap")
    receipt.parent.mkdir(parents=True, exist_ok=True)
    record = dict(schema="pr158-receipt-embedded-driver-build-v2", status="pending",
                  input_paths={name: str(path) for name, path in inputs.items()},
                  search_paths=list(args.search_path), output_path=str(output),
                  stdout=str(stdout), stderr=str(stderr))
    # Resolve nonoverlapping evidence paths first, then create exclusively.
    # Input existence/layout failures now retain a receipt without overwriting
    # prior evidence or any input file.
    with receipt.open("x") as stream:
        stream.write(json.dumps(record, indent=2, sort_keys=True) + "\n")
    started = time.monotonic()
    try:
        return _build(args, record)
    except BaseException as error:
        record.update(status="failed", error=type(error).__name__ + ": " + str(error))
        record.setdefault("wall_seconds", time.monotonic() - started)
        save(receipt, record)
        raise


def _build(args, record):
    source = args.source.resolve(strict=True)
    core = args.core_rlib.resolve(strict=True)
    server = args.server_rlib.resolve(strict=True)
    output = args.output.resolve()
    receipt = args.receipt.resolve()
    require(source.is_file() and digest(source) == SOURCE_SHA256,
            "Embedded source must be the unchanged frozen S1 driver")
    search_paths = validated_search_paths(args.search_path)
    for path, crate in ((core, "nazo_state"), (server, "nazo_state_server")):
        require(path.is_file() and path.suffix == ".rlib", "missing rlib: " + str(path))
        require(path.name == f"lib{crate}.rlib" or path.name.startswith(f"lib{crate}-"),
                "wrong crate artifact: " + str(path))
    require(len({source, core, server, output, receipt}) == 5, "input/output paths overlap")
    require(not output.exists(), "refuse to overwrite an existing ELF")
    output.parent.mkdir(parents=True, exist_ok=True)
    receipt.parent.mkdir(parents=True, exist_ok=True)
    stdout = receipt.with_name(receipt.stem + ".rustc.stdout.log")
    stderr = receipt.with_name(receipt.stem + ".rustc.stderr.log")
    require(not stdout.exists() and not stderr.exists(), "refuse to overwrite compiler logs")
    require(output not in (stdout, stderr), "ELF path overlaps compiler log")

    env = os.environ.copy()
    for key in list(env):
        if key.startswith("CARGO_PROFILE_") or key in (
            "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTDOC",
            "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTC_BOOTSTRAP",
            "CARGO_BUILD_TARGET", "SERVICE_CGU",
        ):
            env.pop(key)
    version_command = ["rustc", "+" + TOOLCHAIN, "-Vv"]
    command = [
        "rustc", "+" + TOOLCHAIN, "--edition=2024",
        "--crate-name", "receipt_embedded_driver",
        "--cfg", "embedded_commands",
        "--check-cfg", "cfg(wire_only)",
        "--check-cfg", "cfg(embedded_commands)",
        "-C", "opt-level=3", "-C", "lto=thin",
        "-C", "codegen-units=1", "-C", "debuginfo=1",
        "--extern", "nazo_state=" + str(core),
        "--extern", "nazo_state_server=" + str(server),
    ]
    for value in search_paths:
        command.extend(("-L", value))
    command.extend((str(source), "-o", str(output)))
    inputs = {name: describe(path) for name, path in
              (("source", source), ("core_rlib", core), ("server_rlib", server))}
    record.update(
        source=inputs["source"], libraries={key: value for key, value in inputs.items()
                                          if key != "source"},
        search_paths=search_paths, command=command, version_command=version_command,
        output_path=str(output), stdout=str(stdout), stderr=str(stderr),
        cargo_invoked=False, feature_overrides=[], fixed_clock_instantiated_in_memory=False,
        runtime_scope="Memory EmbeddedCommands and driver in the same process",
    )
    save(receipt, record)
    started = time.monotonic()
    try:
        version = subprocess.run(version_command, env=env, capture_output=True, text=True)
        record["rustc_version"] = version.stdout
        record["version_returncode"] = version.returncode
        require(version.returncode == 0, "rustc version check failed: " + version.stderr[:500])
        fields = dict(line.split(": ", 1) for line in version.stdout.splitlines() if ": " in line)
        require(fields.get("release") == TOOLCHAIN and fields.get("host") == HOST,
                "requires the frozen native ARM Rust toolchain")
        save(receipt, record)
        # Inherit the controller's process group so its timeout kills rustc and
        # the linker too. A killed build leaves a pending receipt, never success.
        with stdout.open("xb") as out, stderr.open("xb") as err:
            result = subprocess.run(command, env=env, stdout=out, stderr=err)
        record["returncode"] = result.returncode
        require(result.returncode == 0, "rustc failed; see the recorded compiler logs")
        for name, path in (("source", source), ("core_rlib", core), ("server_rlib", server)):
            now = path.stat()
            require((now.st_size, now.st_mtime_ns) ==
                    (inputs[name]["bytes"], inputs[name]["mtime_ns"]),
                    "link input changed during this arm's build: " + name)
        with output.open("rb") as stream:
            header = stream.read(20)
        require(len(header) == 20 and header[:4] == b"\x7fELF"
                and header[4:6] == b"\x02\x01" and int.from_bytes(header[18:20], "little") == 183,
                "driver is not a native aarch64 ELF64")
        record.update(status="compiled", output=describe(output))
    except BaseException as error:
        record.update(status="failed", error=type(error).__name__ + ": " + str(error))
        raise
    finally:
        record["wall_seconds"] = time.monotonic() - started
        for key, path in (("stdout_log", stdout), ("stderr_log", stderr)):
            if path.is_file():
                record[key] = describe(path)
        save(receipt, record)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "output", "receipt", "core-rlib", "server-rlib"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--search-path", action="append", required=True, metavar="KIND=DIR")
    args = parser.parse_args()
    try:
        record = build(args)
    except BaseException as error:
        print(json.dumps(dict(status="failed", error=type(error).__name__ + ": " + str(error),
                              receipt=str(args.receipt)), sort_keys=True))
        return 1
    print(json.dumps(dict(status=record["status"], output=record["output"],
                          receipt=str(args.receipt)), sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())

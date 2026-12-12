#!/usr/bin/env python3
"""Run the frozen exit-probe module with native Cargo or a real musl target."""
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SOURCES = {
    "crates/nazo-state-server/src/thread_exit.rs":
        "af83c7f4eb71e42cab49af85968003091be4d1ff4357257bb89b5c2ae8208362",
    "crates/nazo-state-server/src/thread_exit/tests.rs":
        "a0237ccc50ca7d0234386d53614905c86f2a0bd49ed2c677dc8748da7126d774",
}
COMMON = [
    "ordinary_return_requires_native_exit_then_keeps_standard_join",
    "finished_main_function_is_not_a_completed_tls_exit",
    "a_dead_witness_cannot_be_reused_for_another_finished_rust_thread",
    "probe_separates_wrong_owner_from_real_running_and_exited_tls",
]
NATIVE = {
    "gnu": ["unknown_pthread_result_retains_its_direct_error_code"],
    "proc": ["ordinary_files_and_unknown_descriptors_are_not_exit_evidence",
             "dropping_the_witness_releases_its_descriptor"],
    "macos": ["unknown_port_query_preserves_the_mach_error_domain"],
    "windows": ["unknown_wait_preserves_the_last_error_code"],
}


def prepare(crate):
    # Parse just the pinned, flat libc package record; runner Python need not
    # provide tomllib or install another dependency.
    packages = (ROOT / "Cargo.lock").read_text(encoding="utf-8").split("[[package]]")
    matches = [p for p in packages if re.search(r'^name = "libc"$', p, re.M)]
    if len(matches) != 1:
        raise RuntimeError("Cargo.lock must contain exactly one libc package")
    libc = dict(re.findall(r'^(\w+) = "([^"]+)"$', matches[0], re.M))
    if (libc["version"], libc["checksum"], libc["source"]) != (
        "0.2.191",
        "65cd87c9a6d60536580b316ad985726104730a5151c99845f2490428ef91240a",
        "registry+https://github.com/rust-lang/crates.io-index",
    ):
        raise RuntimeError("Cargo.lock no longer has the frozen libc identity")
    (crate / "Cargo.toml").write_text(
        '[package]\nname = "nazo-native-exit-standalone"\nversion = "0.0.0"\n'
        'edition = "2024"\n[workspace]\n[dependencies]\nlibc = "=0.2.191"\n'
        '[profile.test]\ndebug = 0\n', encoding="utf-8",
    )
    (crate / "Cargo.lock").write_text(
        'version = 4\n\n[[package]]\nname = "libc"\nversion = "0.2.191"\n'
        f'source = "{libc["source"]}"\nchecksum = "{libc["checksum"]}"\n\n'
        '[[package]]\nname = "nazo-native-exit-standalone"\nversion = "0.0.0"\n'
        'dependencies = ["libc"]\n', encoding="utf-8",
    )
    (crate / "src").mkdir()
    # Forward slashes preserve Windows drive paths. JSON escaping supplies the
    # quotes/backslash escapes for this UTF-8 Rust string literal.
    module = json.dumps((ROOT / next(iter(SOURCES))).as_posix(), ensure_ascii=False)
    (crate / "src/lib.rs").write_text(
        f'#[path = {module}]\nmod thread_exit;\n', encoding="utf-8",
    )


def captured(command, cwd, env, timeout=30):
    result = subprocess.run(command, cwd=cwd, env=env, timeout=timeout,
                            text=True, encoding="utf-8", errors="replace",
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode:
        print(result.stdout, end="", flush=True)
        print(result.stderr, end="", file=sys.stderr, flush=True)
        raise RuntimeError(f"process failed ({result.returncode}): {command[0]}")
    return result.stdout


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in NATIVE:
        raise RuntimeError("usage: pr158_native_exit_probe.py BACKEND TARGET|native")
    backend, selected = sys.argv[1:]
    env = dict(os.environ, RUSTUP_TOOLCHAIN="1.100.0")
    for key in ("CARGO_BUILD_TARGET", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        env.pop(key, None)
    compiler = captured(["rustc", "--version", "--verbose"], ROOT, env)
    print(compiler, end="", flush=True)
    print(f"host: {platform.platform()}", flush=True)
    if "release: 1.100.0\n" not in compiler:
        raise RuntimeError("standalone tests require rustc 1.100.0")
    host = re.search(r"^host: (.+)$", compiler, re.M).group(1)
    target = host if selected == "native" else selected
    if backend == "proc":
        if host != "x86_64-unknown-linux-gnu" or target != "x86_64-unknown-linux-musl":
            raise RuntimeError("proc tests require the real musl target on native x86_64 Linux")
        env["CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER"] = "musl-gcc"
    elif target != host:
        raise RuntimeError("GNU, macOS and Windows tests must use the native host target")
    cfg = set(captured(["rustc", "--print", "cfg", "--target", target], ROOT, env).splitlines())
    required = {
        "gnu": {'target_os="linux"', 'target_env="gnu"'},
        "proc": {'target_os="linux"', 'target_env="musl"'},
        "macos": {'target_os="macos"'},
        "windows": {'target_os="windows"', 'target_env="msvc"'},
    }[backend]
    if not required.issubset(cfg):
        raise RuntimeError(f"target {target} does not select the {backend} backend")
    print(f"target: {target}; backend: {backend}; cfg: {sorted(required)}", flush=True)
    for relative, expected in SOURCES.items():
        actual = hashlib.sha256((ROOT / relative).read_bytes()).hexdigest()
        print(f"sha256 {actual} {relative}", flush=True)
        if actual != expected:
            raise RuntimeError(f"frozen source changed: {relative}")
    with tempfile.TemporaryDirectory(prefix="nazo-native-exit-",
                                     dir=os.environ.get("RUNNER_TEMP")) as directory:
        crate = Path(directory)
        prepare(crate)
        env["CARGO_TARGET_DIR"] = str(crate / "target")
        output = captured(["cargo", "test", "--lib", "--locked", "--no-run",
                           "--target", target, "--message-format=json"], crate, env, timeout=180)
        artifacts = [json.loads(line) for line in output.splitlines() if line.strip()]
        executables = [a["executable"] for a in artifacts
                       if a.get("reason") == "compiler-artifact" and a.get("executable")]
        if len(executables) != 1:
            raise RuntimeError("expected exactly one standalone libtest executable")
        executable = executables[0]
        listing = captured([executable, "--list", "--format=terse"], crate, env)
        tests = [line[:-6] for line in listing.splitlines() if line.endswith(": test")]
        expected = {f"thread_exit::tests::{name}" for name in COMMON}
        expected.update(f"thread_exit::native::tests::{name}" for name in NATIVE[backend])
        if len(tests) != len(expected) or set(tests) != expected:
            raise RuntimeError(f"expected {sorted(expected)!r}, discovered {tests!r}")
        failed = []
        for test in tests:
            try:
                result = subprocess.run([executable, "--exact", test, "--nocapture",
                                         "--test-threads=1"], cwd=crate, env=env, timeout=30)
                if result.returncode:
                    failed.append(test)
            except subprocess.TimeoutExpired:
                print(f"FAIL timeout after 30s: {test}", flush=True)
                failed.append(test)
        print(f"standalone results: {len(tests) - len(failed)} passed; "
              f"{len(failed)} failed; {len(tests)} executed", flush=True)
        return bool(failed)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        print(f"ERROR: {error}", file=sys.stderr, flush=True)
        sys.exit(1)

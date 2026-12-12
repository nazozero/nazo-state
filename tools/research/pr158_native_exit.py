#!/usr/bin/env python3
"""Run only the frozen GNU native-exit module with native Linux Cargo."""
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
        "627a5ac57487dc07faa0c3e0ec083e7f2682b31364e29dba2fc7d7df0aca379a",
    "crates/nazo-state-server/src/thread_exit/tests.rs":
        "fc61831ecbec018ae23b2bb495be8aebf297b3069aa68d58de8a3f6f2a6eb5e7",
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
    env = dict(os.environ, RUSTUP_TOOLCHAIN="1.100.0")
    for key in ("CARGO_BUILD_TARGET", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        env.pop(key, None)
    compiler = captured(["rustc", "--version", "--verbose"], ROOT, env)
    print(compiler, end="", flush=True)
    print(f"host: {platform.platform()}", flush=True)
    if "release: 1.100.0\n" not in compiler:
        raise RuntimeError("standalone tests require rustc 1.100.0")
    if "host: x86_64-unknown-linux-gnu\n" not in compiler:
        raise RuntimeError("this candidate requires the native x86_64 GNU/Linux host")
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
                           "--message-format=json"], crate, env, timeout=180)
        artifacts = [json.loads(line) for line in output.splitlines() if line.strip()]
        executables = [a["executable"] for a in artifacts
                       if a.get("reason") == "compiler-artifact" and a.get("executable")]
        if len(executables) != 1:
            raise RuntimeError("expected exactly one standalone libtest executable")
        executable = executables[0]
        listing = captured([executable, "--list", "--format=terse"], crate, env)
        tests = [line[:-6] for line in listing.splitlines() if line.endswith(": test")]
        expected = 3
        if len(tests) != expected:
            raise RuntimeError(f"expected {expected} platform tests, discovered {tests!r}")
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

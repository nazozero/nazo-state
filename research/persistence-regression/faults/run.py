#!/usr/bin/env python3
"""Build and execute public-API syscall failure tests, never timing samples."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--cc", default="cc")
    parser.add_argument("--work-dir", type=Path, required=True,
                        help="scratch directory for temporary WAL files and the shim")
    parser.add_argument("--target-dir", type=Path,
                        help="Cargo target directory (may be on /tmp; WAL stays in --work-dir)")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    source = Path(__file__).resolve().parent
    repository = source.parents[2]
    tracked_sources = sorted((repository / "src").glob("*.rs")) + [
        repository / "Cargo.toml", repository / "Cargo.lock",
        repository / "rust-toolchain.toml", source / "Cargo.toml",
        source / "Cargo.lock", source / "src/main.rs",
        source / "fault_inject.c", source / "run.py"]

    def source_hashes():
        return {str(path.relative_to(repository)): hashlib.sha256(path.read_bytes()).hexdigest()
                for path in tracked_sources}

    hashes = source_hashes()
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repository,
                                       text=True).strip()
    dirty = subprocess.run(["git", "diff", "--quiet", "HEAD", "--", "src"],
                           cwd=repository).returncode != 0
    work = args.work_dir.resolve()
    work.mkdir(parents=True, exist_ok=True)
    target = args.target_dir.resolve() if args.target_dir else work / "target"
    shim = work / "fault_inject.so"
    subprocess.run([args.cc, "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                    "-fPIC", "-shared", str(source / "fault_inject.c"), "-o", str(shim)], check=True)
    subprocess.run([args.cargo, "build", "--locked", "--release", "--offline",
                    "--manifest-path", str(source / "Cargo.toml"),
                    "--target-dir", str(target)], check=True)
    binary = target / "release/nazo-prefix-faults"
    cases = []
    for action, submission in [("append", "write"), ("checkpoint", "writev")]:
        for suffix in ["short7", "short20", "short23", "eintr",
                       "zero", "eio", "partial_error"]:
            cases.append((action, f"{submission}_{suffix}"))
    cases.extend([("append", "fdatasync_eio"),
                  ("checkpoint", "checkpoint_fsync_eio"),
                  ("checkpoint", "rename_eio"),
                  ("checkpoint", "directory_fsync_eio")])
    cases.extend(("batch", mode) for mode in ["writev_short_frame", "writev_short_cross",
                                             "writev_cross_error", "writev_second_chunk_eio",
                                             "writev_single_tail_eio"])
    results = []
    report = {"kind": "prefix_linux_syscall_faults", "planned_cases": cases,
              "cases": results, "passed": False,
              "source_revision": revision, "source_sha256": hashes,
              "production_differs_from_git_head": dirty,
              "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "shim_sha256": hashlib.sha256(shim.read_bytes()).hexdigest(),
              "physical_power_loss": False}

    def save_report():
        if args.output:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(json.dumps(report, indent=2) + "\n")

    save_report()
    for action, mode in cases:
        with tempfile.TemporaryDirectory(prefix=f"{action}-{mode}-", dir=work) as path:
            env = os.environ | {"LD_PRELOAD": str(shim), "NAZO_FAULT_ROOT": path,
                                "NAZO_FAULT_MODE": mode, "NAZO_FAULT_ACTION": action}
            result = subprocess.run([str(binary)], env=env, text=True, capture_output=True,
                                    timeout=30)
            if result.returncode:
                report["failure"] = {"action": action, "fault": mode,
                                     "exit_code": result.returncode,
                                     "stdout": result.stdout, "stderr": result.stderr}
                save_report()
                raise RuntimeError(f"{action}/{mode} exited {result.returncode}:\n"
                                   f"{result.stdout}\n{result.stderr}")
            row = json.loads(result.stdout)
            row["injection"] = (Path(path) / "fault-fired").read_text().strip().splitlines()
            assert row["action"] == action and row["fault"] == mode and row["passed"]
            results.append(row)
            save_report()
            print(json.dumps(row, separators=(",", ":")), flush=True)
    if source_hashes() != hashes:
        report["failure"] = {"reason": "sources changed during fault checks"}
        save_report()
        raise RuntimeError("source changed while fault checks were running; do not attribute results")
    report["passed"] = len(results) == len(cases) and all(row["passed"] for row in results)
    save_report()


if __name__ == "__main__":
    main()

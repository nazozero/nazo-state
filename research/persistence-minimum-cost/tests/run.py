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
    tracked_sources = sorted((repository / "src").glob("*.rs")) + [source / "Cargo.lock"]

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
    binary = target / "release/nazo-persistence-faults"
    cases = []
    for action in ["append", "checkpoint"]:
        for mode in ["writev_short7", "writev_short20", "writev_short23", "writev_eintr",
                     "writev_zero", "writev_eio", "writev_partial_error"]:
            cases.append((action, mode))
    cases.extend([("append", "fdatasync_eio"),
                  ("checkpoint", "checkpoint_fsync_eio"),
                  ("checkpoint", "rename_eio"),
                  ("checkpoint", "directory_fsync_eio")])
    cases.extend(("batch", mode) for mode in ["writev_short_frame", "writev_short_cross",
                                             "writev_cross_error", "writev_second_chunk_eio"])
    results = []
    for action, mode in cases:
        with tempfile.TemporaryDirectory(prefix=f"{action}-{mode}-", dir=work) as path:
            env = os.environ | {"LD_PRELOAD": str(shim), "NAZO_FAULT_ROOT": path,
                                "NAZO_FAULT_MODE": mode, "NAZO_FAULT_ACTION": action}
            result = subprocess.run([str(binary)], env=env, text=True, capture_output=True,
                                    timeout=30)
            if result.returncode:
                raise RuntimeError(f"{action}/{mode} exited {result.returncode}:\n"
                                   f"{result.stdout}\n{result.stderr}")
            row = json.loads(result.stdout)
            row["injection"] = (Path(path) / "fault-fired").read_text().strip().splitlines()
            results.append(row)
            print(json.dumps(row, separators=(",", ":")), flush=True)
    report = {"kind": "linux_syscall_faults", "cases": results,
              "passed": all(row["passed"] for row in results),
              "source_revision": revision, "source_sha256": hashes,
              "production_differs_from_git_head": dirty,
              "physical_power_loss": False}
    if source_hashes() != hashes:
        raise RuntimeError("source changed while fault checks were running; do not attribute results")
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()

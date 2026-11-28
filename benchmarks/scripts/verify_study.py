#!/usr/bin/env python3
"""Freeze measurement inputs before building, then verify phase boundaries.

Analysis scripts, documentation and result files are deliberately excluded.
Do not edit measurement inputs, replace binaries or commit during a study:
boundary checks detect persistent changes, not a transient change and rollback.
"""

import argparse
import datetime
import hashlib
import json
from pathlib import Path
import subprocess
import tomllib


ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    checksum = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            checksum.update(block)
    return checksum.hexdigest()


def source_state():
    paths = []
    for directory in (ROOT, ROOT / "benchmarks", ROOT / "experiments"):
        paths.extend(directory / name for name in ("Cargo.toml", "Cargo.lock"))
        if (directory / "build.rs").is_file():
            paths.append(directory / "build.rs")
    paths.extend((ROOT / "src").rglob("*.rs"))
    paths.extend((ROOT / "benchmarks/src").rglob("*.rs"))
    paths.extend(ROOT / "benchmarks/scripts" / name for name in
                 ("full_study.sh", "study.py", "verify_study.py"))
    return {
        "git_head": subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "source_files_sha256": {
            str(path.relative_to(ROOT)): digest(path) for path in sorted(set(paths))
        },
    }


def check_sources(record):
    current = source_state()
    if current["git_head"] != record["git_head"]:
        raise ValueError(f"HEAD changed: {record['git_head']} -> {current['git_head']}")
    before, after = record["source_files_sha256"], current["source_files_sha256"]
    changed = sorted(path for path in before.keys() | after.keys()
                     if before.get(path) != after.get(path))
    if changed:
        raise ValueError("measurement source inputs changed: " + ", ".join(changed))


def binary_paths():
    # This workspace uses Cargo's default src/main.rs and src/bin discovery.
    manifest = tomllib.loads((ROOT / "benchmarks/Cargo.toml").read_text())
    names = {manifest["package"]["name"]}
    names.update(path.stem for path in (ROOT / "benchmarks/src/bin").glob("*.rs"))
    names.update(path.parent.name for path in (ROOT / "benchmarks/src/bin").glob("*/main.rs"))
    names.update(item["name"] for item in manifest.get("bin", []))
    return [ROOT / "benchmarks/target/release" / name for name in sorted(names)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("capture", "seal", "check"))
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--valkey-server", type=Path, help="required for capture")
    args = parser.parse_args()
    try:
        if args.action == "capture":
            if args.valkey_server is None:
                parser.error("capture requires --valkey-server")
            record = {
                "schema": 1,
                "captured_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                "repository": str(ROOT),
                # Keep the invoked path, so replacing a symlink is checked too.
                "valkey_server": str(args.valkey_server.absolute()),
                **source_state(),
            }
            args.manifest.parent.mkdir(parents=True, exist_ok=True)
            with args.manifest.open("x") as file:
                file.write(json.dumps(record, indent=2) + "\n")
            print(f"Captured pre-build source freeze: {args.manifest}", flush=True)
            return

        record = json.loads(args.manifest.read_text())
        if record["repository"] != str(ROOT):
            raise ValueError("freeze manifest belongs to another repository path")
        check_sources(record)
        if args.action == "seal":
            if "artifacts_sha256" in record:
                raise ValueError("manifest is already sealed; use check")
            paths = binary_paths() + [Path(record["valkey_server"])]
            record["artifacts_sha256"] = {str(path): digest(path) for path in paths}
            record["sealed_at_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
            args.manifest.write_text(json.dumps(record, indent=2) + "\n")
            print(f"Sealed unchanged build inputs and {len(paths)} binary/server artifacts", flush=True)
            return

        if "artifacts_sha256" not in record:
            raise ValueError("manifest was not sealed after a successful build")
        changed = [path for path, expected in record["artifacts_sha256"].items()
                   if digest(Path(path)) != expected]
        if changed:
            raise ValueError("measurement executables changed: " + ", ".join(changed))
        print(f"Verified frozen HEAD, source inputs and executables: {args.manifest}", flush=True)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"Study freeze verification FAILED: {error}; retained results are not removed") from error


if __name__ == "__main__":
    main()

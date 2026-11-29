#!/usr/bin/env python3
"""Run only the published second-stage checks, preserving one-run evidence.

The first nine Rust tests and the three C15 mathematical checkers are not run.
The new Rust module is checked with the whole crate's format/Clippy gates.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cargo", required=True)
    parser.add_argument("--output", default="evidence/extensions.json")
    args = parser.parse_args()
    here = Path(__file__).resolve().parents[1]
    repo = here.parents[2]
    output = here / args.output
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("x") as handle:
        handle.write('{"status":"preparing"}\n')
    record = {
        "status": "incomplete",
        "started_at_utc": datetime.now(timezone.utc).isoformat(),
        "purpose": "Only new periodic, partition-migration and higher-frame correctness checks.",
        "hardware_performance_claim": False,
        "historical_experiments_repeated": False,
        "first_stage_tests_repeated": False,
        "command_timeout_seconds": 60,
        "python": sys.version,
        "source_sha256": {},
        "commands": [],
    }

    def save():
        temporary = output.with_suffix(output.suffix + ".tmp")
        temporary.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
        os.replace(temporary, output)

    try:
        record["git_head"] = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=repo, text=True
        ).strip()
        paths = sorted(
            list((here / "prototype/src").rglob("*.rs"))
            + [
                here / "prototype/Cargo.toml", here / "prototype/Cargo.lock",
                Path(__file__).resolve(),
                here / "scripts/check_higher_frames.py",
                here / "scripts/verify_periodic_transitions.py",
            ]
        )
        for path in paths:
            relative = str(path.relative_to(repo))
            data = path.read_bytes()
            published = subprocess.check_output(["git", "show", f"HEAD:{relative}"], cwd=repo)
            if data != published:
                raise RuntimeError(f"Source differs from checkpoint: {relative}")
            record["source_sha256"][relative] = hashlib.sha256(data).hexdigest()
        save()

        cargo = str(Path(args.cargo).absolute())
        rustc = str(Path(cargo).with_name("rustc"))
        manifest = str(here / "prototype/Cargo.toml")
        commands = [
            ("compiler", [rustc, "+1.100.0", "-Vv"]),
            ("format", [cargo, "+1.100.0", "fmt", "--manifest-path", manifest, "--", "--check"]),
            ("periodic-tests", [cargo, "+1.100.0", "test", "--offline", "--locked", "--manifest-path", manifest, "periodic::"]),
            ("integration-clippy", [cargo, "+1.100.0", "clippy", "--offline", "--locked", "--manifest-path", manifest, "--all-targets", "--", "-D", "warnings"]),
            ("partition-migration", [sys.executable, str(here / "scripts/verify_periodic_transitions.py")]),
            ("higher-frames", [sys.executable, str(here / "scripts/check_higher_frames.py")]),
        ]
        for name, command in commands:
            current = {"name": name, "argv": command, "status": "running"}
            record["commands"].append(current)
            save()
            print(f"checking {name}", flush=True)
            process = subprocess.Popen(
                command, cwd=repo, text=True, stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT, start_new_session=True,
            )
            try:
                captured, _ = process.communicate(timeout=60)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                captured, _ = process.communicate()
                current.update(status="timeout", exit_code=process.returncode, output=captured)
                save()
                raise TimeoutError(f"60-second check bound exceeded: {name}") from None
            current.update(exit_code=process.returncode, output=captured)
            if process.returncode != 0:
                current["status"] = "fail"
                raise RuntimeError(f"Command failed: {name}")
            if name == "compiler" and "release: 1.100.0\n" not in captured:
                raise RuntimeError("Compiler is not exact Rust 1.100.0")
            if name == "periodic-tests" and "4 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out" not in captured:
                raise RuntimeError("Unexpected new/old test selection")
            if name in {"partition-migration", "higher-frames"}:
                result = json.loads(captured)
                current["result"] = result
                if not (result.get("status") == "pass" or result.get("all_assertions_passed") is True):
                    raise RuntimeError(f"Checker did not return pass: {name}")
                del current["output"]
            current["status"] = "pass"
            save()
        record["status"] = "pass"
    except Exception as error:
        if record["commands"] and record["commands"][-1]["status"] == "running":
            record["commands"][-1]["status"] = "fail"
        record["status"] = "fail"
        record["error"] = f"{type(error).__name__}: {error}"
        save()
        raise
    finally:
        record["ended_at_utc"] = datetime.now(timezone.utc).isoformat()
        save()
    print(json.dumps({"status": record["status"], "commands": len(record["commands"]), "output": str(output)}))


if __name__ == "__main__":
    main()

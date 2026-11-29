#!/usr/bin/env python3
"""Build/run the Rust finite oracle and bind its compact receipt to inputs."""

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    area = Path(__file__).resolve().parent.parent
    source = area / "verification" / "metric_oracle.rs"
    proof = area / "theory" / "METRIC_MOVES.md"
    rustc = shutil.which("rustc") or str(Path.home() / ".cargo" / "bin" / "rustc")
    compiler = subprocess.check_output(
        [rustc, "+1.100.0", "--version", "--verbose"], text=True
    )
    if "release: 1.100.0\n" not in compiler:
        raise RuntimeError("Rust 1.100.0 is required")
    with tempfile.TemporaryDirectory(prefix="metric-oracle-") as temporary:
        binary = Path(temporary) / "metric_oracle"
        subprocess.run(
            [rustc, "+1.100.0", "--edition=2024", "-O", str(source), "-o", str(binary)],
            check=True,
            timeout=60,
        )
        result = subprocess.run([str(binary)], capture_output=True, text=True, check=True, timeout=60)
        receipt = json.loads(result.stdout)
        receipt["line_subset_dominance"] = {
            "relation": "every exact endpoint has a restricted candidate with no greater distance/mover count and source/destination bitsets each a subset",
            "fixed_exact_plans": receipt["fixed_exact_assignments"],
            "grow_exact_plans": receipt["grow_exact_endpoints"],
            "physical_scope": "one abstract line per block; slot-level multi-line layouts are not enumerated",
        }
        receipt["binding"] = {
            "source": "verification/metric_oracle.rs",
            "source_sha256": digest(source),
            "proof": "theory/METRIC_MOVES.md",
            "proof_sha256": digest(proof),
            "runner": "verification/metric_run.py",
            "runner_sha256": digest(Path(__file__).resolve()),
            "binary_sha256": digest(binary),
            "compiler": compiler.strip().splitlines(),
            "compile_flags": ["+1.100.0", "--edition=2024", "-O"],
        }
    output = area / "results" / "metric-oracle.json"
    output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(output)
    print(f"passed: {receipt['grow_objective_comparisons']} grow and {receipt['fixed_objective_comparisons']} fixed-endpoint objective comparisons")


if __name__ == "__main__":
    main()

"""Compile the candidate's own debt operations with an independent resident-state oracle.

Usage: python3 check_debt.py /path/to/candidate/src/store.rs
RUSTC may name an absolute rustc 1.100.0 executable.
"""
import hashlib
import os
from pathlib import Path
import resource
import subprocess
import sys
import tempfile


def between(source, first, last):
    begin = source.index(first)
    return source[begin:source.index(last, begin)]


source_file = Path(sys.argv[1])
source = source_file.read_text()
core = between(source, "const NO_EXPIRY:", "#[repr(align(128))]")
core += between(source, "struct DeadlineDebt {", "/// A store-bound, prehashed query")
compiler = os.environ.get("RUSTC", "rustc")
version = subprocess.check_output([compiler, "--version"], text=True).strip()
if not version.startswith("rustc 1.100.0 "):
    raise SystemExit(f"expected rustc 1.100.0, got {version}")
print(version, flush=True)
print("store.rs sha256", hashlib.sha256(source.encode()).hexdigest(), flush=True)
print("extracted methods sha256", hashlib.sha256(core.encode()).hexdigest(), flush=True)
with tempfile.TemporaryDirectory() as loc:
    tmp = Path(loc)
    extracted = tmp / "methods.rs"
    extracted.write_text(core)
    binary = tmp / "check-debt"
    subprocess.run(
        [compiler, "--edition", "2024", "-O", "-C", "overflow-checks=on",
         str(Path(__file__).with_name("debt_oracle.rs")), "-o", str(binary)],
        check=True, env=dict(os.environ, DEBT_METHODS=str(extracted)),
    )
    memory_limit = 120 * 1024 * 1024
    subprocess.run(
        [str(binary)], check=True,
        preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_AS, (memory_limit, memory_limit)),
    )

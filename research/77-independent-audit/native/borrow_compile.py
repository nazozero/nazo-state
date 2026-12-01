"""Compile actual external caller examples against a verified memory-only library."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

output = Path(sys.argv[1])
target = Path(sys.argv[2])
rlib = Path(sys.argv[3])
source = Path(__file__).parent
dependencies = [arg for path in sorted((target / "debug/build").glob("*/*/out")) for arg in ("-L", f"dependency={path}")]
positives = [("runtime_oracle", (source / "native_oracle.rs").read_text())]
negatives = [
    ("ordinary", "store.read(&1, |v| v.unwrap())"),
    ("prepared", "store.prepare_read(&1).read(|v| v.unwrap())"),
    ("dynamic", "store.read_many_dyn(&[&1], |vs| vs[0].unwrap()).unwrap()"),
    ("transaction", "store.transaction([1], |vs| ([Change::Keep], vs[0].unwrap().value)).unwrap()"),
    ("update", "store.update(1, |v| (Change::Keep, v.unwrap().value))"),
]
results = []
with tempfile.TemporaryDirectory() as work:
    work = Path(work)
    for name, code in positives + negatives:
        case = work / (name + ".rs")
        binary = work / name
        if name != "runtime_oracle":
            code = 'use nazo_state::{Change,Store}; fn main() { let store=Store::<u8, String>::new(); store.insert(1, "v".into()); let escaped = ' + code + '; println!("{escaped}"); }'
        case.write_text(code)
        cmd = ["rustc", "--edition=2024", str(case), "--extern", f"nazo_state={rlib}", *dependencies, "-o", str(binary)]
        compiled = subprocess.run(cmd, text=True, capture_output=True)
        row = {"name": name, "compile_exit": compiled.returncode}
        if name == "runtime_oracle":
            assert compiled.returncode == 0, compiled.stderr
            ran = subprocess.run([binary], capture_output=True, text=True, check=True)
            row.update(stdout=ran.stdout.strip(), stderr=ran.stderr.strip(), elf_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
        else:
            assert compiled.returncode != 0 and "lifetime may not live long enough" in compiled.stderr, compiled.stderr
            row["rustc_diagnostic"] = compiled.stderr
        results.append(row)
output.write_text(json.dumps({"memory_rlib_sha256":hashlib.sha256(rlib.read_bytes()).hexdigest(), "controls":results}, indent=2) + "\n")

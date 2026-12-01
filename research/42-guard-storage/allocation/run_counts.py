"""Build the standalone allocator diagnostic with each checkout's release profile and lock."""
import argparse
import json
import shutil
import subprocess
import tempfile
from pathlib import Path
from hashlib import sha256

here = Path(__file__).resolve().parent
p = argparse.ArgumentParser()
p.add_argument("base", type=Path)
p.add_argument("candidate", type=Path)
p.add_argument("out", type=Path)
args = p.parse_args()
args.out.mkdir(exist_ok=True, parents=True)
receipts = {}
with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    for label, source in (("base", args.base), ("candidate", args.candidate)):
        project = root / label
        shutil.copytree(source / "src", project / "src")
        for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "README.md"):
            shutil.copy(source / name, project / name)
        (project / "examples").mkdir()
        shutil.copy(here / "count.rs", project / "examples" / "count.rs")
        subprocess.run(["cargo", "+1.100.0", "build", "--offline", "--locked", "--release",
            "--example", "count", "--target-dir", str(root / "target")], check=True, cwd=project)
        exe = root / "target/release/examples/count"
        result = subprocess.check_output([exe])
        (args.out / (label + ".csv")).write_bytes(result)
        receipts[label] = {key: sha256(path.read_bytes()).hexdigest() for key, path in (
            ("elf_sha256", exe), ("store_sha256", source / "src/store.rs"),
            ("harness_sha256", here / "count.rs"), ("lock_sha256", source / "Cargo.lock"))}
(args.out / "count_identity.json").write_text(json.dumps(receipts, indent=2) + "\n")

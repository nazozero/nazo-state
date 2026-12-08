"""Build the benchmark against a selected repository with the real application source."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("repository", type=Path)
p.add_argument("binary", type=Path)
p.add_argument("--candidate", type=Path)
a = p.parse_args()
repo = a.repository.resolve()
candidate = (a.candidate or repo / "examples/consume_once/redeem.rs").resolve()
bench = Path(__file__).resolve().with_name("bench.rs")
build = subprocess.run(["cargo", "build", "--release", "--locked", "--features", "persistence",
                        "--manifest-path", str(repo / "Cargo.toml"), "-p", "nazo-state",
                        "--message-format=json"], stdout=subprocess.PIPE, text=True, check=True)
items = [r for r in map(json.loads, build.stdout.splitlines()) if r.get("reason") == "compiler-artifact"]
rlib, = [Path(f) for r in items if r["target"]["name"]=="nazo_state" for f in r["filenames"] if f.endswith(".rlib")]
deps = {Path(f).parent for r in items for f in r["filenames"] if f.endswith((".rlib",".rmeta",".so",".dylib",".dll"))}
with tempfile.TemporaryDirectory() as t:
    main = Path(t) / "main.rs"
    main.write_text(f'#[path={json.dumps(str(candidate))}] mod redeem;\ninclude!({json.dumps(str(bench))});\n')
    subprocess.run(["rustc","--edition=2024","-O","--extern",f"nazo_state={rlib}",
                    *[v for d in sorted(deps) for v in ("-L",f"dependency={d}")],
                    str(main),"-o",str(a.binary.resolve())],check=True)

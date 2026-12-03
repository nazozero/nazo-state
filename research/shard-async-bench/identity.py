#!/usr/bin/env python3
"""Record the measured release binary, independently attributable runtime and common workload."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

here=Path(__file__).resolve().parent
repo=here.parents[1]
runtime=repo/"crates"/"nazo-shard-persistence"
manifest_files=[repo/"Cargo.toml",repo/"Cargo.lock",runtime/"Cargo.toml",here/"Cargo.toml",here/"Cargo.lock"]
sources=manifest_files+sorted((runtime/"src").rglob("*.rs"))+sorted((repo/"src").rglob("*.rs"))+sorted((here/"src").rglob("*.rs"))
def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
print(json.dumps({"git_head_at_build":subprocess.check_output(["git","-C",repo,"rev-parse","HEAD"],text=True).strip(),
                  "elf_sha256":digest(Path(sys.argv[1])),"rustc":subprocess.check_output(["rustc","-vV"],text=True).splitlines(),
                  "cargo":subprocess.check_output(["cargo","-V"],text=True).strip(),
                  "sources":{str(p.relative_to(repo)):digest(p) for p in sources}},indent=2))

#!/usr/bin/env python3
"""Freeze exact source revisions and build the same full-path harness offline."""
import argparse, hashlib, json, os, pathlib, subprocess

HERE=pathlib.Path(__file__).resolve().parent
ROOT=HERE.parents[2]
ap=argparse.ArgumentParser()
ap.add_argument('--output',required=True,type=pathlib.Path)
ap.add_argument('--rust-bin',required=True,type=pathlib.Path)
ap.add_argument('--cargo-home',required=True,type=pathlib.Path)
ap.add_argument('--rustup-home',required=True,type=pathlib.Path)
ap.add_argument('--revision',action='append',required=True,help='label=git_revision')
a=ap.parse_args()
env=os.environ.copy();env.update(PATH=str(a.rust_bin)+os.pathsep+env['PATH'],CARGO_HOME=str(a.cargo_home),RUSTUP_HOME=str(a.rustup_home))
rust=subprocess.check_output([str(a.rust_bin/'rustc'),'--version'],env=env,text=True).strip()
assert rust.startswith('rustc 1.100.0 '),rust
receipt={'rustc':rust,'harness_sha256':hashlib.sha256((HERE/'main.rs').read_bytes()).hexdigest(),'variants':[]}
files=['Cargo.toml','Cargo.lock','rust-toolchain.toml','src/lib.rs','src/store.rs','src/durable.rs','src/commit.rs','src/journal.rs']
a.output.mkdir(parents=True,exist_ok=True)
for item in a.revision:
 label,revision=item.split('=',1)
 commit=subprocess.check_output(['git','-C',str(ROOT),'rev-parse',revision],text=True).strip()
 variant=a.output/label;source=variant/'source';project=variant/'harness'
 source.mkdir(parents=True,exist_ok=True);project.mkdir(exist_ok=True)
 tracked=subprocess.check_output(['git','-C',str(ROOT),'ls-tree','-r','--name-only',commit],text=True).splitlines()
 chosen=sorted(set(files+[p for p in tracked if p.startswith('src/') and p.endswith('.rs')]))
 inputs={}
 for name in chosen:
  data=subprocess.check_output(['git','-C',str(ROOT),'show',commit+':'+name])
  dst=source/name;dst.parent.mkdir(parents=True,exist_ok=True);dst.write_bytes(data)
  inputs[name]=hashlib.sha256(data).hexdigest()
 (project/'main.rs').write_bytes((HERE/'main.rs').read_bytes())
 (project/'Cargo.toml').write_text('''[package]
name = "full-path-control"
version = "0.1.0"
edition = "2024"
rust-version = "1.100"
[dependencies]
nazo-state = { path = "../source", features = ["persistence"] }
hdrhistogram = { version = "=7.6.0", default-features = false }
libc = "0.2"
serde_json = "1"
[[bin]]
name = "full-path-control"
path = "main.rs"
[profile.release]
debug = 1
lto = "thin"
codegen-units = 1
[workspace]
''')
 cmd=[str(a.rust_bin/'cargo'),'build','--offline','--release','--manifest-path',str(project/'Cargo.toml'),'--target-dir',str(variant/'target')]
 with (variant/'build.log').open('w') as log:
  result=subprocess.run(cmd,env=env,stdout=log,stderr=subprocess.STDOUT)
 if result.returncode: raise SystemExit(f'build failed for {label}: {variant}/build.log')
 elf=variant/'target/release/full-path-control'
 row={'label':label,'commit':commit,'source_sha256':inputs,'elf':str(elf),'elf_sha256':hashlib.sha256(elf.read_bytes()).hexdigest(),'command':cmd,'cargo_lock_sha256':hashlib.sha256((project/'Cargo.lock').read_bytes()).hexdigest()}
 receipt['variants'].append(row)
 (a.output/'BUILD.json').write_text(json.dumps(receipt,indent=2)+'\n')
 print(json.dumps({'label':label,'commit':commit,'elf_sha256':row['elf_sha256']}),flush=True)

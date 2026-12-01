#!/usr/bin/env python3
"""Build unchanged fixed acceptance source, preserving all exact input identities."""
import argparse, hashlib, json, os, subprocess
from pathlib import Path
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
p=argparse.ArgumentParser()
p.add_argument('--destination-parent', type=Path, required=True)
p.add_argument('--rust-bin', type=Path, required=True)
p.add_argument('--cargo-home', type=Path, required=True)
a=p.parse_args()
refs={'baseline':'af3f425c13d345e168eddb91dec60ee53baee237','tiny':'352140a095a9ea7e0bea85356b6a6bca3704480e'}
sha=lambda x: hashlib.sha256(x).hexdigest()
env=os.environ.copy()
for key in list(env):
    if key in ('RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','CARGO_BUILD_TARGET') or key.startswith('CARGO_PROFILE_RELEASE_'):
        env.pop(key)
env.update(PATH=str(a.rust_bin)+os.pathsep+env['PATH'], CARGO_HOME=str(a.cargo_home), RUSTC=str(a.rust_bin/'rustc'),RUSTDOC=str(a.rust_bin/'rustdoc'))
compiler=subprocess.check_output([str(a.rust_bin/'rustc'),'-Vv'],env=env,text=True)
assert compiler.startswith('rustc 1.100.0 ')
receipt={'schema':1,'compiler':compiler,'source_repository':str(ROOT),'harness_changes':'none; no path rewriting was necessary','profile':'exact acceptance/Cargo.toml: release debug=2, lto=thin, codegen-units=1','variants':[]}
expected_acceptance=None
for label,commit in refs.items():
    output=a.destination_parent/f'acceptance-final-{label}'
    if output.exists() and any(output.iterdir()): raise SystemExit('Refusing nonempty build path: '+str(output))
    output.mkdir(parents=True,exist_ok=True)
    tracked=subprocess.check_output(['git','-C',str(ROOT),'ls-tree','-r','--name-only',commit],text=True).splitlines()
    chosen=sorted(path for path in tracked if path.startswith(('src/','acceptance/')) or path in ('Cargo.toml','Cargo.lock','rust-toolchain.toml','README.md'))
    inputs={}
    for path in chosen:
        data=subprocess.check_output(['git','-C',str(ROOT),'show',commit+':'+path])
        destination=output/path;destination.parent.mkdir(parents=True,exist_ok=True);destination.write_bytes(data)
        inputs[path]={'bytes':len(data),'sha256':sha(data)}
    acceptance={name:meta for name,meta in inputs.items() if name.startswith('acceptance/')}
    if expected_acceptance is None: expected_acceptance=acceptance
    else: assert acceptance==expected_acceptance,'Harness source is not byte-for-byte identical'
    (output/'SOURCE_MANIFEST.json').write_text(json.dumps({'commit':commit,'files':inputs},indent=2)+'\n')
    cmd=[str(a.rust_bin/'cargo'),'build','--release','--offline','--locked','--manifest-path',str(output/'acceptance/Cargo.toml'),'--target-dir',str(output/'target'),'--bin','acceptance-closed']
    with (output/'BUILD.log').open('w') as log:
        result=subprocess.run(cmd,env=env,stdout=log,stderr=subprocess.STDOUT)
    if result.returncode: raise SystemExit('Build failed: '+str(output/'BUILD.log'))
    for name,meta in inputs.items(): assert sha((output/name).read_bytes())==meta['sha256'],'Build modified frozen source/lock: '+name
    binary=output/'target/release/acceptance-closed'
    variant={'label':label,'commit':commit,'root':str(output),'binary':str(binary),'binary_sha256':sha(binary.read_bytes()),'source_manifest_sha256':sha((output/'SOURCE_MANIFEST.json').read_bytes()),'files':inputs,'build_command':cmd}
    receipt['variants'].append(variant)
    receipt['acceptance_source_equal']=True
    (HERE/'BUILD.json').write_text(json.dumps(receipt,indent=2)+'\n')
    print(json.dumps({'label':label,'binary':str(binary),'sha256':variant['binary_sha256']}),flush=True)

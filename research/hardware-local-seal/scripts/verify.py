#!/usr/bin/env python3
"""Run source-bound correctness gates and retain a small replay receipt."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
CARGO = str(Path.home()/'.cargo/bin/cargo')
RUSTC = str(Path.home()/'.cargo/bin/rustc')
MANIFEST = str(ROOT/'prototype/Cargo.toml')

def main():
    sources={str(p.relative_to(REPO)):hashlib.sha256(p.read_bytes()).hexdigest()
        for parent in [ROOT/'prototype',ROOT/'scripts'] for p in sorted(parent.rglob('*'))
        if p.is_file() and 'target' not in p.parts and '__pycache__' not in p.parts}
    commands=[
        ('format',[CARGO,'+1.100.0','fmt','--manifest-path',MANIFEST,'--check']),
        ('clippy',[CARGO,'+1.100.0','clippy','--locked','--offline','--manifest-path',MANIFEST,'--all-targets','--','-D','warnings']),
        ('tests',[CARGO,'+1.100.0','test','--locked','--offline','--manifest-path',MANIFEST]),
        ('release-build',[CARGO,'+1.100.0','build','--locked','--offline','--release','--manifest-path',MANIFEST,'--bins']),
        ('prefix-model',['python3',str(ROOT/'scripts/prefix_model.py')]),
        ('crash-model',['python3',str(ROOT/'scripts/crash_model.py')]),
    ]
    out={'source_commit':subprocess.check_output(['git','rev-parse','HEAD'],cwd=REPO,text=True).strip(),
         'sources':sources,'compiler':subprocess.check_output([RUSTC,'+1.100.0','-vV'],text=True),
         'timeout_per_command_s':60,'commands':[],'complete':False}
    result=ROOT/'results/verification.json'
    for name,cmd in commands:
        start=time.monotonic()
        r=subprocess.run(cmd,cwd=REPO,capture_output=True,text=True,timeout=60)
        item={'name':name,'argv':cmd,'returncode':r.returncode,'elapsed_s':time.monotonic()-start,
            'stdout_sha256':hashlib.sha256(r.stdout.encode()).hexdigest(),
            'stderr_sha256':hashlib.sha256(r.stderr.encode()).hexdigest()}
        if name=='tests':item['test_result_lines']=[line for line in r.stdout.splitlines() if 'test result:' in line]
        if r.returncode:item['diagnostic']=(r.stdout+r.stderr)[-5000:]
        out['commands'].append(item)
        result.write_text(json.dumps(out,indent=2)+'\n')
        print(json.dumps({'name':name,'returncode':r.returncode,'seconds':round(item['elapsed_s'],3)}),flush=True)
        if r.returncode:raise SystemExit(r.returncode)
    out['complete']=True
    result.write_text(json.dumps(out,indent=2)+'\n')

if __name__=='__main__':main()

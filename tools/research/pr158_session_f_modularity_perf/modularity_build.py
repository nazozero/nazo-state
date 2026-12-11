#!/usr/bin/env python3
"""Freeze actual full/reduced production artifacts, derived from B build_full.py.
No build is performed when this module is imported by static checks.
"""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import traceback
from modularity_contract import BASE, SCHEMA, PROFILE_ENV, cargo_arguments
from modularity_receipts import dependency_artifacts, receipt_contract

def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream,'sha256').hexdigest()

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('repo','out','target','lock'):parser.add_argument('--'+name,type=Path,required=True)
    parser.add_argument('--arm',choices=('full','reduced'),required=True)
    parser.add_argument('--clock-utc',required=True,help='CI-runner UTC observation, never a clock-tool claim')
    args=parser.parse_args();repo=args.repo.resolve(strict=True);out=args.out.resolve()
    args.lock.parent.mkdir(parents=True,exist_ok=True)
    with args.lock.open('a+') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        out.mkdir(parents=True,exist_ok=False)
        def git(*x):return subprocess.check_output(['git','-C',str(repo),*x])
        status=git('status','--porcelain','--untracked-files=all')
        if status or git('rev-parse','HEAD').decode().strip()!=BASE:raise RuntimeError('build source must be clean fixed b266')
        paths=[p for p in git('ls-files','-z','src','crates','Cargo.toml','Cargo.lock').decode().split('\0') if p]
        sources={p:digest(repo/p) for p in paths if (repo/p).is_file()}
        env=dict(os.environ)
        for key in list(env):
            if key.startswith('CARGO_PROFILE_') or key in ('RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER'):
                env.pop(key)
        env.update(PROFILE_ENV,CARGO_BUILD_JOBS='2',CARGO_INCREMENTAL='0',CARGO_TARGET_DIR=str(args.target.resolve()))
        command=[env.get('CARGO','cargo'),*cargo_arguments(args.arm)]
        manifest=dict(schema=SCHEMA,capability_arm=args.arm,head=BASE,head_tree=git('rev-parse','HEAD^{tree}').decode().strip(),
                      source_sha256=sources,source_diff_sha256=hashlib.sha256(git('diff','HEAD')).hexdigest(),source_status_clean=True,
                      clock=dict(source='ci-runner',observed_utc=args.clock_utc),boot_id=Path('/proc/sys/kernel/random/boot_id').read_text().strip(),
                      affinity=sorted(os.sched_getaffinity(0)),repo=str(repo),
                      rustc=subprocess.check_output([env.get('RUSTC','rustc'),'-Vv'],env=env,text=True),
                      command=command,environment={k:v for k,v in env.items() if k.startswith('CARGO_PROFILE_') or k in ('CARGO_BUILD_JOBS','CARGO_INCREMENTAL','CARGO_TARGET_DIR')},complete=False)
        def save():
            temp=out/'manifest.json.tmp';temp.write_text(json.dumps(manifest,indent=2)+'\n');temp.replace(out/'manifest.json')
        save();started=time.monotonic()
        try:
            with (out/'build.jsonl').open('w') as stdout,(out/'build.log').open('w') as stderr:
                code=subprocess.run(command,cwd=repo,env=env,stdout=stdout,stderr=stderr).returncode
            manifest.update(exit_code=code,elapsed_seconds=time.monotonic()-started,cargo_messages_sha256=digest(out/'build.jsonl'))
            if code:raise RuntimeError('Cargo build failed; inspect build.log')
            all_artifacts=[a for l in (out/'build.jsonl').read_text().splitlines() if (a:=json.loads(l)).get('reason')=='compiler-artifact']
            artifacts=[a for a in all_artifacts if a['target']['name'] in ('nazo_state','nazo_state_server','nazo-state-server')]
            manifest.update(artifacts=artifacts,dependency_artifacts=dependency_artifacts(all_artifacts))
            frozen=out/'deps';frozen.mkdir();manifest['frozen_dependencies']={};manifest['dependency_directory']=str(frozen)
            files=sorted({p for a in all_artifacts for p in a['filenames'] if p.endswith(('.rlib','.so'))})
            for source in files:
                destination=frozen/Path(source).name
                if destination.exists():raise RuntimeError('ambiguous frozen dependency basename')
                shutil.copy2(source,destination);manifest['frozen_dependencies'][destination.name]=digest(destination)
            for item in artifacts:
                name=item['target']['name']
                if name=='nazo-state-server' and item.get('executable'):
                    shutil.copy2(item['executable'],out/'server');manifest['server']=dict(path=str(out/'server'),sha256=digest(out/'server'))
                if name in ('nazo_state','nazo_state_server'):
                    rlibs=[p for p in item['filenames'] if p.endswith('.rlib')]
                    if len(rlibs)!=1:raise RuntimeError('expected one actual production rlib')
                    path=frozen/Path(rlibs[0]).name
                    manifest['core_rlib' if name=='nazo_state' else 'service_rlib']=dict(path=str(path),sha256=digest(path),features=item['features'],origin=rlibs[0])
            manifest['sources_unchanged']=all((repo/p).is_file() and digest(repo/p)==v for p,v in sources.items()) and not git('status','--porcelain','--untracked-files=all')
            manifest['complete']=True
            receipt_contract(manifest)
        except BaseException as error:
            manifest.update(complete=False,failure=repr(error),traceback=traceback.format_exc())
            raise
        finally:
            manifest['elapsed_seconds']=time.monotonic()-started;save()
        print(json.dumps(dict(complete=True,capability_arm=args.arm,out=str(out),server_sha256=manifest['server']['sha256'])),flush=True)

if __name__=='__main__':main()

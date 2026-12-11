#!/usr/bin/env python3
"""Prepare/build/measure fixed b266 full versus reduced capabilities serially in CI.
Importing this file performs no build or workload. Root reviews and publishes
this bundle separately; merely preparing it does not start a workflow.
"""
import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import modularity_perf as perf
import modularity_receipts as receipts

from modularity_contract import BASE, HELPER_SHA256, CORE, SERVICE
WIRE_PATH = "tools/redis_compat/pr158_performance/driver.rs"
PREFIX = "tools/research/pr158_session_f_modularity_perf"
WORKFLOW = ".github/workflows/pr158-session-f-modularity-perf.yml"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="microseconds")


def write_json(path, value):
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def kill_group(child):
    # Kill the whole cargo/rustc or runner/server/client process group, including
    # on a deadline. Killing only the top-level Python builder is insufficient.
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    child.wait(timeout=5)


def interrupted(number, _frame):
    raise InterruptedError(f"received signal {number}")


@contextmanager
def resource_lock(path):
    with path.open("a+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


class Study:
    def __init__(self, output, seconds):
        output.mkdir(parents=True, exist_ok=False)
        self.output = output
        self.logs = output / "steps"
        self.logs.mkdir()
        self.deadline = time.monotonic() + seconds
        self.state = dict(schema="pr158-session-f-modularity-ci-v1", complete=False,
                          clock_source="ci-runner", started_utc=utc(), deadline_seconds=seconds,
                          base=BASE, experiment_variable="exact full-default versus only replication/cluster/sentinel disabled at identical source", steps=[],
                          scope="New same-source O3/off/debug0/global-CGU128 production ELFs, full/reduced capability selections. Standalone native Memory only; not a source-change study and not default-feature nonregression against old 256/3207. JSON/Lua/Search compositions with A require separate validation.",
                          run=dict(id=os.environ.get("GITHUB_RUN_ID"), attempt=os.environ.get("GITHUB_RUN_ATTEMPT"),
                                   repository=os.environ.get("GITHUB_REPOSITORY"), ref=os.environ.get("GITHUB_REF"),
                                   sha=os.environ.get("GITHUB_SHA"), runner=os.environ.get("RUNNER_NAME")),
                          builder_clock_note="This dedicated builder records CI-runner UTC explicitly; never a clock-tool claim.")
        self.save()

    def save(self):
        write_json(self.output / "orchestration.json", self.state)

    def step(self, label, command, *, cwd, env, timeout):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "whole CI study deadline exceeded before " + label)
        budget = min(timeout, remaining)
        index = len(self.state["steps"])
        prefix = self.logs / f"{index:02d}-{label}"
        stdout, stderr = prefix.with_suffix(".stdout.log"), prefix.with_suffix(".stderr.log")
        item = dict(label=label, command=list(map(str, command)), cwd=str(cwd), timeout_seconds=budget,
                    started_utc=utc(), stdout=str(stdout), stderr=str(stderr), complete=False)
        self.state["steps"].append(item)
        self.save()
        print(json.dumps(dict(phase=label, started_utc=item["started_utc"], timeout_seconds=budget)), flush=True)
        started = time.monotonic()
        child = None
        try:
            with stdout.open("wb") as out, stderr.open("wb") as err:
                child = subprocess.Popen(item["command"], cwd=cwd, env=env, stdout=out, stderr=err,
                                         start_new_session=True)
                item["pid"] = child.pid
                self.save()
                code = child.wait(timeout=budget)
            item.update(exit_code=code, complete=code == 0)
            require(code == 0, f"step {label} exited {code}; see original logs")
        except BaseException as error:
            item["failure"] = repr(error)
            if child is not None:
                kill_group(child)
                item["exit_code"] = child.returncode
            raise
        finally:
            item.update(ended_utc=utc(), elapsed_seconds=time.monotonic() - started)
            for key, path in (("stdout_sha256", stdout), ("stderr_sha256", stderr)):
                if path.exists():
                    item[key] = digest(path)
            self.save()
        return stdout

    def finish(self):
        self.state["ended_utc"] = utc()
        self.save()
        # Dependencies remain in place for validation/measurement. Upload may
        # omit their bytes; their individual hashes are still in this inventory.
        files = {}
        for path in sorted(self.output.rglob("*")):
            if path.is_file() and path != self.output / "file-hashes.json":
                files[str(path.relative_to(self.output))] = dict(bytes=path.stat().st_size, sha256=digest(path))
        write_json(self.output / "file-hashes.json", dict(algorithm="sha256", files=files,
                   excludes="file-hashes.json itself to avoid a circular hash; no measured dependency files were deleted"))


def build_environment(work):
    env = dict(os.environ)
    for key in list(env):
        if key.startswith(("CARGO_PROFILE_", "CARGO_BUILD_", "CARGO_TARGET_")) or key in (
                "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                "RUSTC_BOOTSTRAP", "RUSTC", "CARGO", "CARGO_NET_OFFLINE"):
            env.pop(key)
    env.update(CARGO_HOME=str(work / "cargo-home"), CARGO_TARGET_DIR=str(work / "target"),
               CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0", RUSTUP_TOOLCHAIN="1.100.0",
               PYTHONDONTWRITEBYTECODE="1")
    return env


def retained_environment(env):
    # Do not dump arbitrary CI environment values or credential variables.
    return {k: v for k, v in env.items() if k.startswith(("CARGO_PROFILE_", "CARGO_BUILD_", "CARGO_TARGET_"))
            or k in ("CARGO_HOME", "CARGO", "RUSTC", "RUSTUP_TOOLCHAIN", "CARGO_INCREMENTAL",
                     "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER")}


def verify_frozen_inputs(repository):
    frozen=json.loads((HERE/'input-manifest.json').read_text())
    require(frozen['base']==BASE and frozen['schema']=='pr158-f-modularity-inputs-v1','input freeze/base mismatch')
    for path,expected in frozen['files'].items():
        require(not Path(path).is_absolute() and '..' not in Path(path).parts,'invalid frozen input path')
        require(digest(repository/path)==expected, 'frozen input changed: '+path)
    return frozen

def run(args):
    repository=args.repository.resolve(strict=True);work=args.work_root.resolve();output=args.output.resolve()
    for left,right in ((repository,work),(repository,output),(work,output)):
        require(left!=right and left not in right.parents and right not in left.parents,'repository/work/output roots must be separate')
    require(not work.exists(),'work root already exists; never clean another checkout')
    study=Study(output,args.total_timeout)
    try:
        require(os.environ.get('GITHUB_ACTIONS')=='true','CI-runner-clock entry point only')
        require(args.clients==[1,4],'frozen client counts are 1,4')
        frozen=verify_frozen_inputs(repository)
        work.mkdir(parents=True,exist_ok=False);source=work/'source';target=work/'target';lock=work/'heavy.lock'
        inputs=output/'inputs';inputs.mkdir()
        for p in sorted(HERE.rglob('*')):
            if p.is_file() and '__pycache__' not in p.parts:
                destination=inputs/p.relative_to(HERE);destination.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(p,destination)
        shutil.copyfile(repository/WORKFLOW,inputs/Path(WORKFLOW).name)
        input_hashes={str(p.relative_to(inputs)):digest(p) for p in inputs.rglob('*') if p.is_file()}
        write_json(output/'inputs.json',input_hashes)
        builder=inputs/'modularity_build.py';runner=inputs/'modularity_perf.py';env=build_environment(work)
        def step(label,command,cwd=repository,timeout=120):
            return study.step(label,command,cwd=cwd,env=env,timeout=timeout)
        harness_head=step('harness-head',['git','rev-parse','HEAD','HEAD^{tree}']).read_text().splitlines()
        step('measurement-checkout',['git','worktree','add','--detach',str(source),BASE])
        head=step('source-head',['git','rev-parse','HEAD'],cwd=source).read_text().strip()
        status=step('source-status',['git','status','--porcelain','--untracked-files=all'],cwd=source).read_text()
        require(head==BASE and not status,'measurement checkout is not clean b266')
        for path,expected in HELPER_SHA256.items():require(digest(source/path)==expected,'original measured helper changed: '+path)
        step('static-harness-checks',[sys.executable,'-B',str(inputs/'modularity_static_checks.py'),'--repo',str(source),
             '--scratch',str(output/'static-tmp'),'--report',str(output/'static-checks.json')],cwd=source)
        configs=[base/'.cargo'/name for base in (source,*source.parents) for name in ('config','config.toml') if (base/'.cargo'/name).exists()]
        require(not configs,'unexpected ambient Cargo configuration')
        rustc=step('rustc-path',['rustup','which','--toolchain','1.100.0','rustc']).read_text().strip()
        cargo=step('cargo-path',['rustup','which','--toolchain','1.100.0','cargo']).read_text().strip();env.update(RUSTC=rustc,CARGO=cargo)
        compiler=step('compiler-version',[rustc,'-Vv'],cwd=source).read_text();require('release: 1.100.0\n' in compiler,'unexpected rustc release')
        cargo_version=step('cargo-version',[cargo,'-V'],cwd=source).read_text().strip()
        study.state.update(harness_source=harness_head,measurement_source=str(source),target_directory=str(target),output_directory=str(output),
              compiler=dict(rustc=compiler,rustc_path=rustc,rustc_sha256=digest(rustc),cargo=cargo_version,cargo_path=cargo,cargo_sha256=digest(cargo)),
              compiler_environment=retained_environment(env),contract=dict(aa_pairs=6,ab_pairs=6,clients=[1,4],surfaces=['standalone'],
              pipeline=16,keys=64,value_bytes=32,aa_bounds=perf.AA_BOUNDS,clock_source='ci-runner',cpu_sharing='explicitly enabled',
              source_change=False,feature_arms=dict(core=CORE,service=SERVICE)),input_manifest_sha256=digest(HERE/'input-manifest.json'))
        study.save()
        with resource_lock(lock):step('fetch-locked-dependencies',[cargo,'fetch','--locked'],cwd=source,timeout=600)
        builds=output/'builds';builds.mkdir();build_paths={}
        for arm in ('full','reduced'):
            destination=builds/arm;build_paths[arm]=destination;observed=utc()
            write_json(output/(arm+'-build-clock.json'),dict(source='ci-runner',observed_utc=observed,clock_tool_used=False))
            command=[sys.executable,'-B',str(builder),'--repo',str(source),'--out',str(destination),'--target',str(target),
                     '--lock',str(lock),'--arm',arm,'--clock-utc',observed]
            step(arm+'-production-build',command,cwd=source,timeout=args.build_timeout)
            require(json.loads((destination/'manifest.json').read_text())['complete'] is True,'production build incomplete')
        manifests={arm:json.loads((path/'manifest.json').read_text()) for arm,path in build_paths.items()}
        before,after=(manifests[arm]['source_sha256'] for arm in ('full','reduced'))
        require(before==after,'feature arms must use byte-identical source maps')
        require(not step('final-source-status',['git','status','--porcelain','--untracked-files=all'],cwd=source).read_text(),'source changed after builds')
        write_json(output/'source-comparison.json',dict(base=BASE,changed_paths=[],source_path=str(source),target_path=str(target),
              source_paths=len(before),source_change=False,feature_arms=dict(core=CORE,service=SERVICE),
              interpretation='Compile-time capability selection at the SAME source, not a source-code performance change or old-main nonregression.'))
        wire_dir=output/'wire';wire_dir.mkdir();wire_binary=wire_dir/'wire-driver';wire_path=wire_dir/'receipt.json'
        wire_command=[rustc,'--edition=2024','--cfg','wire_only','--check-cfg','cfg(wire_only)','--check-cfg','cfg(embedded_commands)',
                      '-C','opt-level=3','-C','lto=off','-C','debuginfo=0','-C','codegen-units=128',str(source/WIRE_PATH),'-o',str(wire_binary)]
        wire_receipt=dict(schema=receipts.WIRE_SCHEMA,complete=False,clock_source='ci-runner',started_utc=utc(),
              command=wire_command,rustc=compiler,environment=retained_environment(env),
              source=dict(path=str(source/WIRE_PATH),sha256=HELPER_SHA256[WIRE_PATH]),binary=dict(path=str(wire_binary)))
        write_json(wire_path,wire_receipt)
        try:
            with resource_lock(lock):step('shared-wire-build',wire_command,cwd=source,timeout=180)
            wire_receipt.update(complete=True,exit_code=0,source_unchanged=digest(source/WIRE_PATH)==HELPER_SHA256[WIRE_PATH]);wire_receipt['binary']['sha256']=digest(wire_binary)
        except BaseException as error:
            wire_receipt.update(failure=repr(error),source_unchanged=digest(source/WIRE_PATH)==HELPER_SHA256[WIRE_PATH]);raise
        finally:
            wire_receipt['ended_utc']=utc();write_json(wire_path,wire_receipt)
        h=perf.helpers(source)
        identities={role:receipts.identify(build_paths[arm]/'server',build_paths[arm]/'manifest.json',h) for role,arm in (('baseline','full'),('candidate','reduced'))}
        receipts.require_comparable(identities);wire_identity=receipts.identify_wire(wire_binary,wire_path,identities,h)
        write_json(output/'preflight-contracts.json',dict(passed=True,identities=identities,wire=wire_identity,
            note='All actual production/dependency bytes and actual Cargo feature artifacts checked. Only the declared exact feature selection differs; sources identical.'))
        command=[sys.executable,'-B',str(runner),'--repo',str(source),'--baseline',str(build_paths['full']/'server'),'--candidate',str(build_paths['reduced']/'server'),
            '--baseline-receipt',str(build_paths['full']/'manifest.json'),'--candidate-receipt',str(build_paths['reduced']/'manifest.json'),
            '--wire-driver',str(wire_binary),'--wire-receipt',str(wire_path),'--heavy-lock',str(lock),'--outdir',str(output/'measurement'),
            '--surfaces','standalone','--aa-blocks','6','--ab-blocks','6','--clients','1,4','--allow-cpu-sharing',
            '--clock-source','ci-runner','--clock-utc',utc(),'--total-timeout',str(args.measurement_timeout)]
        step('paired-aa6-then-ab6',command,cwd=source,timeout=args.measurement_timeout+30)
        metadata=json.loads((output/'measurement/metadata.json').read_text())
        require(metadata['complete'] is True and metadata['completed_cells']==96 and metadata['aa_gate']['state']=='passed','measurement incomplete or AA gate not passed')
        require({c['surface'] for c in metadata['schedule']}=={'standalone'},'unexpected distributed surface')
        require(input_hashes=={str(p.relative_to(inputs)):digest(p) for p in inputs.rglob('*') if p.is_file()},'retained harness inputs changed')
        require(verify_frozen_inputs(repository)==frozen,'published harness input manifest changed')
        study.state['complete']=True
    except BaseException as error:
        study.state['failure']=dict(error=repr(error),traceback=traceback.format_exc());raise
    finally:study.finish()

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('repository','work-root','output'):parser.add_argument('--'+name,type=Path,required=True)
    parser.add_argument('--clients',type=perf.client_counts,default=[1,4])
    parser.add_argument('--total-timeout',type=int,default=3000)
    parser.add_argument('--build-timeout',type=int,default=1200)
    parser.add_argument('--measurement-timeout',type=int,default=900)
    args=parser.parse_args()
    require(all(v>0 for v in (args.total_timeout,args.build_timeout,args.measurement_timeout)),'deadlines must be positive')
    signal.signal(signal.SIGTERM,interrupted);signal.signal(signal.SIGINT,interrupted);run(args)

if __name__=='__main__':main()

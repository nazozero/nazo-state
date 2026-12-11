#!/usr/bin/env python3
"""One C candidate per runner: fixed-path serial builds, complete AA and AB panels.

Inherits E's command/process-group, toolchain, host and source receipt framework.
Builds use the frozen B-v1 builder; E's Cargo-output parser is never called.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import sys
import time
import traceback

sys.dont_write_bytecode=True
HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE/'vendor'))
import e_ci_study as inherited
from plans import REFS,AA_FIRST,AB_FIRST,AA_BOUNDS,blueprint,cpu_allocation,UnsupportedTopology,TIMED_MS,LOOP_BUDGET_MS,MAX_WAL_MIB

inherited.REFS=REFS
require,now,sha,save,receipt,host,progress=(inherited.require,inherited.now,inherited.sha,
    inherited.save,inherited.receipt,inherited.host,inherited.progress)
CLOCK_PREPARATION_OBSERVATION='2026-12-11 13:12:13 UTC'
LATEST_OBSERVED_PR_HEAD='ff77e624151ad976ce7ef4440fe2a95b3e96c507'
FROZEN_DRIVER_SHA='1bf3f852fb777d2ad052482cc7b5bfad8602b427981f099f79e93811952cd2ec'
WIRE_TESTS=(
    'handshake_tests::hello_consumes_the_complete_map_and_nested_module_data',
    'handshake_tests::hello_rejects_array_wrong_or_repeated_proto_and_truncated_maps',
    'tracking_control_tests::disabled_sends_no_control_and_matched_states_check_their_own_mode',
)


def freeze_harness(output):
    target=output/'harness'
    shutil.copytree(HERE,target,ignore=shutil.ignore_patterns('__pycache__','*.pyc'))
    files={str(path.relative_to(target)):receipt(path) for path in sorted(target.rglob('*')) if path.is_file()}
    for relative,item in files.items():
        require(sha(HERE/relative)==item['sha256'],'harness copy changed: '+relative)
        (target/relative).chmod(0o444)
    require(files['runtime/driver.rs']['sha256']==FROZEN_DRIVER_SHA,'the framing geometry-only Rust driver changed')
    require(files['runtime/session-b-build-reviewed-v1.py']['sha256']==
        '469d231948c815094460b7116e9f48c38700d04fd18f3b52fb01248bc56e99b1','B-v1 builder changed')
    require(files['correctness/framing_wire_cases.py']['sha256']=='dfecc1e1a7c809a5460c1b5a6a2e47d99508e38cd1d263759624920fe337d9f0', 'normal framing oracle changed')
    save(output/'harness-manifest.json',files)
    return target


def fixture_prerequisite(output):
    raw=Path('/proc/sys/net/ipv4/tcp_wmem').read_text().strip()
    maximum=int(raw.split()[2])
    with socket.socket(socket.AF_INET,socket.SOCK_STREAM) as probe:
        probe.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,64*1024)
        received=probe.getsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF)
    payload=sum(768*1024+index*37 for index in range(6))
    value=dict(tcp_wmem=raw,send_autotuning_ceiling=maximum,requested_receive_bytes=64*1024,
        observed_receive_capacity=received,headroom_bytes=64*1024,payload_bytes_min=payload,
        capacity_guard=maximum+received+64*1024,passed=payload>maximum+received+64*1024,
        interpretation='network_semantics fixed unread-array prerequisite, not a product/performance verdict; no sysctl changes or skipped backpressure')
    save(output/'fixture-prerequisite.json',value)
    require(value['passed'],'Fixed backpressure fixture does not exceed runner TCP buffering; stop before expensive builds')


class Study(inherited.Study):
    def __init__(self,args,output,harness,cases,smokes,resources):
        super().__init__(args,output,harness,{}, {}, [], [])
        self.cases,self.smokes,self.resources=cases,smokes,resources
        self.builder=harness/'runtime/session-b-build-reviewed-v1.py'
        self.report.update(study=args.study,topology=args.topology,resources=resources,
            latest_observed_pr_head=dict(commit=LATEST_OBSERVED_PR_HEAD,observed_at='2026-12-11 11:30:02 UTC',source='root session observation; informational, not the experimental baseline'),
            preparation_clock_observation=CLOCK_PREPARATION_OBSERVATION,
            aa_failure_policy='complete all declared AB pairs, mark affected cases diagnostic and finish non-green; never subtract AA drift')

    def worktree(self,name):
        ref=REFS[name]
        _,found=self.commands.run('find-'+name,['git','cat-file','-e',ref['commit']+'^{commit}'],self.args.repo,30,allow_failure=True)
        if found['returncode']:
            self.commands.run('fetch-'+name,['git','fetch','--no-tags','--no-write-fetch-head',self.args.remote,ref['commit']],self.args.repo,180)
        path=self.output/'worktrees/source'
        if self.source_role is None:
            require(name=='baseline','first build must be frozen baseline')
            self.commands.run('worktree-baseline',['git','worktree','add','--detach',path,ref['commit']],self.args.repo,120)
        else:
            previous=self.report['builds'][self.source_role]
            require(sha(previous['path'])==previous['sha256'],'previous freeze receipt changed')
            frozen=json.loads(Path(previous['path']).read_text())
            require(frozen['complete'] and frozen['sources_unchanged'],'previous build is not completely frozen')
            for item in frozen['immutable_artifacts']:
                require(sha(item['path'])==item['sha256'],'previous immutable ELF/dependency changed')
            clean,_=self.commands.text('before-checkout-'+name,['git','status','--porcelain=v1','--untracked-files=all'],path)
            require(not clean,'owned source worktree is dirty; no forced checkout/reset')
            self.commands.run('checkout-'+name,['git','checkout','--detach',ref['commit']],path,120)
        head,_=self.commands.text('head-'+name,['git','rev-parse','HEAD'],path)
        tree,_=self.commands.text('tree-'+name,['git','rev-parse','HEAD^{tree}'],path)
        require(head==ref['commit'] and tree==ref['tree'],'unexpected frozen source commit/tree')
        if name!='baseline':
            chain,_=self.commands.text('chain-'+name,['git','rev-list','--reverse',REFS['baseline']['commit']+'..'+head],path)
            require(chain.splitlines()==ref['chain'],'candidate ancestry differs from the declared independent chain')
            parent=REFS['baseline']['commit']
            for index,commit in enumerate(ref['chain']):
                parents,_=self.commands.text(f'parent-{name}-{index}',['git','show','-s','--format=%P',commit],path)
                require(parents.split()==[parent],'unexpected extra parent/merge in candidate chain')
                parent=commit
            changed,_=self.commands.text('changed-'+name,['git','diff','--name-only',REFS['baseline']['commit'],head],path)
            require(sorted(changed.splitlines())==sorted(ref['changed_paths']),'candidate includes undeclared source changes')
        self.source_role=name
        return path

    def build(self,name):
        source=self.worktree(name)
        directory=self.output/'builds'/name
        before=self.source(name,source,'before')
        save(self.output/'configs'/f'{name}-source-before.json',before)
        if name=='baseline':
            require({path.name for path in self.target.iterdir()}=={'owner.json'},
                    'baseline target must contain only the study ownership receipt, with no reused Cargo artifacts')
            self.commands.run('fetch-locked-dependencies',[self.cargo,'fetch','--locked','--target','x86_64-unknown-linux-gnu'],
                source,300,env=self.env,recorded_env=self.overrides)
        # Both potentially changed first-party packages are forced fresh. All
        # other production paths are constrained by the exact source diff above.
        if name!='baseline':
            # Cargo 1.100 clean may reject a new nonempty directory containing
            # only owner.json. The baseline is proved fresh instead; candidate
            # clean operates only after Cargo itself created real cache markers.
            self.commands.run('clean-first-party-'+name,[self.cargo,'clean','--release','--offline','--locked',
                '-p','nazo-state','-p','nazo-state-server'],source,120,env=self.env,recorded_env=self.overrides)
        invoked=now()
        command=[sys.executable,self.builder,'--repo',source,'--out',directory,'--target',self.target,
            '--lock',self.output/'heavy.lock','--actual-time',CLOCK_PREPARATION_OBSERVATION,'--freeze-deps']
        log,_=self.commands.run('build-'+name,command,source,self.args.build_timeout,
            env=self.env,recorded_env=self.overrides)
        manifest=json.loads((directory/'manifest.json').read_text())
        require(manifest['complete'] and manifest['sources_unchanged'],'B builder did not freeze a complete build')
        require(all(item.get('fresh') is False for item in manifest['artifacts']),
                'forced-clean core/service artifacts must not be reported fresh')
        # B's original robust JSON handling is retained; mixed non-JSON Cargo
        # lines are preserved and skipped here as in B, never parsed with E build().
        artifacts=[]
        for line in (directory/'build.jsonl').read_text().splitlines():
            try:item=json.loads(line)
            except ValueError:continue
            if item.get('reason')=='compiler-artifact':artifacts.append(item)
        origins={Path(path).name:Path(path) for item in artifacts for path in item['filenames'] if path.endswith(('.rlib','.so'))}
        require(set(origins)==set(manifest['frozen_dependencies']),'frozen dependency receipt is not the complete recorded Cargo closure')
        records=[]
        for filename,digest in manifest['frozen_dependencies'].items():
            frozen=Path(manifest['dependency_directory'])/filename
            origin=origins[filename]
            require(sha(frozen)==digest==sha(origin),'dependency copy changed')
            require((frozen.stat().st_dev,frozen.stat().st_ino)!=(origin.stat().st_dev,origin.stat().st_ino),
                    'frozen dependency shares mutable target inode')
            frozen.chmod(0o444);records.append(receipt(frozen))
        executable=next(item['executable'] for item in manifest['artifacts'] if item.get('executable'))
        server=Path(manifest['server']['path'])
        require(sha(executable)==sha(server)==manifest['server']['sha256'],'frozen service copy differs from Cargo executable')
        require((server.stat().st_dev,server.stat().st_ino)!=(Path(executable).stat().st_dev,Path(executable).stat().st_ino),'frozen server shares target inode')
        server.chmod(0o555);records.append(inherited.elf_receipt(server))
        sys.path.insert(0,str(self.harness/'runtime'))
        import session_b
        contract,verification=session_b.validate_manifest(manifest)
        after=self.source(name,source,'after')
        require(before['tracked_files']==after['tracked_files'],'source changed during build')
        save(directory/'source-before.json',before);save(directory/'source-after.json',after)
        save(directory/'freeze.json',dict(complete=True,sources_unchanged=True,ref=REFS[name],
            source_path=str(source),manifest=receipt(directory/'manifest.json'),immutable_artifacts=records,
            validated_contract=contract,verification=verification,builder=receipt(self.builder),
            toolchain=self.report['toolchain'],build_environment=self.report['build_environment'],
            command_receipt=receipt(log/'result.json'),ci_invocation_utc=invoked,
            clock_observation_scope='B actual-time is the root session clock-tool observation during protocol preparation; not a CI build timestamp',
            recorded_cargo_dependency_closure_verified=True,
            first_party_freshness=('new private target, no clean or fabricated cache markers; fresh=false'
                if name=='baseline' else 'clean after real baseline Cargo build; fresh=false'),
            finished=now()))
        (directory/'manifest.json').chmod(0o444)
        self.report['builds'][name]=receipt(directory/'freeze.json')
        self.frozen_hashes[str(server)]=sha(server)
        self.checkpoint()
        return receipt(directory/'manifest.json')

    def wire(self):
        runtime=self.harness/'runtime'
        self.commands.run('wire-attachment',[sys.executable,runtime/'build_wire.py','--profile','o3-off-128',
            '--rustc',self.rustc,'--output',self.output/'wire-build'],self.output,180,env=self.env,recorded_env=self.overrides)
        self.wire_manifest=self.output/'wire-build/wire-manifest.json'
        self.commands.run('wire-test-build',[self.rustc,'--edition=2024','-C','opt-level=3','-C','lto=off',
            '-C','debuginfo=0','-C','codegen-units=128','--check-cfg','cfg(wire_only)','--check-cfg','cfg(embedded_commands)',
            '--cfg','wire_only','--test',runtime/'driver.rs','-o',self.output/'wire-tests'],self.output,180,
            env=self.env,recorded_env=self.overrides)
        tests=[]
        for index,name in enumerate(WIRE_TESTS):
            directory,_=self.commands.run(f'wire-test-{index}',[self.output/'wire-tests','--exact',name,'--nocapture','--test-threads=1'],self.output,30)
            require('1 passed; 0 failed' in (directory/'stdout').read_text(),'named wire test did not execute exactly once')
            tests.append(dict(name=name,command=receipt(directory/'result.json')))
        self.report['wire']=dict(attachment=receipt(self.wire_manifest),tests=tests,test_elf=inherited.elf_receipt(self.output/'wire-tests'))
        self.checkpoint()

    def correctness(self,name,manifest_receipt):
        manifest=json.loads(Path(manifest_receipt['path']).read_text())
        for script,expected in (('network_semantics.py',101),('tracking_tcp.py',45)):
            target=self.output/'correctness'/f'{name}-{Path(script).stem}'
            log,_=self.commands.run(f'correctness-{name}-{Path(script).stem}',[sys.executable,self.harness/'correctness'/script,
                '--binary',manifest['server']['path'],'--output',target,'--timeout-seconds','180'],self.output,210)
            observed=json.loads((target/'report.json').read_text())
            require(observed['complete'] and observed['counts']==dict(passed=expected,failed=0,running=0),'full TCP correctness gate failed')
            self.report['stages'].append(dict(name=f'{name}-{script}',kind='correctness',complete=True,
                report=receipt(target/'report.json'),command=receipt(log/'result.json')))
            self.checkpoint()
        target=self.output/'correctness'/f'{name}-framing_wire_cases'
        log,_=self.commands.run(f'correctness-{name}-framing_wire_cases',
            [sys.executable,self.harness/'correctness/framing_wire_cases.py',
             '--binary',manifest['server']['path'],'--output',target,'--timeout-seconds','180'],self.output,210)
        observed=json.loads((target/'report.json').read_text())
        require(observed['complete'] and observed['counts']==dict(passed=36,failed=0,running=0,expected=36)
                and observed['commands']==786 and observed['exchanges']==276
                and not observed.get('cleanup_errors'), 'normal wide-array TCP correctness gate failed')
        self.report['stages'].append(dict(name=f'{name}-framing_wire_cases.py',kind='correctness',complete=True,
            report=receipt(target/'report.json'),command=receipt(log/'result.json')))
        self.checkpoint()


    def panel(self,name,roles,cases,kind,first_roles,aa_summary=None):
        config=dict(kind=kind,study=self.args.study,topology=self.args.topology,roles=roles,cases=cases,first_roles=first_roles,
            milliseconds=TIMED_MS,loop_time_budget_ms=LOOP_BUDGET_MS,max_wal_mib=MAX_WAL_MIB,
            resources=self.resources,wire_manifest=str(self.wire_manifest),
            storage=str(self.output/'perf-storage'),aa_bounds=AA_BOUNDS,
            order_interpretation='Both AA and AB use ABBAAB as the first role of each two-run pair; six pairs each')
        path=self.output/'configs'/f'{name}.json';save(path,config)
        target=self.output/'runs'/name
        command=[sys.executable,self.harness/'ci_panel.py','--config',path,'--output',target]
        if aa_summary:command+=['--aa-summary',aa_summary]
        self.commands.run('panel-'+name,command,self.output,self.args.panel_timeout)
        done=json.loads((target/'completion.json').read_text())
        require(done['complete'] and done['rows']==len(cases)*len(first_roles)*2,'panel missing rows')
        self.report['stages'].append(dict(name=name,kind=kind,complete=True,config=receipt(path),
            identity=receipt(target/'identity.json'),runs=receipt(target/'runs.jsonl')))
        self.checkpoint()
        return target/'paired-summary.json' if kind!='smoke' else None

    def execute(self):
        fixture_prerequisite(self.output)
        self.toolchain()
        cargo_home=self.output/'private-cargo-home';cargo_home.mkdir()
        self.overrides.update(CARGO=self.cargo,CARGO_HOME=str(cargo_home))
        self.env.update(self.overrides)
        self.report['build_environment']['overrides']=self.overrides
        self.checkpoint()
        baseline=self.build('baseline')
        self.wire()
        self.correctness('baseline',baseline)
        self.panel('baseline-smoke',{'baseline_a':baseline,'baseline_b':baseline},self.smokes,'smoke',['A'])
        candidate=self.build(self.args.study)
        self.correctness('candidate',candidate)
        self.panel('candidate-smoke',{'candidate_a':candidate,'candidate_b':candidate},self.smokes,'smoke',['A'])
        aa=self.panel('all-cases-aa',{'baseline_a':baseline,'baseline_b':baseline},self.cases,'aa',AA_FIRST)
        ab=self.panel('all-cases-ab',{'baseline':baseline,'candidate':candidate},self.cases,'ab',AB_FIRST,aa)
        summary=json.loads(ab.read_text())
        self.report.update(status='completed_valid_pairs' if summary['passed'] else 'completed_diagnostic_aa',
            paired_summary=receipt(ab),all_cases_aa=receipt(aa),performance_improvement_claim=False)
        return summary['passed']


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--study',choices=['framing'],required=True)
    parser.add_argument('--topology',choices=['isolated'],required=True)
    parser.add_argument('--repo',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--remote',default='origin')
    parser.add_argument('--cargo');parser.add_argument('--rustc')
    parser.add_argument('--budget-seconds',type=int,default=4800)
    parser.add_argument('--build-timeout',type=int,default=1500)
    parser.add_argument('--panel-timeout',type=int,default=1800)
    parser.add_argument('--plan-only',action='store_true')
    args=parser.parse_args();args.started_monotonic=time.monotonic()
    args.repo,args.output=args.repo.resolve(),args.output.resolve()
    require(sys.platform=='linux','Linux /proc and socket controls required')
    require(args.repo.is_dir() and not args.output.is_relative_to(args.repo),'output must be a new directory outside source checkout')
    require(0<args.budget_seconds<=4800 and min(args.build_timeout,args.panel_timeout)>0,'invalid bounded job budget')
    args.output.mkdir(parents=True,exist_ok=False)
    initial=dict(status='preparing',started=now(),plan_only=args.plan_only,study=args.study,topology=args.topology)
    save(args.output/'result.json',initial)
    study=None
    try:
        if args.topology!='isolated':
            raise UnsupportedTopology('framing declares isolated topology only; no unplanned topology expansion')
        cases,smokes=blueprint(args.study);resources=cpu_allocation(args.topology)
        declaration=dict(schema='pr158-session-c-framing-v1',study=args.study,topology=args.topology,
            inherited_measurement=dict(commit='d87c9117633b9a8caf272d63bcb3dc1c6cd21665',run_id=48774323348,
                             policy='new framing source and declared geometry; prior tracking/SmallVec results remain separate; no pooled estimators'),
            refs={key:REFS[key] for key in ('baseline',args.study)},
            latest_observed_pr_head_informational=LATEST_OBSERVED_PR_HEAD,profile=inherited.PROFILE,
            latest_observed_pr_head_observed_at='2026-12-11 11:30:02 UTC',
            cases=cases,smokes=smokes,resources=resources,aa_first_roles=AA_FIRST,ab_first_roles=AB_FIRST,
            timed_ms=TIMED_MS,min_batches_per_client=1000,loop_time_budget_ms=LOOP_BUDGET_MS,max_wal_mib=MAX_WAL_MIB,
            loop_budget_note='12 seconds is checked between batches, not a hard wall deadline; a blocking batch can exceed it',
            aa_bounds=AA_BOUNDS,minimum_timed_seconds=TIMED_MS/1000*len(cases)*2*(len(AA_FIRST)+len(AB_FIRST)),
            sample_failure_policy='diagnostic; no implicit workload/duration reduction',
            aa_bounds_failure_policy='AB remains scheduled; affected cases invalid for positive claims; job non-green',
            absolute_source_path=str(args.output/'worktrees/source'),no_cross_job_pooling=True,
            clock_preparation_observation=CLOCK_PREPARATION_OBSERVATION,
            unit_oracle=dict(common_commit='c9b32086124474ee09d6bef354cb697ca807c9c9',
                production_commit='63b30d939eba0785aacdc25cd98dbc58a2dced35',
                extracted_tests='four shared framing tests already executed 4/4 in each extracted source; not rerun as mechanism evidence',
                product_ci_scope='complete product unit correctness is a separate exact-source CI gate'),
            repeated_key_contract=dict(max_width=512,keys=64,distinct_keys_at_most=64,
                work_index='(start + j + offset) % n',one_mget_one_command=True,
                change='only preparation guards; no new mode, mapping, timed body or response-check algorithm',
                driver_sha256=FROZEN_DRIVER_SHA,original_driver_sha256='e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75'),
            budget_seconds=args.budget_seconds,declared_at=now())
        save(args.output/'declaration.json',declaration)
        harness=freeze_harness(args.output)
        if args.plan_only:
            save(args.output/'result.json',{**initial,'status':'planned_only','finished':now()})
            return 0
        study=Study(args,args.output,harness,cases,smokes,resources);study.checkpoint()
        return 0 if study.execute() else 1
    except BaseException as error:
        report=study.report if study else initial
        report.update(status='unsupported_topology' if isinstance(error,UnsupportedTopology) else 'failed',
            failure=dict(type=type(error).__name__,message=str(error),traceback=traceback.format_exc()),finished=now())
        save(args.output/'result.json',report);return 1
    finally:
        if study:
            study.report.update(finished=now(),host_finish=host());study.checkpoint()


if __name__=='__main__':
    def interrupted(signum,_frame):raise InterruptedError(f'CI study interrupted by signal {signum}')
    signal.signal(signal.SIGTERM,interrupted);signal.signal(signal.SIGINT,interrupted)
    raise SystemExit(main())

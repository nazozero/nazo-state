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
from plans import REFS,AA_FIRST,AB_FIRST,AA_BOUNDS,blueprint,cpu_allocation,UnsupportedTopology,TIMED_MS,LOOP_BUDGET_MS,MAX_WAL_MIB,require_execution_ready
import actual_compile
import cross_profile
import elf_evidence
import artifact_inventory

inherited.REFS=REFS
require,now,sha,save,receipt,host,progress=(inherited.require,inherited.now,inherited.sha,
    inherited.save,inherited.receipt,inherited.host,inherited.progress)
CLOCK_PREPARATION_OBSERVATION='2026-12-11 16:26:46 UTC'
FROZEN_DRIVER_SHA='ff84b051efb0b27bddedd60d92c0915211737beac84b61bb4f2b03c332efff0f'
WORKFLOW='.github/workflows/session-c-resp3-tcp-restored.yml'
REGISTRY='docs/convergence/source-manifest.json'
SCOPE='research/pr158-session-c-resp3-spans-restored-20261211/'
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
    require(files['runtime/driver.rs']['sha256']==FROZEN_DRIVER_SHA,'frozen request-preparation-only Rust driver changed')
    require(files['runtime/session-b-build-reviewed-v1.py']['sha256']==
        '96e160b744f50b5faf995cae34afe75e3268f50ae1be140323b8389b8670301c','B-v1 plus verbose-only builder changed')
    require(files['correctness/framing_wire_cases.py']['sha256']=='dfecc1e1a7c809a5460c1b5a6a2e47d99508e38cd1d263759624920fe337d9f0', 'normal framing oracle changed')
    require(files['correctness/resp3_request_cases.py']['sha256']=='f4810b894418b99f5c39bcd04bdbc8ce8db0f05aa1194cfe87c2a1492a3d3b16', 'new 72-case oracle changed')
    require(files['cross-oracle/cross_source_tests.rs']['sha256']=='7c647700938d455afe86c29ad6e0771c0528bb86ec9c1a92755efa716ae727b9','complete cross-source oracle changed')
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
            preparation_clock_observation=CLOCK_PREPARATION_OBSERVATION,
            aa_failure_policy='complete all declared AB pairs, mark affected cases diagnostic and finish non-green; never subtract AA drift')

    def research_identity(self):
        repo=self.args.repo
        clean,_=self.commands.text('research-clean',['git','status','--porcelain=v1','--untracked-files=all'],repo)
        require(not clean,'publication source must be clean')
        head,_=self.commands.text('research-head',['git','rev-parse','HEAD'],repo)
        tree,_=self.commands.text('research-tree',['git','rev-parse','HEAD^{tree}'],repo)
        directory=self.output/'publication';directory.mkdir()
        base_log,_=self.commands.run('research-base-registry',
            ['git','show',REFS['spans']['commit']+':'+REGISTRY],repo,30)
        base=json.loads((base_log/'stdout').read_text())
        current=json.loads((repo/REGISTRY).read_text())
        require({k:v for k,v in current.items() if k!='files'}=={k:v for k,v in base.items() if k!='files'},
                'publication changed existing source registry metadata')
        require(all(current['files'].get(k)==v for k,v in base['files'].items()),
                'publication changed an existing product/source registry entry')
        listed,_=self.commands.run('research-all-inputs',
            ['git','ls-files','-z','--cached','--others','--exclude-standard'],repo,30)
        tracked={}
        for raw in (listed/'stdout').read_bytes().split(b'\0'):
            if not raw:continue
            relative=os.fsdecode(raw);path=repo/relative
            require(path.is_file() and not path.is_symlink(),'unexpected research input '+relative)
            tracked[relative]=dict(sha256=sha(path),bytes=path.stat().st_size)
        require(set(current['files'])==set(tracked)-{REGISTRY},'publication registry does not enumerate every input')
        require(all(current['files'][k]==v for k,v in tracked.items() if k!=REGISTRY),
                'publication registry bytes/hash mismatch')
        extras=set(current['files'])-set(base['files'])
        require(extras and WORKFLOW in extras and all(path.startswith(SCOPE) or path==WORKFLOW for path in extras),
                'publication contains undeclared files outside dedicated research/workflow scope')
        changed,_=self.commands.text('research-product-delta',
            ['git','diff','--name-only',REFS['spans']['commit'],head],repo)
        require(set(changed.splitlines())==extras|{REGISTRY},'publication changes exceed exact registry plus research additions')
        require({SCOPE+relative for relative in json.loads((self.output/'harness-manifest.json').read_text())}
                ==extras-{WORKFLOW},'frozen harness does not contain every published study source')
        for name,source in [('workflow.yml',repo/WORKFLOW),('current-source-manifest.json',repo/REGISTRY),
                            ('base-source-manifest.json',base_log/'stdout')]:
            shutil.copyfile(source,directory/name)
        value=dict(complete=True,head=head,tree=tree,base=REFS['spans'],
            registry_exception=REGISTRY,unchanged_base_entries=len(base['files']),
            exact_extra_paths=sorted(extras),tracked_files=tracked,
            workflow=dict(source_path=WORKFLOW,copy=receipt(directory/'workflow.yml')),
            current_registry=receipt(directory/'current-source-manifest.json'),
            base_registry=receipt(directory/'base-source-manifest.json'))
        save(directory/'before.json',value)
        self.report['publication_source']=receipt(directory/'before.json')
        self.checkpoint()

    def research_identity_after(self):
        before=json.loads((self.output/'publication/before.json').read_text())
        observed={name:dict(sha256=sha(self.args.repo/name),bytes=(self.args.repo/name).stat().st_size)
                  for name in before['tracked_files']}
        clean,_=self.commands.text('research-clean-after',['git','status','--porcelain=v1','--untracked-files=all'],self.args.repo)
        require(not clean and observed==before['tracked_files'],'published harness/source changed during study')
        save(self.output/'publication/after.json',dict(complete=True,tracked_files=observed,
            before=receipt(self.output/'publication/before.json'),finished=now()))
        self.report['publication_source_after']=receipt(self.output/'publication/after.json')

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
        actual_compile.verify(directory,directory/'actual-compiler.json',self.rustc)
        cargo_sources={}
        for relative in before['tracked_files']:
            if relative=='Cargo.lock' or Path(relative).name=='Cargo.toml':
                copied=directory/'product-source'/relative
                copied.parent.mkdir(parents=True,exist_ok=True)
                shutil.copyfile(source/relative,copied)
                require(sha(copied)==before['tracked_files'][relative]['sha256'],'Cargo source copy changed')
                cargo_sources[relative]=receipt(copied)
        after=self.source(name,source,'after')
        require(before['tracked_files']==after['tracked_files'],'source changed during build')
        save(directory/'source-before.json',before);save(directory/'source-after.json',after)
        save(directory/'freeze.json',dict(complete=True,sources_unchanged=True,ref=REFS[name],
            source_path=str(source),manifest=receipt(directory/'manifest.json'),immutable_artifacts=records,
            validated_contract=contract,verification=verification,builder=receipt(self.builder),
            actual_compiler=receipt(directory/'actual-compiler.json'),
            complete_cargo_source_bodies=cargo_sources,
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
        role='baseline-service' if name=='baseline' else 'candidate-service'
        self.report.setdefault('executed_elf_stages',[]).append(receipt(elf_evidence.archive(
            self.output/'executed-elf',{role:manifest['server']})))
        self.checkpoint()
        return receipt(directory/'manifest.json')

    def wire(self):
        runtime=self.harness/'runtime'
        self.commands.run('wire-attachment',[sys.executable,runtime/'build_wire.py','--profile','o3-off-128',
            '--rustc',self.rustc,'--output',self.output/'wire-build'],self.output,180,env=self.env,recorded_env=self.overrides)
        self.wire_manifest=self.output/'wire-build/wire-manifest.json'
        attachment=json.loads(self.wire_manifest.read_text())
        self.report.setdefault('executed_elf_stages',[]).append(receipt(elf_evidence.archive(
            self.output/'executed-elf',{'common-wire':attachment['binary']})))
        self.checkpoint()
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
        target=self.output/'correctness'/f'{name}-resp3_request_cases'
        log,_=self.commands.run(f'correctness-{name}-resp3_request_cases',
            [sys.executable,self.harness/'correctness/resp3_request_cases.py',
             '--binary',manifest['server']['path'],'--output',target,'--timeout-seconds','180'],self.output,210)
        observed=json.loads((target/'report.json').read_text())
        require(observed['complete'] and observed['counts']==dict(passed=72,failed=0,running=0,expected=72)
                and observed['expectation_counts']==dict(positive=60,negative_protocol=12)
                and observed['commands']==386 and observed['exchanges']==204
                and observed['durable_reopens']==4 and not observed.get('cleanup_errors'),
                'complete 72-case RESP3/RESP2 negotiation and durable state gate failed')
        self.report['stages'].append(dict(name=f'{name}-resp3_request_cases.py',kind='correctness',complete=True,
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
        self.research_identity()
        fixture_prerequisite(self.output)
        self.toolchain()
        cargo_home=self.output/'private-cargo-home';cargo_home.mkdir()
        self.overrides.update(CARGO=self.cargo,CARGO_HOME=str(cargo_home))
        self.env.update(self.overrides)
        self.report['build_environment']['overrides']=self.overrides
        self.checkpoint()
        baseline=self.build('baseline')
        cross_profile.capture_parent(self,self.output/'worktrees/source')
        self.wire()
        self.correctness('baseline',baseline)
        self.panel('baseline-smoke',{'baseline_a':baseline,'baseline_b':baseline},self.smokes,'smoke',['A'])
        candidate=self.build(self.args.study)
        cross=cross_profile.run(self,candidate,REFS['spans'])
        self.report['cross_module_gate']=receipt(cross)
        self.correctness('candidate',candidate)
        self.panel('candidate-smoke',{'candidate_a':candidate,'candidate_b':candidate},self.smokes,'smoke',['A'])
        self.report['executed_elf_before']=receipt(elf_evidence.require_complete(self.output/'executed-elf'))
        self.checkpoint()
        aa=self.panel('all-cases-aa',{'baseline_a':baseline,'baseline_b':baseline},self.cases,'aa',AA_FIRST)
        ab=self.panel('all-cases-ab',{'baseline':baseline,'candidate':candidate},self.cases,'ab',AB_FIRST,aa)
        self.report['executed_elf_after']=receipt(elf_evidence.verify_after(self.output/'executed-elf'))
        self.research_identity_after()
        summary=json.loads(ab.read_text())
        self.report.update(status='completed_valid_pairs' if summary['passed'] else 'completed_diagnostic_aa',
            paired_summary=receipt(ab),all_cases_aa=receipt(aa),performance_improvement_claim=False)
        return summary['passed']


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--study',choices=['spans'],required=True)
    parser.add_argument('--topology',choices=['isolated'],required=True)
    parser.add_argument('--repo',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--remote',default='origin')
    parser.add_argument('--cargo');parser.add_argument('--rustc')
    parser.add_argument('--budget-seconds',type=int,default=4800)
    parser.add_argument('--build-timeout','--build-budget-seconds',dest='build_timeout',type=int,default=1500)
    parser.add_argument('--panel-timeout','--panel-budget-seconds',dest='panel_timeout',type=int,default=1800)
    parser.add_argument('--plan-only',action='store_true')
    args=parser.parse_args();args.started_monotonic=time.monotonic()
    if not args.plan_only:require_execution_ready()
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
            raise UnsupportedTopology('restored RESP3 declares isolated topology only; no unplanned topology expansion')
        cases,smokes=blueprint(args.study);resources=cpu_allocation(args.topology)
        declaration=dict(schema='pr158-session-c-resp3-restored-v1',study=args.study,topology=args.topology,
            inherited_measurement=dict(commit='a8e41ae905b75113876976094acdb09fd9d3d646',run_id=48791883188,
                policy='new reconstructed preparation; old missing unpublished RESP3 bytes not claimed; no pooled historical estimates'),
            refs={key:REFS[key] for key in ('baseline',args.study)},profile=inherited.PROFILE,
            cases=cases,smokes=smokes,resources=resources,aa_first_roles=AA_FIRST,ab_first_roles=AB_FIRST,
            timed_ms=TIMED_MS,min_batches_per_client=1000,loop_time_budget_ms=LOOP_BUDGET_MS,max_wal_mib=MAX_WAL_MIB,
            write_wal_mib=4096,sync_wal_mib=512,measured_windows=624,functional_windows=12,
            loop_budget_note='12 seconds is checked between batches, not a hard wall deadline; a blocking batch can exceed it',
            aa_bounds=AA_BOUNDS,minimum_timed_seconds=TIMED_MS/1000*len(cases)*2*(len(AA_FIRST)+len(AB_FIRST)),
            sample_failure_policy='unusable; no retry, trimming, duration/workload reduction or hidden replacement',
            aa_bounds_failure_policy='AB remains scheduled; affected cases invalid for positive claims; job non-green',
            absolute_source_path=str(args.output/'worktrees/source'),no_cross_job_pooling=True,
            clock_preparation_observation=CLOCK_PREPARATION_OBSERVATION,
            external_prerequisites=dict(product_commit=REFS['spans']['commit'],product_ci=48815056296,
                product_ci_status='success observed and archived by root',mechanism_source_prefix='f736bcfc',
                mechanism_scope='separate complete O0 core/module and O3 allocation probe; does not substitute this O3 module/service gate'),
            full_service_gates=dict(each_of_two_service_elfs=[101,45,72],
                new_cases=dict(positive=60,resp2_rejection=12,attempted_commands=386,exchanges=204,durable_reopens=4),
                retained_old_framing_helper='Wire/Server foundation only; old standalone framing36 is not rerun'),
            module_oracle=dict(test_count=26,scope='one complete parent/candidate module binary, same-run candidate O3 core',
                source_copy='complete actual 3207 parent, selected bd9 codec and common modules',allocation_probe_rerun=False),
            actual_compiler_gate='raw -vv rustc and Cargo JSON must agree on core/lib/bin features, source, O3, explicit LTO off, CGU128',
            executed_elf_body_policy=dict(roles=list(elf_evidence.ROLES),maximum_bytes=elf_evidence.MAX_ARCHIVE_BYTES,
                real_free_reserve_bytes=elf_evidence.FREE_RESERVE_BYTES,hash_before_after=True,insufficient_space='unusable; no hash-only fallback'),
            request_budget='preflight pure shape/geometry bound before allocation; aggregate <=256MiB, TCP4 per-client quarter',
            repeated_key_contract=dict(max_width=512,keys=64,distinct_keys_at_most=64,
                work_index='(start + j + offset) % n',one_mget_one_command=True,
                capacity_controls=['attribute-mget-n63-p1','combo-mget-n511-p1'],
                driver_sha256=FROZEN_DRIVER_SHA,
                unchanged_functions=['measure','tcp','batches','check','resident','tracking_control','hello3_response']),
            budget_seconds=args.budget_seconds,build_budget_seconds=args.build_timeout,
            panel_budget_seconds=args.panel_timeout,declared_at=now())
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
            if (args.output/'executed-elf/archive.json').exists() and not (args.output/'executed-elf/after.json').exists():
                try:
                    study.report['executed_elf_after']=receipt(elf_evidence.verify_after(args.output/'executed-elf'))
                except BaseException as error:
                    study.report['elf_preservation_failure']=dict(type=type(error).__name__,message=str(error))
            study.report.update(finished=now(),host_finish=host());study.checkpoint()
        artifact_inventory.write(args.output)


if __name__=='__main__':
    def interrupted(signum,_frame):raise InterruptedError(f'CI study interrupted by signal {signum}')
    signal.signal(signal.SIGTERM,interrupted);signal.signal(signal.SIGINT,interrupted)
    raise SystemExit(main())

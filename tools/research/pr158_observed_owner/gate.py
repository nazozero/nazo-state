#!/usr/bin/env python3
"""Manual, exact-source correctness gate. No workload runs without --execute.

The frozen file selects Cargo's ordinary test profile by default. A frozen
release profile uses the checked-in profile without overrides. Neither profile is a performance observation.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import signal
import subprocess
import sys
import time
import tomllib
import traceback

BASE = '5e8c32034265a12b35a156f99495fdf901088594'  # migration provenance; execution uses the frozen file
ORIGINAL_ORACLE = 'fb8046c03bbccb39534c0b599b6ba636a10496c2'  # provenance, never fetched
ORIGINAL_ASSERTIONS = {'crates/nazo-state-server/src/diagnostics/owner_tests.rs': {'bytes': 9020, 'sha256': '1b01f9843cb822c1183d86b4a8937d63bc36fb4b16323ad03e6065ae57d011ff'}, 'crates/nazo-state-server/tests/diagnostics_families.rs': {'bytes': 10674, 'sha256': 'ba620963ff754c3ef4c7ab693176b1ae7ad6d5b7d90eb133e51d2c5605b10261'}}
# Run 48812144945 compiled zero tests in both arms: the shared unit-returning
# encoder omitted one semicolon after a bool-valued match. Permit exactly that
# common type correction; the entire original assertion file remains hashed.
ORIGINAL_ENCODER = b'''fn encode(out: &mut Vec<u8>, reply: ReadReply<'_>) {
    match reply {
        ReadReply::Value { bytes, .. } => resp::bulk(out, bytes),
        ReadReply::Array(_) => panic!("GET must use its scalar reply callback"),
    }
}'''
CORRECTED_ENCODER = ORIGINAL_ENCODER.replace(b'\n    }\n}', b'\n    };\n}')
CAPABILITIES = {'lua','replication','cluster','sentinel','vector','timeseries','probabilistic','json','search'}
ORACLES = [
    'crates/nazo-state-server/src/diagnostics/owner_tests.rs',
    'crates/nazo-state-server/tests/diagnostics_families.rs',
    'crates/nazo-state-server/src/diagnostics/owner_error_tests.rs',
]
COMMON = [
    'diagnostics::owner_tests::a_direct_owner_survives_nested_children_and_callback_unwind',
    'diagnostics::owner_tests::a_direct_owner_retains_nil_prefix_quit_and_early_error_completion',
    'diagnostics::owner_tests::an_inactive_duplicate_cannot_finish_or_clear_the_real_owner',
    'diagnostics::owner_error_tests::backend_io_error_restores_local_scopes_before_the_outer_owner_is_dropped',
    'client::monitor::tests::monitor_observes_nested_commands_and_leaves_on_reset',
    'embedded::session_tests::exec_controls_change_connection_state_before_the_next_child',
    'embedded::patch_tests::list_script_and_exec_commit_bounded_redo_without_losing_later_changes',
]
EFFECTS = ['replication::effects::tests::'+name for name in [
    'root_metadata_panic_restores_the_inactive_effect_context',
    'nested_metadata_panic_preserves_accepted_outer_effects',
    'inactive_nested_effect_scopes_preserve_outer_collection_without_metadata_or_tls',
    'active_effect_scopes_restore_context_before_publication_and_after_all_exits',
]]
INTEGRATION = {
    'diagnostics_families': [
        'family_counters_survive_unknown_subcommands_and_parent_arity_errors',
        'top_level_counters_use_registered_names_and_case_insensitive_lookup',
        'admitted_identity_preserves_children_errors_rename_and_database_controls',
    ],
    'client_tracking': [
        'embedded_tracking_replays_atomic_order_and_observes_native_host_writes',
        'journaled_tracking_obeys_publication_and_is_not_recovered_as_client_state',
    ],
}
HERE = Path(__file__).resolve().parent


def dump(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True)+'\n')


def sha(data):
    return hashlib.sha256(data).hexdigest()


def file_sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def git(repo, *args):
    return subprocess.check_output(['git', *args], cwd=repo)


def full_sha(value):
    if not re.fullmatch('[0-9a-f]{40}', value):
        raise ValueError('a complete lowercase 40-character commit SHA is required')
    return value


def original_assertion_bytes(path, content):
    if path.endswith('/diagnostics/owner_tests.rs'):
        if content.count(CORRECTED_ENCODER) != 1:
            raise ValueError('the exact common encoder type correction is absent')
        content = content.replace(CORRECTED_ENCODER, ORIGINAL_ENCODER, 1)
    expected = ORIGINAL_ASSERTIONS[path]
    if len(content) != expected['bytes'] or sha(content) != expected['sha256']:
        raise ValueError('the original assertion bytes changed: '+path)
    return content


def closure(table, seeds):
    result=set(seeds);todo=list(seeds)
    while todo:
        for edge in table[todo.pop()]:
            if edge in table and edge not in result:
                result.add(edge);todo.append(edge)
    return result


def features(core, service, configuration):
    sf,cf=service['features'],core['features']
    if set(sf['default'])!=CAPABILITIES:
        raise ValueError('the current nine-capability default changed; review a new plan')
    requested={'full':['default'],'no-lua':sorted(CAPABILITIES-{'lua'}),'minimal':[]}[configuration]
    public=closure(sf,requested)
    dependency=service['dependencies']['nazo-state']
    native=set(dependency.get('features',[]))
    if dependency.get('default-features',True):native.add('default')
    for feature in public:
        for edge in sf[feature]:
            if edge.startswith('nazo-state/'):
                native.add(edge.split('/',1)[1])
    return {'server':sorted(public),'core':sorted(closure(cf,native)),
            'arguments':[] if configuration=='full' else ['--no-default-features']+(['--features',','.join(requested)] if requested else [])}


def frozen_shape(frozen):
    if frozen.get('schema')!='pr158-observed-owner-pair-v1' or frozen.get('status')!='ready':
        raise ValueError('the published pair has not been frozen as ready')
    if frozen.get('profile') not in ('test','release'):
        raise ValueError('an explicit common correctness profile is required')
    for role in ('base','parent','candidate'):
        full_sha(frozen[role]['sha']);full_sha(frozen[role]['tree'])
    return frozen


def prepare(repo, frozen, configuration):
    frozen_shape(frozen)
    base=frozen['base']['sha'];parent=frozen['parent']['sha'];candidate=frozen['candidate']['sha'];profile=frozen['profile']
    for value in (base,parent,candidate):
        full_sha(value)
        if git(repo,'cat-file','-t',value).decode().strip()!='commit':
            raise ValueError('each source identity must be a commit')
    if parent==candidate:raise ValueError('parent and candidate must be distinct commits')
    if git(repo,'rev-parse',parent+'^').decode().strip()!=base:
        raise ValueError('common-test parent must directly follow the frozen integrated base')
    if git(repo,'rev-parse',candidate+'^').decode().strip()!=parent:
        raise ValueError('candidate must directly follow the new common-test parent')
    for role in ('base','parent','candidate'):
        if git(repo,'rev-parse',frozen[role]['sha']+'^{tree}').decode().strip()!=frozen[role]['tree']:
            raise ValueError('published commit has the wrong frozen tree: '+role)
    identities={};source={}
    for role,revision in [('parent',parent),('candidate',candidate)]:
        identity={}
        for path in ORACLES:
            content=git(repo,'show',revision+':'+path)
            identity[path]={'sha256':sha(content),'bytes':len(content),'blob':git(repo,'rev-parse',revision+':'+path).decode().strip()}
        identities[role]=identity
        core=tomllib.loads(git(repo,'show',revision+':Cargo.toml').decode())
        service=tomllib.loads(git(repo,'show',revision+':crates/nazo-state-server/Cargo.toml').decode())
        if core.get('profile',{}).get('release')!={'debug':1,'lto':'thin','codegen-units':1}:
            raise ValueError('checked-in release profile changed')
        if core.get('profile',{}).get('test',{}):
            raise ValueError('ordinary test profile acquired overrides')
        source[role]={'sha':revision,'tree':git(repo,'rev-parse',revision+'^{tree}').decode().strip(),
                      'features':features(core,service,configuration),'lock_sha256':sha(git(repo,'show',revision+':Cargo.lock')),
                      'release_profile':core['profile']['release']}
    if identities['parent']!=identities['candidate']:
        raise ValueError('parent/candidate common assertion files differ')
    for path in ORACLES[:2]:
        original_assertion_bytes(path, git(repo,'show',parent+':'+path))
    for name in ('gate.py','test_gate.py','README.md'):
        path='tools/research/pr158_observed_owner/'+name
        if git(repo,'show',parent+':'+path)!=git(repo,'show',candidate+':'+path):
            raise ValueError('the gate contract differs between arms')
    roster={'nazo_state_server':COMMON+(EFFECTS if 'replication' in source['parent']['features']['server'] else []),**INTEGRATION}
    return {'schema':'pr158-observed-owner-gate-v1','base':base,'sources':source,'frozen_pair':frozen,
            'configuration':configuration,'profile':profile,'oracle_files':identities['parent'],
            'gate_sha256':sha(git(repo,'show',parent+':tools/research/pr158_observed_owner/gate.py')),
            'required_tests':roster,'required_test_count':sum(map(len,roster.values())),
            'excluded_by_capability':[] if configuration!='minimal' else EFFECTS,
            'runtime_passed':False,'performance_accepted':False,
            'meaning':'Ordinary test profile or explicit checked-in release correctness only; never a performance observation.'}


def test_passed(output, name):
    if not re.search(r'(?m)^running 1 test\s*$',output):return False
    if not re.search(r'(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored;',output):return False
    return re.search(r'(?m)^test '+re.escape(name)+r' \.\.\. (?:.*\n)*?ok\s*$',output) is not None or ('test '+name+' ... ok') in output


def compiler_flags(line):
    words=shlex.split(line.split('Running `',1)[1].rstrip('`'));result={}
    for i,word in enumerate(words):
        if word=='-C':
            key,_,value=words[i+1].partition('=');result[key]=value or True
    return words,result


def verify_artifacts(messages, plan, role):
    artifacts=[m for m in messages if m.get('reason')=='compiler-artifact']
    if not any(m.get('reason')=='build-finished' and m.get('success') for m in messages):
        raise RuntimeError('Cargo did not report successful completion')
    expected=plan['sources'][role]['features'];seen=set();executables={}
    profile={'opt_level':'3','debuginfo':1,'debug_assertions':False,'overflow_checks':False} if plan['profile']=='release' else {'opt_level':'0','debuginfo':2,'debug_assertions':True,'overflow_checks':True}
    for artifact in artifacts:
        name=artifact['target']['name']
        if name in ('nazo_state','nazo_state_server'):
            which='core' if name=='nazo_state' else 'server';seen.add(which)
            if sorted(artifact['features'])!=expected[which]:raise RuntimeError('actual '+which+' feature graph differs')
            if any(artifact['profile'].get(k)!=v for k,v in profile.items()):raise RuntimeError('actual first-party profile differs')
            if artifact['fresh']:raise RuntimeError('fresh target must compile first-party artifacts')
        if artifact.get('executable') and artifact['profile'].get('test') and name in plan['required_tests']:
            if sorted(artifact['features'])!=expected['server']:
                raise RuntimeError('actual test binary feature graph differs: '+name)
            if any(artifact['profile'].get(k)!=v for k,v in profile.items()):
                raise RuntimeError('actual test binary profile differs: '+name)
            if name in executables:raise RuntimeError('duplicate test binary identity: '+name)
            executables[name]=artifact['executable']
    if seen!={'core','server'} or set(executables)!=set(plan['required_tests']):
        raise RuntimeError('missing actual core/service graph or required test binary')
    lua=[a for a in artifacts if a['target']['name'].startswith(('lua_','nazo_lua_')) or a['target']['name']=='omnilua']
    if (plan['configuration']=='full')!=bool(lua):raise RuntimeError('actual Lua dependency presence differs')
    return artifacts,executables


class Gate:
    def __init__(self,args,plan):
        self.args=args;self.plan=plan;self.output=args.output.resolve();self.work=args.work.resolve()
        paths=[args.repo.resolve(),self.output,self.work]
        if any(a==b or a in b.parents or b in a.parents for i,a in enumerate(paths) for b in paths[i+1:]):
            raise ValueError('repository, output and disposable work directories must be disjoint')
        self.output.mkdir(parents=True,exist_ok=False);self.work.mkdir(parents=True,exist_ok=False)
        self.source=self.work/'source';self.target=self.work/'target';self.started=time.monotonic();self.counter=0
        self.state={'status':'prepared-not-executed','runtime_passed':False,'performance_accepted':False,'completed_tests':[]}
        self.env=os.environ.copy();removed=[]
        for key in list(self.env):
            if key.startswith(('CARGO_PROFILE_','NAZO_')) or 'RUSTFLAGS' in key or key in ('RUSTC','RUSTDOC','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','RUSTC_BOOTSTRAP','CARGO_BUILD_TARGET','CARGO_BUILD_RUSTC','CARGO_BUILD_RUSTC_WRAPPER','CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER'):
                removed.append(key);self.env.pop(key)
        self.env.update(RUSTUP_TOOLCHAIN='1.100.0',CARGO_TARGET_DIR=str(self.target),CARGO_INCREMENTAL='0',CARGO_BUILD_JOBS='2',CARGO_TERM_COLOR='never',RUSTFLAGS='',CARGO_ENCODED_RUSTFLAGS='',RUSTC_WRAPPER='',RUSTC_WORKSPACE_WRAPPER='',RUST_BACKTRACE='1')
        self.receipt_env={k:self.env[k] for k in ('RUSTUP_TOOLCHAIN','CARGO_TARGET_DIR','CARGO_INCREMENTAL','CARGO_BUILD_JOBS','CARGO_TERM_COLOR','RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','RUST_BACKTRACE')}
        self.receipt_env['removed_inherited_keys']=sorted(removed)
        dump(self.output/'plan.json',plan)

    def command(self,label,argv,cwd=None,timeout=None):
        self.counter+=1;path=self.output/'commands'/f'{self.counter:03}-{label}';path.parent.mkdir(exist_ok=True)
        record={'argv':argv,'cwd':str(cwd or self.source),'environment':self.receipt_env,'status':'starting'}
        dump(path.with_suffix('.json'),record);child=None
        try:
            remaining=self.args.deadline_seconds-(time.monotonic()-self.started)
            if remaining<=0:raise TimeoutError('global correctness deadline exhausted')
            with path.with_suffix('.stdout').open('wb') as out,path.with_suffix('.stderr').open('wb') as err:
                child=subprocess.Popen(argv,cwd=cwd or self.source,env=self.env,stdout=out,stderr=err,start_new_session=True)
                code=child.wait(timeout=min(remaining,timeout or remaining))
            record['exit']=code
            if code:raise RuntimeError(label+' failed with exit '+str(code))
            record['status']='completed'
        finally:
            if child is not None:
                if child.poll() is None or child.returncode:
                    try:os.killpg(child.pid,signal.SIGKILL)
                    except ProcessLookupError:pass
                    child.wait()
                record['exit']=child.returncode
            for suffix in ('stdout','stderr'):
                f=path.with_suffix('.'+suffix)
                if f.exists():record[suffix]={'bytes':f.stat().st_size,'sha256':file_sha(f)}
            dump(path.with_suffix('.json'),record)
        return path.with_suffix('.stdout')

    def execute(self):
        a=self.args;revision=self.plan['sources'][a.role]['sha']
        if os.environ.get('GITHUB_ACTIONS')!='true':
            raise RuntimeError('execution is restricted to the reviewed isolated CI runner; local preparation is read-only')
        if file_sha(__file__)!=self.plan['gate_sha256']:
            raise RuntimeError('executing gate bytes differ from the frozen common contract')
        self.state['status']='running';dump(self.output/'status.json',self.state)
        # Read-only repository inputs were checked before this disposable checkout.
        self.command('worktree',['git','worktree','add','--detach',str(self.source),revision],cwd=a.repo)
        if git(self.source,'status','--porcelain').strip():raise RuntimeError('dirty source checkout')
        self.command('source-manifest',[sys.executable,'tools/source_manifest.py','check'])
        rustc=self.command('rustc-version',['rustc','-Vv']).read_text()
        if not rustc.startswith('rustc 1.100.0 '):raise RuntimeError('Rust 1.100.0 required')
        self.command('cargo-version',['cargo','-V'])
        compiler=Path(self.command('compiler-path',['rustup','which','--toolchain','1.100.0','rustc']).read_text().strip()).resolve()
        with compiler.open('rb') as stream:
            if stream.read(4)!=b'\x7fELF':raise RuntimeError('expected actual Linux compiler ELF')
        if self.command('compiler-version',[str(compiler),'-Vv']).read_text()!=rustc:raise RuntimeError('compiler identity mismatch')
        self.env['RUSTC']=str(compiler);self.receipt_env['RUSTC']=str(compiler)
        dump(self.output/'compiler.json',{'path':str(compiler),'sha256':file_sha(compiler),'version':rustc})
        argv=['cargo','test','-p','nazo-state-server','--locked','--no-run','--verbose','--message-format=json-render-diagnostics','--jobs','2','--lib']
        for name in INTEGRATION:argv+=['--test',name]
        if self.plan['profile']=='release':argv+=['--release']
        argv+=self.plan['sources'][a.role]['features']['arguments']
        log=self.command('compile-tests',argv)
        messages=[json.loads(line) for line in log.read_text().splitlines() if line.startswith('{')]
        artifacts,executables=verify_artifacts(messages,self.plan,a.role)
        compiler_lines=[line for line in log.with_suffix('.stderr').read_text().splitlines() if 'Running `' in line and re.search(r'--crate-name (nazo_state|nazo_state_server) ',line)]
        if not compiler_lines:raise RuntimeError('actual first-party rustc commands absent')
        for line in compiler_lines:
            words,flags=compiler_flags(line)
            if str(compiler) not in words:raise RuntimeError('actual compiler differs')
            if self.plan['profile']=='release':
                if any(flags.get(k)!=v for k,v in {'opt-level':'3','debuginfo':'1','codegen-units':'1'}.items()):raise RuntimeError('actual default release flags differ')
                if '--test' in words and flags.get('lto')!='thin':raise RuntimeError('release test executable lacks ThinLTO')
            elif flags.get('opt-level','0')!='0' or flags.get('debuginfo')!='2':raise RuntimeError('actual ordinary test flags differ')
        dump(self.output/'features.json',{'expected':self.plan['sources'][a.role]['features'],'actual_artifacts':artifacts,'first_party_rustc':compiler_lines})
        binaries={name:{'path':path,'sha256':file_sha(path),'bytes':Path(path).stat().st_size} for name,path in executables.items()}
        dump(self.output/'binaries.json',binaries)
        for name,path in executables.items():
            listed=self.command('list-'+name,[path,'--list']).read_text()
            roster={line.removesuffix(': test') for line in listed.splitlines() if line.endswith(': test')}
            required=self.plan['required_tests'][name]
            if not set(required)<=roster:raise RuntimeError('missing required test(s): '+str(set(required)-roster))
            if name=='nazo_state_server' and self.plan['configuration']=='minimal' and set(EFFECTS)&roster:
                raise RuntimeError('replication effects tests unexpectedly present in minimal graph')
            for test in required:
                observed=self.command('test-'+str(len(self.state['completed_tests'])+1),[path,test,'--exact','--nocapture','--test-threads=1'],timeout=180)
                if not test_passed(observed.read_text(),test):raise RuntimeError('one exact test must actually pass: '+test)
                self.state['completed_tests'].append({'binary':name,'test':test,'stdout_sha256':file_sha(observed),'stderr_sha256':file_sha(observed.with_suffix('.stderr'))})
                dump(self.output/'status.json',self.state)
        for info in binaries.values():
            if file_sha(info['path'])!=info['sha256']:raise RuntimeError('test ELF changed')
        if git(self.source,'status','--porcelain').strip():raise RuntimeError('source changed while testing')
        if git(self.source,'rev-parse','HEAD').decode().strip()!=revision:raise RuntimeError('source commit changed')
        if len(self.state['completed_tests'])!=self.plan['required_test_count']:raise RuntimeError('actual test count differs')
        self.state.update(status='correctness-passed',runtime_passed=True)

    def finish(self):
        self.state['elapsed_seconds']=time.monotonic()-self.started
        dump(self.output/'status.json',self.state)
        dump(self.output/'files.json',{str(p.relative_to(self.output)):{'bytes':p.stat().st_size,'sha256':file_sha(p)} for p in sorted(self.output.rglob('*')) if p.is_file() and p.name!='files.json'})


def main():
    if len(sys.argv)>1 and sys.argv[1]=='ready':
        p=argparse.ArgumentParser();p.add_argument('action');p.add_argument('--frozen',required=True,type=Path);a=p.parse_args()
        frozen=json.loads(a.frozen.read_text());ready=frozen.get('status')=='ready'
        if ready:frozen_shape(frozen)
        if 'GITHUB_OUTPUT' in os.environ:
            with Path(os.environ['GITHUB_OUTPUT']).open('a') as output:output.write('ready='+str(ready).lower()+'\n')
        print(json.dumps({'status':'published-pair-ready' if ready else 'not-frozen-no-execution','ready':ready,'runtime_passed':False}))
        return 0
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repo',required=True,type=Path);p.add_argument('--frozen',required=True,type=Path)
    p.add_argument('--role',choices=['parent','candidate'],required=True);p.add_argument('--configuration',choices=['full','no-lua','minimal'],required=True)
    p.add_argument('--output',required=True,type=Path);p.add_argument('--work',required=True,type=Path)
    p.add_argument('--deadline-seconds',type=int,default=3300);p.add_argument('--execute',action='store_true')
    a=p.parse_args();plan=prepare(a.repo,json.loads(a.frozen.read_text()),a.configuration);gate=Gate(a,plan);code=0
    def stop(signum,frame):raise TimeoutError('signal '+str(signum))
    old={s:signal.signal(s,stop) for s in (signal.SIGTERM,signal.SIGINT,signal.SIGALRM)}
    signal.setitimer(signal.ITIMER_REAL,a.deadline_seconds)
    try:
        if a.execute:gate.execute()
    except BaseException as error:
        gate.state.update(status='failed-or-inconclusive',error=repr(error));(gate.output/'failure.txt').write_text(traceback.format_exc());code=1
    finally:
        signal.setitimer(signal.ITIMER_REAL,0)
        for s,h in old.items():signal.signal(s,h)
        gate.finish()
    print(json.dumps({'status':gate.state['status'],'runtime_passed':gate.state['runtime_passed'],'completed_tests':len(gate.state['completed_tests']),'required_tests':plan['required_test_count']}))
    return code

if __name__=='__main__':sys.exit(main())

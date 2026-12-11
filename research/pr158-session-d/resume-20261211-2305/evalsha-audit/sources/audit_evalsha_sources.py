#!/usr/bin/env python3
"""Read the immutable EVALSHA ZIP directly; audit source/build/public recovery.

This auditor never extracts a working tree, imports an archived program, runs a
product, recomputes performance pairs or claims to rehash absent machine code.
"""
import argparse
import ast
from collections import Counter
from datetime import datetime
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
from zipfile import ZipFile

RAW_SHA='35a4e1fdabf7a48f169003921672e3f3f0c03bbd49747e4d208b8ed0775fd413'
STUDY='cfff886bddb968a43f16c17a8ed3d1561f067fd5'
PARENT='c390072ffdecf14382b3b8bde7f8c5929cbe1e28'
CANDIDATE='2afc8ddad56f3693881347242249506f7ea93fef'
PREFIX='lua-evalsha-performance-evidence/'
FEATURES={'nazo-state-server':['default','probabilistic','sentinel','timeseries','vector'],
 'nazo-state':['fixed-clock','json','key-watch','persistence','probabilistic','search','timeseries','vector'],
 'omnilua':['coroutine','debug'],'lua-stdlib':['coroutine','debug']}
PROFILE={'CARGO_INCREMENTAL':'0','CARGO_PROFILE_RELEASE_OPT_LEVEL':'3','CARGO_PROFILE_RELEASE_LTO':'off',
 'CARGO_PROFILE_RELEASE_DEBUG':'0','CARGO_PROFILE_RELEASE_CODEGEN_UNITS':'128'}
SHA=lambda b:hashlib.sha256(b).hexdigest()


class Audit:
    def __init__(self):self.checks=0;self.errors=[]
    def check(self,value,message):
        self.checks+=1
        if not value:raise AssertionError(message)


def parse_resp(raw):
    f=io.BytesIO(raw)
    def one(depth=0):
        assert depth<=32,'RESP nesting limit'
        line=f.readline();assert line.endswith(b'\r\n'),'incomplete RESP line'
        tag,body=line[:1],line[1:-2]
        if tag==b':':return int(body)
        if tag in (b'+',b'-'):return ('simple' if tag==b'+' else 'error',body)
        if tag==b'_':assert not body;return None
        if tag in (b'$',b'=',b'!'):
            count=int(body)
            if tag==b'$' and count==-1:return None
            assert 0<=count<=16*1024*1024
            value=f.read(count);assert len(value)==count and f.read(2)==b'\r\n'
            if tag==b'!':return ('error',value)
            if tag==b'=':assert len(value)>=4 and value[3:4]==b':';return ('verbatim',value[:3],value[4:])
            return value
        if tag in (b'*',b'%'):
            count=int(body)
            if tag==b'*' and count==-1:return None
            assert 0<=count<=10000
            if tag==b'*':return [one(depth+1) for _ in range(count)]
            pairs=[(one(depth+1),one(depth+1)) for _ in range(count)]
            assert len(set(k for k,v in pairs))==count
            return dict(pairs)
        raise AssertionError('unsupported actual RESP type '+repr(tag))
    result=one();assert f.read()==b'','trailing RESP bytes';return result


def rust_flags(argv):
    values=[];cfg=[];externs={};name=None;out=None
    for i,arg in enumerate(argv):
        if arg=='-C':values.append(argv[i+1])
        elif arg.startswith('-C') and len(arg)>2:values.append(arg[2:])
        elif arg=='--cfg':cfg.append(argv[i+1])
        elif arg=='--extern':
            k,sep,v=argv[i+1].partition('=');externs[k]=v if sep else None
        elif arg=='--crate-name':name=argv[i+1]
        elif arg=='--out-dir':out=argv[i+1]
    code={}
    for v in values:
        k,sep,x=v.partition('=');code[k]=x if sep else None
    return {'codegen':code,'features':sorted(x[len('feature="'):-1] for x in cfg if x.startswith('feature="') and x.endswith('"')),
        'externs':externs,'crate_name':name,'out_dir':out}


def expected_phases(protocol):
    rec=protocol['recovery'];spec=protocol['sources']['evalsha_write_128']
    key=bytes.fromhex(rec['key_hex']);marker=bytes.fromhex(rec['marker_hex'])
    source=spec['source_utf8'].encode();digest=hashlib.sha1(source).hexdigest().encode()
    error=rec['error_source'].encode();error_digest=hashlib.sha1(error).hexdigest().encode()
    x=7
    for i in range(1,129):x=(x*33+i)%1000003
    assert x==spec['expected_checksum']==391243
    call=[b'EVALSHA',digest,b'1',key,b'7',marker]
    rows=[('initialize',[b'SET',key,b'0'],('simple',b'OK')),('load',[b'SCRIPT',b'LOAD',source],digest),
        ('cache-hit',[b'SCRIPT',b'EXISTS',digest],[1])]
    rows += [(f'ack-{n:02}',call,[x,n,marker]) for n in range(1,33)]
    rows += [('load-error',[b'SCRIPT',b'LOAD',error],error_digest),
        ('accepted-prefix-error',[b'EVALSHA',error_digest,b'1',key],('contains-error',b'pr158_evalsha_recovery_expected_error')),
        ('readonly-rejection',[b'EVALSHA_RO',digest,b'1',key,b'7',marker],('contains-error',b'Write commands are not allowed from read-only scripts.')),
        ('before-close-value',[b'GET',key],b'33')]
    return {'before':rows,'after':[
        ('reopened-value',[b'GET',key],b'33'),('cache-lost',[b'SCRIPT',b'EXISTS',digest,error_digest],[0,0]),
        ('noscript',call,('prefix-error',b'NOSCRIPT ')),('noscript-unchanged',[b'GET',key],b'33'),
        ('reload',[b'SCRIPT',b'LOAD',source],digest),('continued-ack',call,[x,34,marker]),('continued-value',[b'GET',key],b'34')],
        'final':[('second-reopened-value',[b'GET',key],b'34')]}


def audit(args):
    a=Audit();result={'schema':'pr158.evalsha-source-build-recovery-independent.v1','valid':False,'errors':[],
        'study_commit':STUDY,'product_parent':PARENT,'product_candidate':CANDIDATE,'workflow_run':48806421592}
    try:
        raw=args.zip.read_bytes();a.check(len(raw)==10909813 and SHA(raw)==RAW_SHA,'original ZIP bytes/hash differ')
        result['archive']={'bytes':len(raw),'sha256':SHA(raw),'path':str(args.zip)}
        provenance_raw=args.github_metadata.read_bytes();provenance=json.loads(provenance_raw)
        run=provenance['run'];artifacts=provenance['artifacts']
        a.check(run['id']==48806421592 and run['head_sha']==STUDY and run['status']=='completed' and run['conclusion']=='success'
            and run['run_attempt']==1 and run['path']=='.github/workflows/d-evalsha-performance.yml','GitHub run provenance differs')
        a.check(len(artifacts)==1 and artifacts[0]['id']==16535332636 and artifacts[0]['name']=='evalsha-performance-evidence'
            and artifacts[0]['size_in_bytes']==len(raw) and artifacts[0]['digest']=='sha256:'+SHA(raw)
            and artifacts[0]['workflow_run']['id']==run['id'] and artifacts[0]['workflow_run']['head_sha']==STUDY,'GitHub artifact digest/identity differs')
        result['provenance']={'github_metadata_sha256':SHA(provenance_raw),'run_id':run['id'],'run_attempt':run['run_attempt'],
            'artifact_id':artifacts[0]['id'],'GitHub_digest_equals_local_ZIP':True,'head_sha':run['head_sha'],
            'retrieved_at_utc':provenance['retrieved_at_utc'],'started_at':run['run_started_at'],'completed_metadata_at':run['updated_at']}
        z=ZipFile(io.BytesIO(raw));names=z.namelist();files={x.filename:x for x in z.infolist() if not x.is_dir()}
        a.check(len(names)==len(set(names)),'duplicate ZIP member')
        a.check(all(not PurePosixPath(x).is_absolute() and '..' not in PurePosixPath(x).parts for x in names),'unsafe member name')
        def read(rel):return z.read(PREFIX+rel)
        def js(rel):return json.loads(read(rel))
        manifest=js('manifest.json');protocol=js('common/evalsha_protocol.json')
        out_root=manifest['commands'][0]['stdout'].rsplit('/',1)[0]
        def relative(path):
            a.check(path.startswith(out_root+'/'),'receipt path outside evidence root')
            return path[len(out_root)+1:]
        def git(*argv):return subprocess.check_output(['git','-C',str(args.repository),*argv])
        a.check(manifest['status']=='complete' and manifest['parent_commit']==PARENT and manifest['candidate_commit']==CANDIDATE,'run identity/status differs')
        a.check(manifest['evalsha_protocol']==protocol,'manifest/protocol differ')
        a.check(manifest['rustc'].startswith('rustc 1.100.0 (0ef1bc386 2026-11-09)\n') and 'release: 1.100.0\n' in manifest['rustc']
            and manifest['cargo'].startswith('cargo 1.100.0 (3acc79c0c 2026-11-05)'),'actual recorded toolchain differs')
        a.check(all(manifest['environment'].get(k)==v for k,v in PROFILE.items()),'profile environment differs')
        inventory=js('evidence-sha256.json');missing=[];hashed=0
        for path,expected in inventory.items():
            if PREFIX+path not in files:missing.append(path);continue
            b=read(path);a.check(len(b)==expected['bytes'] and SHA(b)==expected['sha256'],'inventory byte/hash mismatch '+path);hashed+=1
        expected_missing={role+'/'+kind for role in ('parent','candidate') for kind in ('server','driver','startup','recovery')}
        a.check(set(missing)==expected_missing,'unexpected missing/added binary payload inventory')
        extras=sorted(set(files)-{PREFIX+p for p in inventory}- {PREFIX+'evidence-sha256.json'})
        a.check(set(extras)=={'lua-evalsha-workflow-controls/source-manifest.log','lua-evalsha-workflow-controls/evidence-controls.log'},'unexpected non-inventoried artifact members')
        workflow=git('show',STUDY+':.github/workflows/d-evalsha-performance.yml')
        excluded={line.strip().rsplit('/lua-evalsha-performance-evidence/',1)[1] for line in workflow.decode().splitlines()
            if line.strip().startswith('!') and '/lua-evalsha-performance-evidence/' in line}
        a.check(excluded==expected_missing,'frozen workflow executable exclusions differ')
        a.check(('git fetch --no-tags --depth=1 origin '+PARENT).encode() in workflow
            and ('git fetch --no-tags --depth=1 origin '+CANDIDATE).encode() in workflow,'frozen workflow product fetches differ')
        study_manifest=json.loads(git('show',STUDY+':docs/convergence/source-manifest.json'))
        source_control=z.read('lua-evalsha-workflow-controls/source-manifest.log')
        evidence_control=z.read('lua-evalsha-workflow-controls/evidence-controls.log')
        a.check(json.loads(source_control)=={'passed':True,'files':len(study_manifest['files']),'failures':[]},'actual workflow study source gate differs')
        a.check(re.search(rb'\nRan 24 tests in [0-9.]+s\n\nOK\n$',evidence_control) is not None,'actual workflow evidence controls did not pass')
        result['workflow_controls']={'workflow_sha256':SHA(workflow),'source_manifest_files':len(study_manifest['files']),
            'original_source_control_sha256':SHA(source_control),'original_evidence_control_sha256':SHA(evidence_control),'controls_passed':24}
        result['inventory']={'declared_files':len(inventory),'present_files_rehashed':hashed,'missing_exact':missing,
            'all_uploaded_inventory_members_match':True,'uncompressed_bytes':sum(x.file_size for x in files.values()),'ZIP_members':len(names),
            'ELF_bytes_uploaded':False,'limit':'Eight declared executable bodies were intentionally excluded by workflow. Runner hashes are receipts, not locally rehashed ELF evidence.'}
        product_diff=git('diff','--numstat',PARENT,CANDIDATE).decode().splitlines()
        a.check(product_diff==['8\t5\tcrates/nazo-state-server/src/script.rs','2\t2\tdocs/convergence/source-manifest.json'],'frozen product diff differs')
        a.check(read('candidate.diff')==git('diff','--binary',PARENT,CANDIDATE),'saved product patch differs from native Git')
        a.check(SHA(read('candidate.diff'))==manifest['candidate_diff_sha256'],'saved diff hash mismatch')
        study_remote=git('show',STUDY+':tools/redis_compat/lua_remote_ci.py')
        constants={n.targets[0].id:ast.literal_eval(n.value) for n in ast.parse(study_remote).body if isinstance(n,ast.Assign)
            and isinstance(n.targets[0],ast.Name) and n.targets[0].id in {'STARTUP_SOURCE','RUSTC_WRAPPER','RUNNER_ADAPTER'}}
        generated={'lua_startup_probe.rs':'STARTUP_SOURCE','rustc-wrapper.py':'RUSTC_WRAPPER','runner_adapter.py':'RUNNER_ADAPTER'}
        for name,expected_hash in manifest['common_files'].items():
            b=read('common/'+name);a.check(SHA(b)==expected_hash,'common file checksum differs '+name)
            if name in generated:expected=constants[generated[name]].encode()
            elif name.endswith('.rs'):expected=git('show',STUDY+':crates/nazo-state-server/examples/'+name)
            else:expected=git('show',STUDY+':tools/redis_compat/'+name)
            a.check(b==expected,'common file differs from frozen study source '+name)
        a.check(manifest['builder_sha256']==SHA(study_remote),'builder source identity differs')
        result['source']={'changed_numstat':product_diff,'common_files_compared_to_Git':len(manifest['common_files']),
            'generated_sources_compared_to_literal_frozen_builder':len(generated),'saved_patch_equal_to_Git':True,
            'all_product_payloads_downloaded_for_second_manifest_check':False}
        commands=manifest['commands'];by_name={x['name']:x for x in commands}
        a.check(len(by_name)==len(commands)==60,'command inventory differs')
        for item in commands:
            a.check(item['exit_code']==0 and not item.get('error') and not item.get('timed_out'),'recorded command failed '+item['name'])
            for stream in ('stdout','stderr'):
                a.check(SHA(read(relative(item[stream])))==item[stream+'_sha256'],'original command log checksum differs '+item['name']+'/'+stream)
            a.check(datetime.fromisoformat(item['finished'])>=datetime.fromisoformat(item['started']),'command clock order differs')
        result['commands']={'count':len(commands),'original_stdout_stderr_rehashed':2*len(commands),'all_recorded_exit_codes_zero':True}
        build_summary={};signatures={}
        for role,commit in [('parent',PARENT),('candidate',CANDIDATE)]:
            identity=js(role+'/identity.json');a.check(identity==manifest['builds'][role],'role identity/manifest mismatch')
            a.check(identity['commit']==commit and identity['tree']==git('rev-parse',commit+'^{tree}').decode().strip(),'role Git identity differs')
            a.check(identity['source_directory']==manifest['source_directory'] and identity['profile_environment']==PROFILE,'absolute build path/profile differs')
            a.check(identity['cargo_lock_sha256']==SHA(git('show',commit+':Cargo.lock')),'locked dependency identity differs')
            frozen_files=json.loads(git('show',commit+':docs/convergence/source-manifest.json'))['files']
            for phase in ('before','after'):
                checked=js(role+'/source-manifest-'+phase+'.stdout')
                a.check(checked=={'passed':True,'files':len(frozen_files),'failures':[]},'actual CI source-manifest gate differs')
            for path in ('Cargo.toml','Cargo.lock','crates/nazo-state-server/Cargo.toml','crates/nazo-state-server/src/script.rs','crates/nazo-state-server/tests/lua_runtime.rs'):
                b=git('show',commit+':'+path);a.check(SHA(b)==frozen_files[path]['sha256'] and len(b)==frozen_files[path]['bytes'],'frozen manifest/source mismatch '+path)
            rows=js(role+'/cargo-artifacts.json')
            raw_rows=[json.loads(line) for line in read(role+'/cargo-build.stdout').splitlines()]
            artifact_rows=[x for x in raw_rows if x.get('reason')=='compiler-artifact']
            a.check(rows==artifact_rows,'original Cargo output differs from artifact projection')
            a.check(raw_rows[-1].get('reason')=='build-finished' and raw_rows[-1].get('success') is True,'Cargo build-finished missing')
            cargo_cmd=by_name[role+'/cargo-build']['command']
            a.check('--locked' in cargo_cmd and '--release' in cargo_cmd and '--no-default-features' not in cargo_cmd
                and '--all-features' not in cargo_cmd and cargo_cmd[cargo_cmd.index('--features')+1]=='sentinel,vector,timeseries,probabilistic','actual Cargo flags differ')
            invocations=[json.loads(line) for line in read(role+'/rustc-invocations.jsonl').splitlines()]
            runtime={}
            for package,features in FEATURES.items():
                name=package.replace('-','_')
                matched=[row for row in rows if row['target']['name']==name and row['target']['kind']==['lib'] and not row['profile']['test'] and str(row['profile']['opt_level'])=='3']
                a.check(len(matched)==1,'runtime artifact ambiguous '+package);row=matched[0]
                a.check(sorted(row['features'])==features and row['profile']['debuginfo']==0 and row['profile']['debug_assertions'] is False,'runtime profile/features differ '+package)
                file=next(f for f in row['filenames'] if f.endswith('.rlib'))
                candidates=[]
                for invocation in invocations:
                    flags=rust_flags(invocation['argv']);suffix=flags['codegen'].get('extra-filename','')
                    if flags['crate_name']==name and Path(file).name=='lib'+name+suffix+'.rlib':candidates.append((invocation,flags))
                unique={json.dumps(x[0],sort_keys=True):x for x in candidates}
                a.check(len(unique)==1,'runtime compiler command ambiguous '+package)
                actual,flags=next(iter(unique.values()));code=flags['codegen']
                a.check(actual['cwd']==manifest['source_directory'] and code.get('opt-level')=='3' and code.get('lto','off')=='off'
                    and code.get('codegen-units')=='128' and code.get('debuginfo','0')=='0' and flags['features']==features,'actual runtime codegen/features differ '+package)
                runtime[package]={'features':features,'profile':row['profile'],'codegen':{k:code.get(k,v) for k,v in [('opt-level',None),('lto','off'),('codegen-units',None),('debuginfo','0')]},
                    'rlib_path':file,'rlib_hash_scope':'runner receipt, body absent from ZIP'}
            for kind in ('driver','startup','recovery'):
                argv=by_name[role+'/link-'+kind]['command'];flags=rust_flags(argv);code=flags['codegen']
                a.check(all(code.get(k)==v for k,v in [('opt-level','3'),('lto','off'),('debuginfo','0'),('codegen-units','128')]),'common helper codegen differs')
                for name,extern in identity['runtime_externs'].items():a.check(flags['externs'][name]==extern['path'],'helper runtime extern differs')
            oracle=identity['evalsha_oracles'];spec=protocol['correctness_gate'];comparison=js(role+'/identity-oracle-runtime-comparison.json')
            a.check(comparison['measured_features_profiles']==comparison['oracle_features_profiles']==identity['full_feature_verification'],'oracle runtime feature/profile receipt differs')
            measured={k:{a:b for a,b in v.items() if a!='retained_path'} for k,v in identity['runtime_libraries'].items()}
            a.check(comparison['measured_libraries']==comparison['oracle_libraries']==measured,'oracle runtime byte/hash receipt differs')
            test_source=git('show',commit+':crates/nazo-state-server/tests/lua_runtime.rs');a.check(SHA(test_source)==spec['test_source_sha256'],'common public oracle source differs')
            actual_oracle=[json.loads(x) for x in read(role+'/identity-oracle-build.stdout').splitlines()]
            chosen=[x for x in actual_oracle if x.get('reason')=='compiler-artifact' and x['target']['name']=='lua_runtime' and x['target']['kind']==['test'] and x['profile']['test']]
            a.check(len(chosen)==1 and chosen[0]==oracle['artifact'],'actual optimized oracle artifact differs')
            a.check(chosen[0]['profile']['opt_level']=='3' and sorted(chosen[0]['features'])==FEATURES['nazo-state-server'],'actual oracle capabilities/profile differs')
            a.check(any(x['argv']==oracle['actual_codegen']['argv'] for x in invocations),'oracle recorded command absent in rustc log')
            oracle_flags=rust_flags(oracle['actual_codegen']['argv'])
            a.check(oracle_flags['codegen'].get('opt-level')=='3' and oracle_flags['codegen'].get('lto','off')=='off'
                and oracle_flags['codegen'].get('codegen-units')=='128' and oracle_flags['codegen'].get('debuginfo','0')=='0','oracle actual codegen differs')
            for name in ('nazo_state','nazo_state_server'):a.check(oracle_flags['externs'][name]==identity['runtime_externs'][name]['path'],'oracle links different product extern')
            listing=read(role+'/identity-oracle-list.stdout').decode();names=[x[:-6] for x in listing.splitlines() if x.endswith(': test')]
            a.check(names==oracle['listed'] and len(names)==len(set(names))==6 and set(spec['tests'])<=set(names),'actual six-test list differs')
            for index,name in enumerate(spec['tests']):
                text=read(role+f'/identity-oracle-{index}.stdout').decode();cmd=by_name[role+f'/identity-oracle-{index}']['command']
                a.check(name in cmd and '--exact' in cmd and '--test-threads=1' in cmd,'exact oracle command differs')
                named=re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)$',text,re.M)
                summaries=re.findall(r'^test result: (.*)$',text,re.M)
                a.check(named==[(name,'ok')] and len(summaries)==1 and summaries[0].startswith('ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out;'),'actual exact oracle did not pass once')
                a.check(SHA(text.encode())==oracle['executed'][index]['stdout_sha256'],'exact result hash differs')
            signatures[role]=sorted(json.dumps({k:row[k] for k in ('package_id','profile','features')}|{'target':{k:row['target'][k] for k in ('kind','crate_types','name','src_path','edition')}},sort_keys=True) for row in rows)
            build_summary[role]={'commit':commit,'tree':identity['tree'],'actual_Cargo_artifacts':len(rows),'rustc_invocations':len(invocations),
                'checked_runtime':runtime,'exact_oracles_executed':spec['tests'],'actual_source_manifest_checks':{'before':len(frozen_files),'after':len(frozen_files)},
                'source_manifest_scope':'Original CI check output plus frozen Git manifests and selected actual build/test files; historical evidence payload bytes are not fetched again.',
                'ELF_hashes_scope':'Original runner identity receipts; ELF and rlib bodies are absent, so no local machine-code rehash is claimed.',
                'runtime_library_runner_receipts':measured,
                'executable_runner_receipts':{kind:{k:entry[k] for k in ('bytes','sha256')} for kind,entry in identity['executables'].items()}}
        a.check(signatures['parent']==signatures['candidate'],'actual Cargo dependency feature/profile signatures differ')
        a.check(manifest['builds']['parent']['cargo_lock_sha256']==manifest['builds']['candidate']['cargo_lock_sha256'],'Cargo locks differ')
        result['builds']=build_summary
        # Recompute public ACK/state semantics independently from actual raw replies.
        expected=expected_phases(protocol);flows=manifest['evalsha_recovery']['flows']
        expected_set={(r,p,m,v) for r in ('parent','candidate') for p in ('embedded','tcp') for m in ('write','sync') for v in ('RESP2','RESP3')}
        observed=[];reports=0;phase_commands=0;transport_commands=0;journal_events=0;tcp_chunks=0;closed_servers=0
        for flow in flows:
            identity=(flow['role'],flow['path'],flow['mode'],flow['protocol']);observed.append(identity)
            role,path,mode,resp=identity;a.check(flow['status']=='complete','recovery flow incomplete')
            a.check(len(flow['phases'])==(1 if path=='embedded' else 3),'recovery invocation count differs')
            data_paths=set();server_pids=[]
            for phase_index,receipt in enumerate(flow['phases']):
                rel=relative(receipt['stdout']);report=js(rel);reports+=1
                a.check(SHA(read(rel))==receipt['sha256'],'recovery stdout hash differs')
                a.check(report['schema']=='pr158.lua-evalsha-recovery.v1' and report['status']=='ok'
                    and (report['label'],report['path'],report['mode'],report['protocol'])==identity,'actual recovery report identity differs')
                phase_names=['before','after','final'] if path=='embedded' else [['before','after','final'][phase_index]]
                a.check([x['name'] for x in report['phases']]==phase_names,'public phases missing/reordered')
                expected_events=[{'type':'start',**{k:report[k] for k in ('path','mode','protocol','label')}}]
                def record_command(row):
                    expected_events.extend([{'type':'request','name':row['name'],'arguments_hex':row['arguments_hex']},
                        {'type':'response','name':row['name'],'reply_hex':row['reply_hex']}])
                transport=report.get('transport',[])
                a.check([x['name'] for x in transport]==((['hello3'] if resp=='RESP3' else [])+['server-identity'] if path=='tcp' else []),'transport identity requests differ')
                for row in transport:
                    record_command(row);value=parse_resp(bytes.fromhex(row['reply_hex']));transport_commands+=1
                    if row['name']=='hello3':a.check(row['arguments_hex']==[b'HELLO'.hex(),b'3'.hex()] and isinstance(value,dict) and value.get(b'proto')==3,'raw HELLO3 differs')
                    else:
                        a.check(row['arguments_hex']==[b'INFO'.hex(),b'SERVER'.hex()],'raw INFO command differs')
                        if isinstance(value,tuple) and value[0]=='verbatim':a.check(value[1]==b'txt','INFO format differs');value=value[2]
                        a.check(isinstance(value,bytes),'INFO text missing')
                        pids=[line[11:] for line in value.splitlines() if line.startswith(b'process_id:')]
                        a.check(pids==[str(report['target_pid']).encode()] and report['tcp_pid_verified_by_info'] is True,'raw INFO PID differs')
                for phase in report['phases']:
                    a.check(phase['passed'] is True and len(phase['rows'])==len(expected[phase['name']]),'phase command count differs')
                    expected_events.append({'type':'phase-start','name':phase['name']})
                    for row,(name,argv,want) in zip(phase['rows'],expected[phase['name']]):
                        a.check(row['name']==name and row['arguments_hex']==[x.hex() for x in argv],'public request bytes differ')
                        actual=parse_resp(bytes.fromhex(row['reply_hex']))
                        if isinstance(want,tuple) and want[0] in ('contains-error','prefix-error'):
                            a.check(isinstance(actual,tuple) and actual[0]=='error','expected public error absent')
                            a.check(want[1] in actual[1] if want[0]=='contains-error' else actual[1].startswith(want[1]),'public error class differs')
                        else:a.check(actual==want,'actual ACK/state differs at '+name)
                        record_command(row);phase_commands+=1
                    expected_events.append({'type':'phase-result','name':phase['name'],'passed':True})
                expected_events.append({'type':'complete'})
                journal_rel=relative(report['journal_path']);jraw=read(journal_rel)
                a.check(jraw.endswith(b'\n') and SHA(jraw)==receipt['journal']['sha256'],'journal hash/last newline differs')
                events=[json.loads(line) for line in jraw.splitlines()];a.check(len(events)==report['journal_events']==receipt['journal']['events'],'journal event count differs')
                actual_events=[];pending=None;chunks=bytearray();requests=0
                for seq,event in enumerate(events):
                    a.check(event['sequence']==seq,'journal sequence differs');e=event['event'];journal_events+=1
                    if e['type']=='tcp-chunk':
                        a.check(path=='tcp' and pending is not None,'TCP chunk outside pending request');part=bytes.fromhex(e['chunk_hex'])
                        a.check(bool(part),'empty TCP chunk');chunks.extend(part);a.check(e['received_bytes']==len(chunks),'TCP cumulative receive differs');tcp_chunks+=1;continue
                    if e['type']=='request':a.check(pending is None,'nested request');pending=e['name'];chunks.clear();requests+=1
                    elif e['type']=='response':
                        a.check(pending==e['name'],'response request mismatch')
                        if path=='tcp':a.check(bytes(chunks)==bytes.fromhex(e['reply_hex']),'raw TCP chunks differ from asserted complete response')
                        pending=None
                    actual_events.append(e)
                a.check(pending is None and actual_events==expected_events and requests==receipt['journal']['requests_verified'],'journal != actual complete report')
                if path=='embedded':a.check(report['normal_reopens_verified']==2,'embedded normal reopen count differs')
                else:
                    server_rel=rel.rsplit('/',1)[0]+'/server.json';server=js(server_rel)
                    a.check(server['status']=='closed' and server['normal_shutdown'] is True and server['exit_code']==0
                        and server['shutdown_eof'] is True and server['shutdown_reply_hex']=='' and server['exit_before_requested_shutdown'] is None
                        and not server.get('forced_kill') and not server.get('shutdown_error'),'TCP server normal close differs')
                    a.check(bytes.fromhex(server['shutdown_command_hex'])==b'*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n','shutdown request differs')
                    a.check(server['pid']==report['target_pid'],'server receipt/public PID differs')
                    a.check(server['command'][-1]==mode and server['command'][3]==manifest['builds'][role]['executables']['server']['path'],'server binary/storage mode differs')
                    data_paths.add(server['command'][-2]);server_pids.append(server['pid']);closed_servers+=1
            if path=='tcp':a.check(len(data_paths)==1 and len(set(server_pids))==3,'TCP recovery did not reuse data path across three fresh processes')
        a.check(len(flows)==len(set(observed))==16 and set(observed)==expected_set,'recovery matrix incomplete')
        a.check(reports==32 and phase_commands==752 and transport_commands==36 and closed_servers==24,'recovery aggregate count differs')
        result['recovery']={'flows':16,'driver_invocations':reports,'phase_commands':phase_commands,'transport_commands':transport_commands,
            'raw_public_requests_verified':phase_commands+transport_commands,'journal_events':journal_events,'raw_TCP_chunks_verified':tcp_chunks,
            'TCP_normal_server_closes':closed_servers,'normal_shutdown_requests_verified':closed_servers,'embedded_two_reopen_flows':8,'write_prefix_error_verified_flows':16,
            'specific_read_only_rejection_verified_flows':16,'cache_loss_reload_and_second_reopen_verified_flows':16,
            'scope':'normal close/reopen only; no process-abort or physical power-loss claim'}
        result.update(valid=True,checks=a.checks,errors=[],performance_audit='Delegated to root; no paired performance recomputation in this report')
    except BaseException as error:
        result.update(valid=False,checks=a.checks,errors=[repr(error)])
    return result


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--zip',type=Path,required=True);p.add_argument('--repository',type=Path,required=True);p.add_argument('--github-metadata',type=Path,required=True);p.add_argument('--output',type=Path,required=True)
    args=p.parse_args();r=audit(args);args.output.write_text(json.dumps(r,indent=2,sort_keys=True)+'\n')
    print(json.dumps({'valid':r['valid'],'checks':r['checks'],'errors':r['errors'],'inventory':r.get('inventory'), 'recovery':r.get('recovery')},sort_keys=True))
    return 0 if r['valid'] else 1

if __name__=='__main__':raise SystemExit(main())

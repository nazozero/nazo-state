#!/usr/bin/env python3
"""Pure models of new hot outer boundaries; no original artifact/product access."""
import copy
import io
import json
from pathlib import Path
import struct
import sys
from types import SimpleNamespace

sys.dont_write_bytecode = True
from hot_evidence_v1 import Evidence, file_identity, need, sha
from hot_resp_v1 import (CASES, COHORTS, LARGE_T, NORMAL_T, frames, one, point_rows,
    public_query, recorded, sample_bytes, sample_range, successful, wire)
from hot_functional_v1 import Functional
from hot_source_v1 import Sources, BASE, CANDIDATE, MEASUREMENT, PREFIX
from hot_outer_v1 import DECLARED, command_union, original_state, schedule

ROOT = "/original/output"
stamp = "2026-12-11T00:00:00+00:00"


def pack(value): return json.dumps(value, sort_keys=True, allow_nan=False).encode()


class Model(Evidence):
    def __init__(self, values):
        super().__init__()
        self.values = values; self.names = tuple(sorted(values))
        self.scope = {"synthetic": True}
    def _expected(self, name): return dict(bytes=len(self.values[name]), sha256=sha(self.values[name]))
    def _stream(self, name): return io.BytesIO(self.values[name])


class Tests:
    def __init__(self):
        self.checks = 0; self.cases = []; self.failures = []; self.public_checks = 0; self.snapshot_checks = 0
    def check(self, value, name):
        self.checks += 1
        need(value, name)
    def case(self, name, fn, reject=False):
        try:
            result = fn()
        except Exception as error:
            if reject and isinstance(error, (ValueError, KeyError, TypeError, AssertionError)):
                self.cases.append(dict(name=name, rejected=True, exception=type(error).__name__))
                return
            self.failures.append(dict(name=name, error=repr(error), expected_rejection=reject))
            return
        if reject:
            self.failures.append(dict(name=name, error="negative model unexpectedly accepted"))
        else:
            self.cases.append(dict(name=name, passed=True))
    def sample_check(self, value, label):
        self.public_checks += 1
        need(value, label)


def encoded(node):
    tag, value = node
    if tag in (b"$", b"!", b"="):
        return tag + (b"-1\r\n" if value is None else str(len(value)).encode() + b"\r\n" + value + b"\r\n")
    if tag in (b"*", b"~", b">", b"%", b"|"):
        n = len(value) // 2 if tag in (b"%", b"|") else len(value)
        return tag + str(n).encode() + b"\r\n" + b"".join(encoded(x) for x in value)
    return tag + value + b"\r\n"


def array(*values): return (b"*", tuple(values))
def bulk(value): return (b"$", value if isinstance(value,bytes) else str(value).encode())
def sample(stamp, value): return array((b":", str(stamp).encode()), bulk(repr(value)))
def sample_node(rows): return array(*(sample(t,v) for t,v in rows))


def query_model(workload):
    if workload == "queryindex": return array(*(bulk(f"g:regular:{i}") for i in range(4)))
    cohort = {"mget":"regular", "mrange-regular":"regular", "mrange-aggregate":"regular", "mrange-latest":"rollup",
              "mrange-large-regular":"large", "mrange-short-raw":"short", "mrange-large-irregular":"irregular"}[workload]
    rows = []
    for index in range(4):
        labels = array()
        if workload == "mget":
            labels = array(array(bulk("rack"),bulk(index)), array(bulk("kind"),bulk("regular")))
            data = sample(*point_rows("regular",index)[-1])
        elif workload == "mrange-aggregate": data=sample_node([(NORMAL_T+j*64000,80.0*(index+1)) for j in range(16)])
        elif workload == "mrange-latest": data=sample_node([(NORMAL_T,36.0)])
        else: data=sample_node(point_rows(cohort,index))
        rows.append(array(bulk(f"g:{cohort}:{index}"),labels,data))
    return array(*rows)


def capture(values, stem, query, node):
    a,b=wire(query),encoded(node)
    values[stem+".request.bin"],values[stem+".response.bin"]=a,b
    values[stem+".capture.json"]=pack(dict(request_file=ROOT+"/"+stem+".request.bin",response_file=ROOT+"/"+stem+".response.bin",
        request=dict(bytes=len(a),sha256=sha(a)),response=dict(bytes=len(b),sha256=sha(b)),
        started_at=stamp,finished_at=stamp,response_parse_complete=True,not_performance=True))
    return b


def snapshot_model(*, wrong_timestamp=False, wrong_bits=False, wrong_dump=False, bad_boundary=False, dump_prefix=b"dump-"):
    folder="snapshot";values={};requests=bytearray();responses=bytearray();records=[];receipts=[];all_keys={}
    for cohort in COHORTS[:4]:
        key=f"g:{cohort}:0";points=list(point_rows(cohort,0));raw_points=list(points)
        if cohort=="regular" and wrong_timestamp: raw_points[0]=(raw_points[0][0]+1,raw_points[0][1])
        if cohort=="regular" and wrong_bits:
            old=struct.unpack('<Q',struct.pack('<d',raw_points[0][1]))[0]
            raw_points[0]=(raw_points[0][0],struct.unpack('<d',struct.pack('<Q',old+1))[0])
        dump=dump_prefix+key.encode()
        for query,node in ((["TS.RANGE",key,"-","+"],sample_node(raw_points)),(["DUMP",key],bulk(dump))):
            a,b=wire(query),encoded(node);row=dict(request_offset=len(requests),request_bytes=len(a),response_start=len(responses),response_end=len(responses)+len(b),response_parse_complete=True)
            records.append(row);requests.extend(a);responses.extend(b)
        exact=sample_bytes(points)
        receipts.append(dict(key=key,points=len(points),cohort=cohort,exact_timestamp_float_bits_sha256=sha(exact),dump_bytes=len(dump),dump_sha256=sha(dump),native_sample_payload_bytes=len(exact)))
    helper=folder+"/verify-samples-helper"
    values[helper+".request.bin"],values[helper+".response.bin"]=bytes(requests),bytes(responses)
    if bad_boundary:records[1]['response_end']-=1
    values[helper+".capture.json"]=pack(dict(request_file=ROOT+"/"+helper+".request.bin",response_file=ROOT+"/"+helper+".response.bin",
        request=dict(bytes=len(requests),sha256=sha(requests)),response=dict(bytes=len(responses),sha256=sha(responses)),requests=records,
        helper_complete=True,not_performance=True,started_at=stamp,finished_at=stamp))
    for cohort in COHORTS:
        key=f"g:{cohort}:0";entry={}
        dump=dump_prefix+key.encode()
        if wrong_dump and cohort=="regular":dump+=b"different"
        points=point_rows(cohort,0) if cohort in COHORTS[:4] else []
        for kind,query,node in (("dump",["DUMP",key],bulk(dump)),("range",["TS.RANGE",key,"-","+"],sample_node(points))):
            stem=folder+"/"+key.replace(":","_")+"."+kind
            raw=capture(values,stem,query,node)
            entry[kind]=dict(file=ROOT+"/"+stem+".response.bin",bytes=len(raw),sha256=sha(raw))
        all_keys[key]=entry
    values[folder+"/result.json"]=pack(dict(indices=[0],exact_timestamp_f64_checks=receipts,keys=all_keys))
    ctx=Functional(Model(values),dict(output_root=ROOT,run_config={"affinity":{}},aliases={}),{"measurement":{}})
    return ctx


def compiler_model(change=None):
    root,target="/original/work/source","/original/work/target"
    rawpath="builds/baseline/rustc-argv/server.json"
    options=['opt-level=3','lto=thin','codegen-units=1','debuginfo=1','extra-filename=-f00']
    effective=dict(x.split('=',1) for x in options)
    argv=['/toolchain/rustc','--crate-name','nazo_state_server','crates/nazo-state-server/src/main.rs']
    for value in options:argv+=['-C',value]
    argv+=['--cfg','feature="default"','--out-dir',target+'/release/deps']
    raw=dict(argv=argv,cwd=root,environment={'CARGO_TARGET_DIR':target})
    cargo=dict(target=dict(name='nazo-state-server',kind=['bin'],src_path=root+'/crates/nazo-state-server/src/main.rs'),manifest_path=root+'/crates/nazo-state-server/Cargo.toml',profile=dict(opt_level='3',debuginfo=1,debug_assertions=False,test=False),filenames=[target+'/release/nazo-state-server'],executable=target+'/release/nazo-state-server')
    body=dict(bytes=16,sha256='a'*64)
    binding=dict(role='server',actual_cwd=root,source_root=root,actual_source=cargo['target']['src_path'],original_manifest=cargo['manifest_path'],target_root=target,actual_out_dir=target+'/release/deps',output=dict(actual_rustc_output=target+'/release/deps/nazo_state_server-f00',cargo_output=cargo['executable'],actual_body=body,cargo_body=body,same_inode=False))
    summary=dict(receipt=ROOT+'/'+rawpath,bytes=len(pack(raw)),sha256=sha(pack(raw)),actual_codegen_options=options,effective_codegen=effective,actual_cfg=['feature="default"'],exact_features=['default'],resolved_source=cargo['target']['src_path'],linked=True,source_binding=binding)
    state=dict(toolchain={'path':'/toolchain/rustc'},compiler_receipts={'server':summary})
    if change:change(raw,cargo,state)
    # The selected raw receipt identity is always the actual mutated input. A
    # rejection must come from linkage/profile semantics, not stale file hashes.
    state['compiler_receipts']['server'].update(bytes=len(pack(raw)),sha256=sha(pack(raw)))
    model=Model({rawpath:pack(raw)});audit=Sources(model,None,{})
    audit.work='/original/work';audit.output_root=ROOT;audit.cfg={'products':{'server_features_exact_default':['default']}}
    return audit.actual_compiler('baseline','server',state,cargo,{rawpath:raw})


def state_model(complete=False):
    identity={'active_sha':'a'*40,'active_tree':'b'*40}
    stages=[dict(name=x,complete=True) for x in DECLARED] if complete else []
    state=dict(schema='pr158.g.ts-bind.hot24.v1',study_sha=identity['active_sha'],study_tree=identity['active_tree'],baseline=BASE,candidate=CANDIDATE,measurement_sha256=MEASUREMENT,complete=complete,adopt=False,stages=stages,skipped=[],uncompleted=[] if complete else list(DECLARED),status='complete' if complete else 'failed_prefix_preserved',lock=dict(mode='exclusive-nonblocking',physical_host_exclusive=False))
    return identity,state


def schedule_model(extra=False, overlap=False, ab_without_aa=False):
    source=SimpleNamespace(study_root='/original/repo',output_root=ROOT,report={'run_config':{'affinity':{'controller':[3]}}})
    commands={}
    for i,name in enumerate(DECLARED):
        argv=['python3',source.study_root+'/'+PREFIX+'observe.py','--output',ROOT,'--folder',name,'--action','untimed' if name=='untimed' else 'cell']
        if name.startswith('cells/'):
            _,number,phase=name.split('/');argv+=['--cell',str(int(number)),'--phase',phase]
        start=dict(argv=argv,cwd=source.study_root,own_process_group=True,inherited_process_group=None,affinity_cpus=[3],timeout_seconds=360,started_ns=i*100+1)
        finish=dict(start,ended_ns=i*100+60,exit_code=0)
        commands['commands/'+name]=dict(started=True,finished=True,launch=start,completion=finish)
    if overlap:commands['commands/cells/00/ab']['launch']['started_ns']=1
    if extra:commands['surprise/command']=dict(started=True,finished=True,launch={'started_ns':1},completion={'ended_ns':2,'exit_code':0})
    cells=[]
    for i in range(24):
        cells.append(dict(index=i,stages={p:dict(present=True,producer_complete_claim=True,recomputed={'numeric_aa_stable':not ab_without_aa,'outer_gates':True}) for p in ('aa','ab')},aa_to_ab={'skip_record_present':False}))
    _,state=state_model(True)
    return schedule(Model({}),source,SimpleNamespace(processes={}),{'cells':cells},{'original_commands':commands,'failures':[]},state,lambda v,n:need(v,n))


def main():
    t=Tests()
    for workload in CASES:
        def query_case(w=workload):
            node=query_model(w);raw=encoded(node);parsed=one(raw)
            t.check(parsed==node,'full independent RESP roundtrip')
            public_query(parsed,w,t.sample_check)
        t.case('complete eight-query fixture/'+workload,query_case)
    for bad in [b'',b'$4\r\nabc',b'*2\r\n+OK\r\n',b'$-2\r\n',b'&invalid\r\n',b':1\r\n:2\r\n']:
        t.case('reject malformed/surplus RESP '+repr(bad),lambda raw=bad:one(raw),True)
    t.case('reject explicit actual public error',lambda:successful(one(b'-ERR synthetic\r\n')),True)
    t.case('reject nested actual error',lambda:successful(one(b'*1\r\n-ERR synthetic\r\n')),True)
    t.case('empty query never counts as full oracle',lambda:public_query(array(),'queryindex',t.sample_check),True)
    duplicate=array(*(bulk('g:regular:0') for _ in range(4)))
    t.case('duplicate queryindex key',lambda:public_query(duplicate,'queryindex',t.sample_check),True)
    expected=point_rows('short',0)
    t.case('large u64 timestamp is exact',lambda:sample_range(sample_node(expected),expected,t.sample_check))
    t.case('large u64 low timestamp bit loss',lambda:sample_range(sample_node([(int(float(expected[0][0])),expected[0][1]),expected[1]]),expected,t.sample_check),True)
    t.case('float sign-zero distinction',lambda:sample_range(sample_node([(1,-0.0)]),[(1,0.0)],t.sample_check),True)
    t.case('nonfinite sample never accepted',lambda:sample_range(sample_node([(1,float('inf'))]),[(1,1.0)],t.sample_check),True)
    def snapshot_positive():
        context=snapshot_model();out=context.snapshot('snapshot',[0]);t.snapshot_checks+=context.checks
        t.check(len(out)==6,'all six keys complete');return out
    t.case('complete helper sequence/full six-key snapshot',snapshot_positive)
    for kw in ('wrong_timestamp','wrong_bits','wrong_dump','bad_boundary'):
        t.case('original helper semantic negative '+kw,lambda k=kw:snapshot_model(**{k:True}).snapshot('snapshot',[0]),True)
    def changed_reopen():
        old=snapshot_model().snapshot('snapshot',[0]);return snapshot_model(dump_prefix=b'new-dump-').snapshot('snapshot',[0],old)
    t.case('reopen full DUMP mismatch independent of local helper agreement',changed_reopen,True)
    t.case('actual default-release Cargo/rustc positive',compiler_model)
    changes={
        'wrong actual Rust compiler':lambda r,c,s:r['argv'].__setitem__(0,'/other/rustc'),
        'wrong original Cargo source':lambda r,c,s:c['target'].__setitem__('src_path','/other/src/main.rs'),
        'wrong original Cargo manifest':lambda r,c,s:c.__setitem__('manifest_path','/other/Cargo.toml'),
        'actual CWD escaped original source':lambda r,c,s:r.__setitem__('cwd','/other'),
        'actual codegen changed after earlier correct flag':lambda r,c,s:r['argv'].extend(['-C','codegen-units=128']),
        'actual LTO turned off':lambda r,c,s:r['argv'].extend(['-C','lto=off']),
        'actual debug assertions on':lambda r,c,s:r['argv'].extend(['-C','debug-assertions=on']),
        'extra undeclared feature':lambda r,c,s:r['argv'].extend(['--cfg','feature="foo"']),
        'hidden profile override':lambda r,c,s:r['environment'].__setitem__('CARGO_PROFILE_RELEASE_CODEGEN_UNITS','128'),
        'wrong target environment':lambda r,c,s:r['environment'].__setitem__('CARGO_TARGET_DIR','/other/target'),
        'undeclared direct output override':lambda r,c,s:r['argv'].extend(['-o','/other/program']),
        'Cargo linked output escaped target':lambda r,c,s:c.__setitem__('executable','/other/program'),
        'retained compiler output receipt mismatch':lambda r,c,s:s['compiler_receipts']['server']['source_binding']['output'].__setitem__('actual_rustc_output','/other/program'),
        'Cargo and rustc body disagree':lambda r,c,s:s['compiler_receipts']['server']['source_binding']['output'].__setitem__('cargo_body',dict(bytes=8,sha256='b'*64)),
    }
    for name,change in changes.items():t.case(name,lambda f=change:compiler_model(f),True)
    identity,state=state_model(False)
    t.case('original failed state stays incomplete',lambda:original_state(Model({'result.json':pack(state)}),identity,t.check))
    _,complete=state_model(True)
    t.case('full original terminal roster positive',lambda:original_state(Model({'result.json':pack(complete)}),identity,t.check))
    for field,value in [('adopt',True),('uncompleted',[]),('study_sha','z'*40),('stages',[{'name':'mystery','complete':True}])]:
        bad=dict(state);bad[field]=value
        t.case('original terminal negative '+field,lambda v=bad:original_state(Model({'result.json':pack(v)}),identity,t.check),True)
    t.case('global frozen stage order positive',schedule_model)
    t.case('overlapping AA/AB outer stages',lambda:schedule_model(overlap=True),True)
    t.case('AB without own independently valid AA',lambda:schedule_model(ab_without_aa=True),True)
    t.case('undeclared successful original process',lambda:schedule_model(extra=True),True)
    launch=dict(argv=['driver'],cwd='/synthetic',started_at=stamp,pid=7)
    union=command_union(Model({'one/command.json':pack(launch)}))
    t.check(union['started_count']==1 and union['completed_count']==0 and union['original_commands']['one']['finished'] is False,'orphan start never gets a fabricated completion')
    result=dict(schema='session-g.ts-hot.outer-pure-models.v1',all_passed=not t.failures,
        direct_assertions=t.checks,public_sample_check_calls=t.public_checks,snapshot_check_calls=t.snapshot_checks,
        passed_cases=t.cases,failed_cases=t.failures,positive_cases=sum(x.get('passed',False) for x in t.cases),
        rejected_negative_cases=sum(x.get('rejected',False) for x in t.cases),
        no_real_artifact_access=True,no_product_execution=True,previous_evidence_or_metrics_models_not_repeated=True,
        source_bindings={n:file_identity(Path(__file__).with_name(n)) for n in ['hot_source_v1.py','hot_outer_v1.py','hot_functional_v1.py','hot_resp_v1.py','hot_evidence_v1.py']},model_source=file_identity(Path(__file__)))
    with Path(sys.argv[1]).open('x') as out:out.write(json.dumps(result,sort_keys=True,indent=2)+'\n')
    print(json.dumps({k:result[k] for k in ['all_passed','direct_assertions','public_sample_check_calls','snapshot_check_calls','positive_cases','rejected_negative_cases','failed_cases']}))
    return 0 if result['all_passed'] else 1


if __name__=='__main__':sys.exit(main())

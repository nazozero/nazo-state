#!/usr/bin/env python3
"""Static/synthetic negative controls only: no compiler, service or wire process."""
import argparse
import ast
from collections import Counter
from contextlib import nullcontext, redirect_stdout
import copy
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import tomllib
sys.dont_write_bytecode=True
HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
import modularity_perf as perf
import modularity_receipts as receipts
import modularity_ci as ci
from modularity_contract import BASE, SCHEMA, EMPTY_SHA256, CORE, SERVICE, PROFILE_ENV, HELPER_SHA256, cargo_arguments
SCRATCH=HERE
REPO=None
RUSTC='rustc 1.100.0 (0ef1bc386 2026-11-09)\nbinary: rustc\ncommit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\nLLVM version: 23.1.5\n'
def digest(p):
    with Path(p).open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()

class StaticChecks(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix='synthetic-',dir=SCRATCH);self.addCleanup(self.temp.cleanup);self.root=Path(self.temp.name)
        self.source=self.root/'driver.rs';self.source.write_bytes(b'synthetic source, not compiled')
        self.h=SimpleNamespace(common=SimpleNamespace(digest=digest),paths=[self.source])

    def manifest(self,arm):
        root=self.root/arm;root.mkdir();deps=root/'deps';deps.mkdir();files={}
        for role,name in (('core_rlib',f'libnazo_state-{arm}.rlib'),('service_rlib',f'libnazo_state_server-{arm}.rlib'),('external','libshared-external.rlib')):
            p=deps/name;p.write_bytes((role if role=='external' else role+arm).encode());files[role]=dict(path=str(p),sha256=digest(p))
        binary=root/'server';binary.write_bytes(b'synthetic non-executable '+arm.encode())
        artifacts=[]
        for target,role,features,pid in (('nazo_state','core_rlib',CORE[arm],'core'),('nazo_state_server','service_rlib',SERVICE[arm],'server'),('nazo-state-server','server',SERVICE[arm],'server')):
            p=str(binary) if role=='server' else files[role]['path']
            artifacts.append(dict(reason='compiler-artifact',package_id=pid,target=dict(name=target,kind=['bin' if role=='server' else 'lib'],edition='2024'),
                features=list(features),filenames=[p],executable=p if role=='server' else None,
                profile=dict(opt_level='3',debuginfo=0,debug_assertions=False,overflow_checks=False,test=False)))
            if role!='server':files[role]['features']=list(features)
        external=dict(reason='compiler-artifact',package_id='external',target=dict(name='external',kind=['lib'],edition='2024'),features=['std'],filenames=[files['external']['path']],executable=None,profile=artifacts[0]['profile'])
        all_artifacts=[*artifacts,external];messages=root/'build.jsonl';messages.write_text(''.join(json.dumps(a)+'\n' for a in all_artifacts))
        manifest=dict(schema=SCHEMA,capability_arm=arm,head=BASE,head_tree='a'*40,source_diff_sha256=EMPTY_SHA256,source_status_clean=True,
            source_sha256={p:'b'*64 for p in ('Cargo.toml','Cargo.lock','crates/nazo-state-server/Cargo.toml')},repo=str(self.root/'common-source'),
            command=['/toolchain/cargo',*cargo_arguments(arm)],environment=dict(PROFILE_ENV,CARGO_BUILD_JOBS='2',CARGO_INCREMENTAL='0',CARGO_TARGET_DIR=str(self.root/'same-target')),
            rustc=RUSTC,complete=True,exit_code=0,sources_unchanged=True,artifacts=artifacts,dependency_artifacts=receipts.dependency_artifacts(all_artifacts),
            cargo_messages_sha256=digest(messages),dependency_directory=str(deps),core_rlib=files['core_rlib'],service_rlib=files['service_rlib'],
            frozen_dependencies={Path(f['path']).name:f['sha256'] for f in files.values()},server=dict(path=str(binary),sha256=digest(binary)))
        return root/'manifest.json',manifest

    def identify(self,path,m):
        path.write_text(json.dumps(m));return receipts.identify(Path(m['server']['path']),path,self.h)

    def pair(self):
        identities={}
        for role,arm in (('baseline','full'),('candidate','reduced')):
            p,m=self.manifest(arm);identities[role]=self.identify(p,m)
        return identities

    def test_exact_full_reduced_pair_accepted(self):
        ids=self.pair();receipts.require_comparable(ids)
        self.assertEqual(ids['baseline']['source'],ids['candidate']['source'])
        self.assertNotEqual(ids['baseline']['sha256'],ids['candidate']['sha256'])

    def test_reduced_preserves_every_other_default_local_feature(self):
        _,m=self.manifest('reduced')
        for feat in ('json','search','vector','timeseries','probabilistic','fixed-clock','key-watch','persistence'):
            bad=copy.deepcopy(m);bad['artifacts'][0]['features'].remove(feat);bad['core_rlib']['features'].remove(feat)
            with self.subTest(feature=feat),self.assertRaisesRegex(RuntimeError,'feature union'):receipts.receipt_contract(bad)

    def test_reduced_rejects_any_distributed_capability_or_default_marker(self):
        _,m=self.manifest('reduced')
        for feat in ('replication','cluster','sentinel','default'):
            bad=copy.deepcopy(m);bad['artifacts'][1]['features'].append(feat)
            with self.subTest(feature=feat),self.assertRaisesRegex(RuntimeError,'feature union'):receipts.receipt_contract(bad)

    def test_full_rejects_disabled_distributed_capability(self):
        _,m=self.manifest('full')
        for feat in ('replication','cluster','sentinel'):
            bad=copy.deepcopy(m);bad['artifacts'][2]['features'].remove(feat)
            with self.subTest(feature=feat),self.assertRaisesRegex(RuntimeError,'feature union'):receipts.receipt_contract(bad)

    def test_feature_flags_must_match_exact_arm(self):
        _,m=self.manifest('reduced')
        for command in ([*m['command'][:-1],'vector,timeseries'],['/toolchain/cargo',*cargo_arguments('full')],m['command']+['--all-features'],m['command']+['--config','profile.release.lto=true']):
            bad=copy.deepcopy(m);bad['command']=command
            with self.assertRaisesRegex(RuntimeError,'exact full/default'):receipts.receipt_contract(bad)

    def test_source_identity_and_cleanliness_rejected(self):
        _,m=self.manifest('full')
        for key,value in (('head','0'*40),('source_status_clean',False),('source_diff_sha256','c'*64),('sources_unchanged',False),('complete',False)):
            bad=copy.deepcopy(m);bad[key]=value
            with self.subTest(key=key),self.assertRaises(RuntimeError):receipts.receipt_contract(bad)

    def test_source_change_between_arms_is_rejected(self):
        ids=self.pair();ids['candidate']['contract']['source']['source_sha256']['Cargo.lock']='d'*64
        with self.assertRaisesRegex(RuntimeError,'source'):receipts.require_comparable(ids)

    def test_swapped_roles_rejected(self):
        ids=self.pair()
        with self.assertRaisesRegex(RuntimeError,'baseline must be full'):receipts.require_comparable(dict(baseline=ids['candidate'],candidate=ids['baseline']))

    def test_profile_env_and_production_artifact_negatives(self):
        _,m=self.manifest('full')
        for key in PROFILE_ENV:
            bad=copy.deepcopy(m);bad['environment'][key]='wrong'
            with self.subTest(env=key),self.assertRaises(RuntimeError):receipts.receipt_contract(bad)
        for n in range(3):
            bad=copy.deepcopy(m);bad['artifacts'][n]['profile']['debug_assertions']=True
            with self.subTest(target=n),self.assertRaisesRegex(RuntimeError,'artifact profile'):receipts.receipt_contract(bad)

    def test_actual_cargo_feature_receipt_contradiction_rejected(self):
        path,m=self.manifest('reduced');raw=path.parent/'build.jsonl';events=[json.loads(l) for l in raw.read_text().splitlines()];events[0]['features'].append('replication')
        raw.write_text(''.join(json.dumps(a)+'\n' for a in events));m['cargo_messages_sha256']=digest(raw)
        with self.assertRaisesRegex(RuntimeError,'actual Cargo artifacts'):self.identify(path,m)

    def test_cargo_json_corruption_rejected(self):
        path,m=self.manifest('full');(path.parent/'build.jsonl').write_bytes(b'corrupt')
        with self.assertRaisesRegex(RuntimeError,'Cargo JSON changed'):self.identify(path,m)

    def test_server_and_dependency_byte_corruption_rejected(self):
        path,m=self.manifest('full');Path(m['server']['path']).write_bytes(b'changed')
        with self.assertRaisesRegex(RuntimeError,'server ELF differs'):self.identify(path,m)
        m['server']['sha256']=digest(m['server']['path']);dep=Path(m['dependency_directory'])/'libshared-external.rlib';dep.write_bytes(b'changed')
        with self.assertRaisesRegex(RuntimeError,'frozen dependency differs'):self.identify(path,m)

    def test_external_dependency_profile_feature_or_hash_drift_rejected(self):
        ids=self.pair()
        for field in ('frozen_dependency_sha256','dependency_artifacts','rustc','compiler_environment','repo'):
            bad=copy.deepcopy(ids)
            if field=='frozen_dependency_sha256':bad['candidate']['contract'][field]['libshared-external.rlib']='e'*64
            elif field=='dependency_artifacts':bad['candidate']['contract'][field][0]['features'].append('extra')
            elif field=='compiler_environment':bad['candidate']['contract'][field]['CARGO_TARGET_DIR']='different'
            else:bad['candidate']['contract'][field]='different'
            with self.subTest(field=field),self.assertRaisesRegex(RuntimeError,field):receipts.require_comparable(bad)

    def test_wire_profile_strict_and_no_implicit_extern(self):
        rec=dict(source=dict(path='/source/driver.rs'),binary=dict(path='/wire'),command=['/rustc','--edition=2024','--cfg','wire_only','-C','opt-level=3','-C','lto=off','-C','debuginfo=0','-C','codegen-units=128','/source/driver.rs','-o','/wire'])
        receipts.std_wire_command(rec)
        for args in (['--extern','nazo_state=x'],['-C','codegen-units=256'],['--cfg','embedded_commands']):
            bad=copy.deepcopy(rec);bad['command']+=args
            with self.assertRaises(RuntimeError):receipts.std_wire_command(bad)

    def test_shared_wire_compiler_identity_and_actual_bytes(self):
        ids=self.pair();binary=self.root/'wire';binary.write_bytes(b'synthetic wire, never executed')
        rec=dict(schema=receipts.WIRE_SCHEMA,complete=True,exit_code=0,source_unchanged=True,rustc=RUSTC,environment={},
                 source=dict(path=str(self.source),sha256=digest(self.source)),binary=dict(path=str(binary),sha256=digest(binary)),
                 command=['/rustc','--edition=2024','--cfg','wire_only','-C','opt-level=3','-C','lto=off','-C','debuginfo=0','-C','codegen-units=128',str(self.source),'-o',str(binary)])
        path=self.root/'wire.json';path.write_text(json.dumps(rec));receipts.identify_wire(binary,path,ids,self.h)
        rec['rustc']=RUSTC.replace('LLVM version: 23.1.5','LLVM version: 23.1.6');path.write_text(json.dumps(rec))
        with self.assertRaisesRegex(RuntimeError,'wire compiler differs'):receipts.identify_wire(binary,path,ids,self.h)
        rec['rustc']=RUSTC;path.write_text(json.dumps(rec));binary.write_bytes(b'corrupted')
        with self.assertRaisesRegex(RuntimeError,'wire ELF differs'):receipts.identify_wire(binary,path,ids,self.h)

    def args(self):return SimpleNamespace(aa_blocks=6,ab_blocks=6,seed=15820261211,clients=[1,4],surfaces='standalone')
    def aa(self):
        return [dict(c,commands_per_second=100.0,cpu_ns_per_command=100.0,p99_us=100.0,owner_cpu_ns_per_command=100.0,rss_kib=100,pss_kib=100,reportable=True) for c in perf.schedule(self.args()) if c['stage']=='aa']

    def test_schedule_is_aa6_ab6_four_standalone_cases_balanced(self):
        cells=perf.schedule(self.args());self.assertEqual(len(cells),96);self.assertEqual({c['surface'] for c in cells},{'standalone'})
        self.assertTrue(all(c['stage']=='aa' for c in cells[:48]));self.assertTrue(all(c['stage']=='ab' for c in cells[48:]))
        for stage in ('aa','ab'):
            for work in ('get','mixed50'):
                for clients in (1,4):
                    first=Counter(c['arm'] for c in cells if (c['stage'],c['workload'],c['clients'],c['position'])==(stage,work,clients,0))
                    self.assertEqual(first,dict.fromkeys(('A1','A2') if stage=='aa' else ('A','B'),3))

    def test_aa_original_inclusive_bounds_unchanged(self):
        self.assertEqual(perf.AA_BOUNDS,{'commands_per_second':(.95,1.05),'cpu_ns_per_command':(.95,1.05),'p99_us':(.85,1.15)})
        for metric,bounds in perf.AA_BOUNDS.items():
            for bound in bounds:
                rows=self.aa()
                for row in rows:
                    if row['arm']=='A2':row[metric]=100*bound
                self.assertTrue(perf.assess_aa(rows,self.args())['passed'])

    def test_aa_missing_duplicate_nonfinite_zero_and_ab_rows_rejected(self):
        for mutate in ('missing','duplicate','nan','zero','ab'):
            rows=self.aa()
            if mutate=='missing':rows.pop()
            elif mutate=='duplicate':rows.append(rows[0])
            elif mutate=='ab':rows[0]['stage']='ab'
            else:rows[0]['commands_per_second']=float('nan') if mutate=='nan' else 0
            with self.subTest(fault=mutate):self.assertFalse(perf.assess_aa(rows,self.args())['passed'])

    def test_gate_uses_median_ratios_not_ratio_of_medians(self):
        rows=self.aa()
        for row in rows:
            if row['workload']=='get' and row['clients']==1:
                row['commands_per_second']=[100,1000,10000,100000,1000000,10000000][row['block']]*(1 if row['arm']=='A1' else [.9,.9,.9,1.1,1.1,1.1][row['block']])
        gate=perf.assess_aa(rows,self.args());case=next(c for c in gate['cases'] if c['workload']=='get' and c['clients']==1)
        self.assertEqual(case['gates']['commands_per_second']['median_paired_ratio'],1.0)

    def test_cluster_surface_rejected_before_any_reservation_or_process(self):
        with patch.object(perf,'Reservations',side_effect=AssertionError('must not reserve')),patch.object(perf.subprocess,'Popen',side_effect=AssertionError('must not spawn')):
            with self.assertRaisesRegex(RuntimeError,'standalone only'):
                with perf.fixture(self.args(),None,Path('/never'),'cluster',{},self.root,set()):pass

    def capacity(self,reported=128,fail_open=None,fail_ping=None,fail_close=None):
        state=dict(active=0,attempts=0,requests=[],closed=[])
        class Connection:
            def __init__(c,port):
                c.index=state['attempts'];c.round=0;state['attempts']+=1
                if c.index==fail_open:raise OSError('synthetic open failure')
                state['active']+=1
            def request(c,*parts):
                state['requests'].append((parts,state['active']))
                if parts==('CONFIG','GET','maxclients'):return ['*',[['$',b'maxclients'.hex()],['$',str(reported).encode().hex()]]]
                c.round+=1
                if (c.index,c.round)==fail_ping:raise OSError('synthetic ping failure')
                return ['+','PONG']
            def close(c):
                state['active']-=1;state['closed'].append(c.index)
                if c.index==fail_close:raise OSError('synthetic close failure')
        h=SimpleNamespace(wire=SimpleNamespace(Connection=Connection));nodes=[dict(name='node-0',port=20000)]
        return h,nodes,state

    def test_capacity128_five_held_two_pings_and_all_closed(self):
        h,nodes,state=self.capacity()
        with patch.object(perf,'utc_now',return_value='synthetic'):
            report=perf.connection_capacity(self.args(),h,nodes,self.root)
        self.assertTrue(report['complete'] and report['all_opened_connections_closed']);self.assertEqual(state['active'],0)
        self.assertEqual(len(state['requests']),11);self.assertEqual(len(state['closed']),5)
        self.assertTrue(all(count==5 for _,count in state['requests']))

    def test_capacity_observed_wrong_limit_and_io_failures_retained(self):
        for i,kwargs in enumerate((dict(reported=1),dict(reported=2),dict(fail_open=3),dict(fail_ping=(3,2)),dict(fail_close=3))):
            directory=self.root/str(i);directory.mkdir();h,nodes,state=self.capacity(**kwargs)
            with patch.object(perf,'utc_now',return_value='synthetic'),self.assertRaises((RuntimeError,OSError)):perf.connection_capacity(self.args(),h,nodes,directory)
            report=json.loads((directory/'connection-capacity.json').read_text());self.assertFalse(report['complete']);self.assertIn('failure',report)
            self.assertEqual(state['active'],0);self.assertEqual(report['all_opened_connections_closed'],'fail_close' not in kwargs)

    def test_each_arm_single_server_capacity_before_yield_and_cleanup(self):
        class Reservations:
            def __init__(self,n,_used):
                self.ports=[20000]
                if n!=1:raise AssertionError('only one standalone data port')
            def release(self,n):pass
            def close(self):pass
        for arm in ('A1','A2','A','B'):
            h,_nodes,state=self.capacity();commands=[];stopped=[]
            def request(port,*parts):
                commands.append(parts)
                if parts[0]=='PING':return ['+','PONG']
                if parts[0]=='SET':return ['+','OK']
                if parts[0]=='GET':return ['$','76616c7565']
                if parts[0]=='DEL':return [':','1']
                raise AssertionError('unexpected command including any CLUSTER control')
            h.topology=SimpleNamespace(request=request,wait_for=lambda test,timeout:test(),bulk=lambda r:bytes.fromhex(r[1]).decode())
            args=self.args();args.startup_timeout=1;directory=self.root/arm;directory.mkdir();child=SimpleNamespace(pid=99,poll=lambda:None)
            with patch.object(perf,'Reservations',Reservations),patch.object(perf.subprocess,'Popen',return_value=child) as popen,patch.object(perf,'stop_child',side_effect=lambda c:stopped.append(c)),patch.object(perf,'utc_now',return_value='synthetic'):
                with perf.fixture(args,h,Path('synthetic-'+arm),'standalone',dict(owner=[0],peer=[1]),directory,set()) as (nodes,*_):
                    self.assertEqual(len(nodes),1);self.assertIsNone(nodes[0]['bus']);self.assertEqual(nodes[0]['command'],['synthetic-'+arm,'127.0.0.1:20000','128'])
                    self.assertEqual(state['active'],0);self.assertEqual(len(state['closed']),5)
                    self.assertTrue(json.loads((directory/'connection-capacity.json').read_text())['complete'])
                self.assertEqual(stopped,[child]);self.assertEqual(popen.call_count,1)

    def test_frozen_input_bytes_are_verified_before_build(self):
        repository=self.root/'frozen-repo';repository.mkdir();input_file=repository/'input.py';input_file.write_bytes(b'frozen source')
        declarations=self.root/'declarations';declarations.mkdir();(declarations/'input-manifest.json').write_text(json.dumps(dict(base=BASE,schema='pr158-f-modularity-inputs-v1',files={'input.py':digest(input_file)})))
        with patch.object(ci,'HERE',declarations):
            ci.verify_frozen_inputs(repository);input_file.write_bytes(b'edited after freeze')
            with self.assertRaisesRegex(RuntimeError,'frozen input changed'):ci.verify_frozen_inputs(repository)

    def test_cleanup_terminate_wait_and_kill_wait_on_timeout(self):
        child=SimpleNamespace(poll=lambda:None,terminate=lambda:events.append('term'),kill=lambda:events.append('kill'))
        events=[]
        def wait(timeout=None):
            events.append(('wait',timeout))
            if timeout==2:raise perf.subprocess.TimeoutExpired('synthetic',2)
        child.wait=wait;perf.stop_child(child);self.assertEqual(events,['term',('wait',2),'kill',('wait',3)])

    def test_aa_failure_runs_no_ab_cells_and_keeps_evidence(self):
        repo=self.root/'repo';repo.mkdir();f=self.root/'synthetic';f.write_bytes(b'synthetic');output=self.root/'measure'
        ids={arm:dict(binary=str(f),sha256=digest(f),receipt_path=str(f),receipt_sha256=digest(f),receipt={}) for arm in ('baseline','candidate')}
        fakeh=SimpleNamespace(common=SimpleNamespace(digest=digest),paths=[f]);seen=[]
        def cell(args,h,identities,masks,used,c):
            seen.append(c['stage']);row=dict(c,commands_per_second=120.0 if c['arm']=='A2' else 100.0,p99_us=100.0,cpu_ns_per_command=100.0,owner_cpu_ns_per_command=100.0,rss_kib=100,pss_kib=100,batches=1000,reportable=True);return row
        argv=['modularity_perf.py','--repo',str(repo),'--baseline',str(f),'--candidate',str(f),'--wire-driver',str(f),'--baseline-receipt',str(f),'--candidate-receipt',str(f),'--heavy-lock',str(self.root/'lock'),'--outdir',str(output),'--clock-utc','2026-12-11T00:00:00Z']
        with patch.object(sys,'argv',argv),patch.object(perf,'exclusive_lock',return_value=nullcontext({})),patch.object(perf,'helpers',return_value=fakeh),patch.object(perf,'cpu_masks',return_value=dict(owner=[0],peer=[1],client=[2,3])),patch.object(perf,'cpu_evidence',return_value={}),patch.object(perf,'physical_cpu_key',return_value='synthetic'),patch.object(perf.os,'sched_getaffinity',return_value={0,1,2,3}),patch.object(perf.os,'sched_setaffinity'),patch.object(perf.signal,'signal'),patch.object(perf.signal,'setitimer'),patch.object(perf,'identify',side_effect=[ids['baseline'],ids['candidate']]),patch.object(perf,'require_comparable'),patch.object(perf,'identify_wire',return_value=dict(sha256=digest(f))),patch.object(perf,'retain_receipts'),patch.object(perf,'run_cell',side_effect=cell),redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(RuntimeError,'A/A validity gate failed'):perf.main()
        self.assertEqual(seen,['aa']*48);self.assertEqual(len((output/'runs.jsonl').read_text().splitlines()),48)
        self.assertFalse(json.loads((output/'aa-gate.json').read_text())['passed']);self.assertFalse(json.loads((output/'metadata.json').read_text())['complete'])

    def test_native_feature_manifests_match_fixed_selection(self):
        core=tomllib.loads((REPO/'Cargo.toml').read_text());server=tomllib.loads((REPO/'crates/nazo-state-server/Cargo.toml').read_text())
        self.assertEqual(set(server['features']['default']),{'replication','cluster','sentinel','vector','timeseries','probabilistic'})
        self.assertEqual(server['features']['cluster'],['replication']);self.assertEqual(server['features']['replication'],['nazo-state/replication'])
        dep=server['dependencies']['nazo-state'];self.assertFalse(dep['default-features']);self.assertEqual(set(dep['features']),{'fixed-clock','key-watch','json','search'})
        self.assertEqual(core['features']['replication'],[])

    def test_original_driver_and_helpers_byte_identical(self):
        for name,expected in HELPER_SHA256.items():self.assertEqual(digest(REPO/name),expected,name)

    def test_measure_capacity_cleanup_source_matches_measured_health(self):
        expected=json.loads((HERE/'protocol-origin.json').read_text())['inherited_function_source_sha256']
        source=(HERE/'modularity_perf.py').read_text()
        tree=ast.parse(source)
        for name,want in expected.items():
            node=next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name==name)
            self.assertFalse(node.decorator_list,name)
            # ast.dump omits optional empty fields on newer Python releases.
            # Exact original UTF-8 function text is stricter and version-stable.
            self.assertEqual(hashlib.sha256(ast.get_source_segment(source,node).encode()).hexdigest(),want,name)

    def test_workflow_cannot_trigger_old_branch(self):
        manifest=json.loads((HERE/'workflow-contract.json').read_text())
        self.assertEqual(manifest['branch'],'research/pr158-session-f-modularity-perf-20261211')
        self.assertEqual(manifest['source'],BASE)
        workflow=HERE/Path(manifest['workflow']).name
        if not workflow.exists():workflow=HERE.parents[2]/manifest['workflow']
        self.assertEqual(digest(workflow),manifest['workflow_sha256'])
        content=workflow.read_text();self.assertIn('branches: [research/pr158-session-f-modularity-perf-20261211]',content)
        self.assertIn('if: always()',content);self.assertIn('if-no-files-found: error',content)

def main():
    global SCRATCH,REPO
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--repo',type=Path,required=True);p.add_argument('--scratch',type=Path,required=True);p.add_argument('--report',type=Path,required=True);a=p.parse_args()
    SCRATCH=a.scratch;SCRATCH.mkdir(parents=True,exist_ok=True);REPO=a.repo
    suite=unittest.defaultTestLoader.loadTestsFromTestCase(StaticChecks)
    # Any unmocked compiler/server/process attempt is a static-test failure.
    with patch('subprocess.Popen',side_effect=AssertionError('static suite forbids real subprocesses')):
        result=unittest.TextTestRunner(verbosity=2).run(suite)
    report=dict(scope='Synthetic Python and source/AST/receipt checks only; no compiler/server/wire workload executed',tests_run=result.testsRun,
                successful=result.wasSuccessful(),failures=len(result.failures),errors=len(result.errors),failure_details=[str(t)+': '+s for t,s in result.failures+result.errors])
    a.report.parent.mkdir(parents=True,exist_ok=True);a.report.write_text(json.dumps(report,indent=2)+'\n')
    return 0 if result.wasSuccessful() else 1
if __name__=='__main__':raise SystemExit(main())

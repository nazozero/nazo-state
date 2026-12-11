#!/usr/bin/env python3
"""Independent source/build/ELF/transcript closure of the successful owner gate."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shlex
import subprocess
from zipfile import ZipFile

ZIP=None
HERE=Path(__file__).resolve().parent
REPO=None
REMOTE='4d0983a11b13c712d1c150a6ba04c980fc81a741'
BASE='d5d228eece661e71526b4154a62ac390d3458260'
EXACT='script::work::owner_tests::pending_count_drains_two_real_completions_after_owner_gap'
PREFIX='completion-owner-evidence/'
checks=0


def require(value,message):
    global checks
    checks+=1
    if not value:raise AssertionError(message)


def digest(stream):
    h=hashlib.sha256();size=0
    for chunk in iter(lambda:stream.read(1024*1024),b''):
        h.update(chunk);size+=len(chunk)
    return size,h.hexdigest()


def git(*args):return subprocess.check_output(['git','-C',str(REPO),*args])


def audit():
    result={'valid':False,'run':48824654121,'artifact':16544687584,'remote_sha':REMOTE,'errors':[]}
    try:
        api=json.loads((HERE/'maintenance-artifact-provenance.json').read_text())['artifacts'][0]
        commit=json.loads((HERE/'maintenance-commit-provenance.json').read_text())
        with ZIP.open('rb') as f:size,sha=digest(f)
        require(size==api['size_in_bytes']==13928298 and 'sha256:'+sha==api['digest'],'original ZIP/API digest mismatch')
        require(api['id']==16544687584 and api['workflow_run']['id']==48824654121 and api['workflow_run']['head_sha']==REMOTE,'artifact/run identity differs')
        require(commit['commit']==REMOTE and commit['tree']==git('rev-parse',REMOTE+'^{tree}').decode().strip(),'API/native Git source tree differs')
        with ZipFile(ZIP) as z:
            require(len(z.namelist())==len(set(z.namelist())),'duplicate ZIP member')
            read=lambda name:z.read(PREFIX+name)
            js=lambda name:json.loads(read(name))
            receipt=js('receipt.json');inventory=js('evidence-sha256.json')
            require(receipt['status']=='complete' and receipt['source_sha']==REMOTE and receipt['source_tree']==commit['tree'],'run did not complete on frozen tree')
            for name,expected in inventory.items():
                with z.open(PREFIX+name) as f:actual_size,actual_hash=digest(f)
                require(actual_size==expected['bytes'] and actual_hash==expected['sha256'],'inventory mismatch '+name)
            require(read('source-diff.stdout')==git('diff','--binary',BASE,REMOTE),'retained source diff differs from native Git trees')
            for path,expected in receipt['sources'].items():
                source=git('show',REMOTE+':'+path)
                require(len(source)==expected['bytes'] and hashlib.sha256(source).hexdigest()==expected['sha256'],'source bytes differ '+path)
            frozen_manifest=json.loads(git('show',REMOTE+':docs/convergence/source-manifest.json'))['files']
            for name in ('source-manifest-before','source-manifest-after'):
                require(js(name+'.stdout')=={'passed':True,'files':len(frozen_manifest),'failures':[]},'CI source gate differs')
            require(js('source-boundary.json')['valid'] is True,'cfg source boundary gate failed')
            names=['source-sha','source-tree','source-diff','source-manifest-before','source-boundary','rustc-version','cargo-version','build','list','exact','source-manifest-after']
            require([r['name'] for r in receipt['commands']]==names,'command order/membership differs')
            commands={r['name']:r for r in receipt['commands']}
            for row in receipt['commands']:
                require(row['exit_code']==0 and row['timed_out'] is False,'command failed '+row['name'])
                for stream in ('stdout','stderr'):
                    require(hashlib.sha256(read(row[stream])).hexdigest()==row[stream+'_sha256'],'raw command log hash differs')
            messages=[];verbose=[]
            for line in read('build.stdout').decode().splitlines():
                if line.lstrip().startswith('{'):messages.append(json.loads(line))
                else:
                    require(re.fullmatch(r'\[[A-Za-z0-9_-]+ v?[0-9][^\]\r\n]*\](?: .*)?',line) is not None,'unrecognized original verbose line')
                    verbose.append(line)
            terminal=[m for m in messages if m.get('reason')=='build-finished']
            require(terminal==[{'reason':'build-finished','success':True}] and messages[-1]==terminal[0],'Cargo terminal differs')
            artifacts=[m for m in messages if m.get('reason')=='compiler-artifact']
            require(artifacts==js('cargo-artifacts.json'),'actual Cargo artifacts differ from retained projection')
            unit=[a for a in artifacts if a['target']['name']=='nazo_state_server' and a['target']['kind']==['lib'] and a['profile']['test'] and a.get('executable')]
            require(len(unit)==1 and unit[0]==receipt['artifact'],'unit-test artifact differs')
            features=['default','probabilistic','sentinel','timeseries','vector']
            require(sorted(unit[0]['features'])==features and unit[0]['profile']=={'opt_level':'3','debuginfo':0,'debug_assertions':False,'overflow_checks':False,'test':True},'actual O3 unit profile/features differ')
            expected={'nazo_state':['fixed-clock','json','key-watch','persistence','probabilistic','search','timeseries','vector'],'omnilua':['coroutine','debug'],'lua_stdlib':['coroutine','debug']}
            for name,want in expected.items():
                libraries=[a for a in artifacts if a['target']['name']==name and a['target']['kind']==['lib']]
                require(len(libraries)==1 and sorted(libraries[0]['features'])==want and libraries[0]['profile']['opt_level']=='3','actual runtime capabilities/profile differ '+name)
            compiler=[]
            for line in read('build.stderr').decode().splitlines():
                if 'Running `' in line and '--crate-name nazo_state_server ' in line:
                    words=shlex.split(line.split('Running `',1)[1].rsplit('`',1)[0])
                    if '--test' in words:compiler.append(words)
            require(len(compiler)==1 and compiler[0]==js('actual-rustc-test-command.json'),'actual compiler command differs')
            flags={};cfg=[]
            for i,word in enumerate(compiler[0]):
                setting=compiler[0][i+1] if word=='-C' else word[2:] if word.startswith('-C') else None
                if setting is not None:
                    key,_,value=setting.partition('=');flags[key]=value
                if word=='--cfg' and compiler[0][i+1].startswith('feature="'):cfg.append(compiler[0][i+1][9:-1])
            require(sorted(cfg)==features and flags.get('opt-level')=='3' and flags.get('codegen-units')=='128' and flags.get('lto','off')=='off' and flags.get('debuginfo','0')=='0','actual codegen differs')
            with z.open(PREFIX+'owner-oracle.elf') as f:elf_size,elf_hash=digest(f)
            with z.open(PREFIX+'owner-oracle.elf') as f:header=f.read(64)
            require(header[:4]==b'\x7fELF' and header[4:6]==b'\x02\x01' and int.from_bytes(header[18:20],'little')==62,'uploaded body is not x86_64 Linux ELF')
            require(elf_size==receipt['test_binary']['bytes'] and elf_hash==receipt['test_binary']['sha256'],'actual uploaded ELF differs from executed identity receipt')
            for name in ('list','exact'):require(commands[name]['argv'][0].endswith('/owner-oracle.elf'),'command did not use retained ELF')
            listing=read('list.stdout').decode().splitlines();require(listing.count(EXACT+': test')==1,'actual list lacks unique exact')
            stdout=read('exact.stdout').decode()
            require(re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$',stdout,re.M)==[(EXACT,'ok')],'named exact did not pass once')
            require(re.findall(r'^running (\d+) tests?$',stdout,re.M)==['1'],'actual test count differs')
            summaries=re.findall(r'^test result: (.*)$',stdout,re.M)
            require(len(summaries)==1 and summaries[0].startswith('ok. 1 passed; 0 failed; 0 ignored; 0 measured; 126 filtered out;'),'exact summary differs')
            records=re.findall(r'^completion-owner-observation (.+)$',stdout,re.M);require(len(records)==1,'actual observation missing/duplicate')
            trace=json.loads(records[0]);require(trace==receipt['actual_owner_observations'] and len(trace)==12,'actual trace/receipt differs')
            # Independently require the observed owner trace, including causal order.
            expected_trace=[{'event':'claim','attempt':1,'busy':False},{'event':'dispatched','slot':2,'pending':1},
                {'event':'worker_before','task':1,'slot':2},{'event':'claim','attempt':2,'busy':True},
                {'event':'published','slot':2,'busy':False},{'event':'dispatched','slot':3,'pending':2},
                {'event':'worker_before','task':2,'slot':3},{'event':'published','slot':3,'busy':False},
                {'event':'taken','pending':2,'slots':[2,3]},{'event':'consumed','slot':2,'pending':1},
                {'event':'consumed','slot':3,'pending':0},{'event':'drained','pending':0,'occupied':[2,3],'free':[]}]
            require(trace==expected_trace,'actual observed scheduling/slot/count trace differs')
            result.update(valid=True,checks=checks,archive={'bytes':size,'sha256':sha},inventory_files_rehashed=len(inventory),
                raw_command_logs_rehashed=22,commands=11,Cargo_artifacts=len(artifacts),Cargo_JSON_messages=len(messages),verbose_build_script_lines=len(verbose),
                tree=commit['tree'],ELF={'bytes':elf_size,'sha256':elf_hash,'body_locally_rehashed':True},listed_tests=receipt['listed_tests'],exact=EXACT,
                actual_observations=trace,features=features,profile={'opt_level':3,'lto':'off','debuginfo':0,'codegen_units':128},
                public_dialogue_scope='Real EVAL/PING/SET/GET/QUIT/EOF, Permit and Arc assertions ran in exact source; no per-reply raw dialogue log was emitted.',
                correctness_scope='One Memory two-peer actual-owner batch2 schedule; no new panic/rejection/persistence coverage, no performance claim, not original e87/d5 performance ELF.')
    except Exception as error:result.update(valid=False,checks=checks,errors=[repr(error)])
    return result


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo',type=Path,required=True)
    parser.add_argument('--archive',type=Path,required=True)
    parser.add_argument('--provenance-dir',type=Path,default=Path(__file__).resolve().parent)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    REPO,ZIP,HERE=args.repo.resolve(),args.archive.resolve(),args.provenance_dir.resolve()
    result=audit()
    result['source_reference']=REMOTE
    args.output.write_text(json.dumps(result,indent=2,sort_keys=True)+'\n')
    print(json.dumps({k:result.get(k) for k in ('valid','checks','errors','archive','ELF','Cargo_artifacts','raw_command_logs_rehashed','correctness_scope')},sort_keys=True))
    raise SystemExit(0 if result['valid'] else 1)

import datetime, hashlib, json, pathlib, subprocess
BASE=pathlib.Path('/workspace/scratch/cc4c10fe9090/nazo-state/research/round2-math-foundations')
OUT=pathlib.Path('/workspace/scratch/cc4c10fe9090/origin-witness-review-work')
BINARY=BASE/'prototype/target/release/origin'
def sha(p): return hashlib.sha256(p.read_bytes()).hexdigest()
report={'utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'tiny CLI controls plus CNF exports only; no open-instance solving','sources':{},'runs':[]}
for relative in ['prototype/src/origin.rs','run_origin.py','prototype/Cargo.lock','prototype/Cargo.toml','prototype/target/release/origin']:
    p=BASE/relative
    report['sources'][relative]={'bytes':p.stat().st_size,'sha256':sha(p)}
def run(name,args,expected):
    command=[str(BINARY),*map(str,args)]
    p=subprocess.run(command,capture_output=True,text=True,timeout=15)
    (OUT/(name+'.stdout')).write_text(p.stdout)
    (OUT/(name+'.stderr')).write_text(p.stderr)
    report['runs'].append({'name':name,'command':command,'exit_code':p.returncode,'expected_zero':expected==0})
    assert (p.returncode==0)==(expected==0),(name,p.returncode,p.stderr)
    return p
positive=OUT/'tiny-positive.json'
negative=OUT/'tiny-negative.json'
run('positive-witness',['witness',2,1,0,positive,'canonical'],0)
run('positive-check',['check',positive],0)
run('negative-witness',['witness',2,3,0,negative,'canonical'],0)
run('negative-check',['check',negative],1)
a=json.loads(positive.read_text()); b=json.loads(negative.read_text())
assert a['classification']=='finite_feasible_witness_verified'
assert a['verification']['verified'] is True
assert b['classification']=='solver_reported_unsat_without_certificate_no_verdict'
assert b['accepted_mathematical_verdict'] is False
assert a['negative_proof_enabled'] is False and b['negative_proof_enabled'] is False
assert not positive.with_suffix('.proof').exists() and not negative.with_suffix('.proof').exists()
report['controls']={'positive':a,'negative':b,'witness_modes_created_no_proof':True}
for i in [1,2]:
    target=OUT/f'target-export-{i}.cnf'
    r=run(f'target-export-{i}',['cnf',4,4,1,target,'canonical'],0)
    report.setdefault('exports',[]).append({'file':target.name,'bytes':target.stat().st_size,'sha256':sha(target),'counts':json.loads(r.stdout)})
first=(OUT/'target-export-1.cnf').read_text().splitlines()
assert first[0]=='p cnf 3393 31579'
clauses=[[int(x) for x in line.split()] for line in first[1:]]
assert len(clauses)==31579
assert all(c and c[-1]==0 and all(0<abs(x)<=3393 for x in c[:-1]) for c in clauses)
assert report['exports'][0]['sha256']==report['exports'][1]['sha256']
report['cnf_syntax_verified']={'variables':3393,'clauses':31579,'all_literals_in_range':True,'identical_repeated_bytes':True}
run('invalid-option',['witness',2,1,0,OUT/'invalid.json','not-canonical'],1)
assert not (OUT/'invalid.json').exists()
report['artifacts']={p.name:{'bytes':p.stat().st_size,'sha256':sha(p)} for p in sorted(OUT.iterdir()) if p.is_file() and p.name!='verification-results.json'}
(OUT/'verification-results.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({'runs':len(report['runs']),'positive':a['classification'],'positive_states':a['verification']['selected_states'],'positive_obligations':a['verification']['operations_verified'],'negative':b['classification'],'negative_check_rejected':True,'target_export':report['exports'][0]},indent=2))

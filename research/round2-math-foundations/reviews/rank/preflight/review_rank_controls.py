import hashlib,itertools,json,pathlib,subprocess,datetime
ROOT=pathlib.Path(__file__).resolve().parents[1]
OUT=ROOT/'validation'
BINARY=ROOT/'target/release/origin'
report={'utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'tiny original/rank controls and pure m4 CNF export; no m4 SAT solving','runs':[]}
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def run(name,args,success=True,contains=None):
    cmd=[str(BINARY),*map(str,args)]
    p=subprocess.run(cmd,capture_output=True,text=True,timeout=15)
    (OUT/(name+'.stdout')).write_text(p.stdout);(OUT/(name+'.stderr')).write_text(p.stderr)
    report['runs'].append({'name':name,'command':cmd,'exit_code':p.returncode,'expected_success':success})
    assert (p.returncode==0)==success,(name,p.returncode,p.stderr)
    if contains:assert contains in p.stderr,(name,p.stderr)
    return p
positive=OUT/'original-positive.json'
run('original-positive',['witness',2,1,0,positive,'canonical'])
run('original-positive-check',['check',positive])
p=json.loads(positive.read_text());assert p['classification']=='finite_feasible_witness_verified'
negative=OUT/'rank-negative-unproved.json'
run('rank-negative-unproved',['rank-witness',2,2,0,negative,'canonical'])
n=json.loads(negative.read_text());assert n['classification']=='solver_reported_unsat_without_certificate_no_verdict'
assert n['accepted_mathematical_verdict'] is False
assert not negative.with_suffix('.proof').exists()
run('rank-negative-unproved-check',['check',negative],False,'does not contain a completed finite certificate')
proofcase=OUT/'rank-negative-proved.json'
run('rank-negative-proved',['rank-solve',2,2,0,proofcase,'canonical'])
nproof=json.loads(proofcase.read_text());assert nproof['classification']=='rank_equivariant_unsat_with_checked_proof'
assert nproof['verification']['checked_empty_clause'] is True
run('rank-negative-proved-check',['check',proofcase])
for kind in ['wrong-scope','wrong-class']:
    mutant=json.loads(proofcase.read_text())
    if kind=='wrong-scope':mutant['model']['representation']='finite_alphabet'
    else:mutant['classification']='finite_unsat_with_checked_proof'
    f=OUT/(kind+'.json');f.write_text(json.dumps(mutant)+'\n')
    run(kind,['check',f],False,'does not contain a completed finite certificate')
nonclosed={'model':{'slots':2,'residues':2,'moves':0,'representation':'uniform_rank_equivariant'},'classification':'rank_equivariant_feasible_witness_verified','selected_states':[[-1,-1]]}
f=OUT/'nonclosed-rank-positive.json';f.write_text(json.dumps(nonclosed)+'\n')
run('nonclosed-rank-positive',['check',f],False,'closure failure')
run('rank-wrong-universe',['rank-cnf',4,3,1,OUT/'bad-universe.cnf','canonical'],False,'rank model requires u=m')
assert not (OUT/'bad-universe.cnf').exists()
for mode,name in [('cnf','original-m4'),('rank-cnf','rank-m4-1'),('rank-cnf','rank-m4-2')]:
    r=run(name,[mode,4,4,1,OUT/(name+'.cnf'),'canonical'])
    report.setdefault('exports',{})[name]={'counts':json.loads(r.stdout),'sha256':sha(OUT/(name+'.cnf')),'bytes':(OUT/(name+'.cnf')).stat().st_size}
assert report['exports']['original-m4']['sha256']=='0c51dc6c378f26187076d9ebddf2ff2a6d60f80d41d991b1461909df11e22cce'
assert report['exports']['rank-m4-1']['sha256']==report['exports']['rank-m4-2']['sha256']
def norm(s):
    rank={q:i for i,q in enumerate(sorted({k//2 for k in s if k>=0}))}
    return tuple(-1 if k<0 else 2*rank[k//2]+k%2 for k in s)
# Product order independently reconstructs the baseline recursion's variable IDs.
concrete=[s for s in itertools.product([-1,*range(8)],repeat=4) if len([k for k in s if k>=0])==len({k for k in s if k>=0})]
shapes=sorted({norm(s) for s in concrete});index={s:i+1 for i,s in enumerate(shapes)}
assert len(concrete)==3393 and len(shapes)==1053
mapping=[index[norm(s)] for s in concrete]
original=(OUT/'original-m4.cnf').read_text().splitlines()
ranked=(OUT/'rank-m4-1.cnf').read_text().splitlines()
assert original[0]=='p cnf 3393 31579' and ranked[0]=='p cnf 1053 31579'
assert len(original)==len(ranked)==31580
for before,after in zip(original[1:],ranked[1:]):
    lits=[int(x) for x in before.split()]
    expected=[(1 if lit>0 else -1)*mapping[abs(lit)-1] if lit else 0 for lit in lits]
    assert [int(x) for x in after.split()]==expected
report['literal_substitution_check']={'all_clauses_checked':31579,'clause_order_preserved':True,'literal_order_and_polarity_preserved':True,'variables_before':3393,'variables_after':1053,'no_deduplication':True}
report['positive_control']=p
report['rank_negative_control']=nproof
report['no_positive_rank_anchor_claimed']=True
report['hashes']={name:sha(ROOT/name) for name in ['src/origin.rs','Cargo.toml','Cargo.lock','target/release/origin']}
report['artifacts']={f.name:{'bytes':f.stat().st_size,'sha256':sha(f)} for f in sorted(OUT.iterdir()) if f.is_file() and f.name!='control-results.json'}
(OUT/'control-results.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({'runs':len(report['runs']),'original_positive_states':p['verification']['selected_states'],'rank_negative_proof_bytes':proofcase.with_suffix('.proof').stat().st_size,'rank_negative_proof_checked_steps':nproof['verification']['checked_steps'],'rank_formula':report['exports']['rank-m4-1'],'all_substituted_clauses_checked':31579,'no_open_search':True,'hashes':report['hashes']},indent=2))

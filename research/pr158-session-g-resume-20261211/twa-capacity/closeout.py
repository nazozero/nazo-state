from pathlib import Path
import json,statistics,hashlib
p=Path(__file__).resolve().parent
metrics=['commands_per_second','cpu_ns_per_command','p99_us','rss_kib','pss_kib']
reports=[]
def bounds(w,n):
    if w in ['kv-set','hll-refresh']:return 1024*1024,256
    if w=='topk-collision-high':return 1024*1024,512
    if w in ['ts-upsert-regular','ts-upsert-irregular'] and n==32:return 1024*1024,32*1024
    if w.startswith('hll-'):
        e={'hll-cached-dense':4096,'hll-pfadd-existing':4096,'hll-cached-sparse':128,'hll-refresh':1,'hll-missing':0}[w]
        return ((e+13)//14+6)*20000,60000 if w=='hll-refresh' else 0
    if w.startswith('kv-'):return 8192,0
    if w.startswith('ts-'):
        s=n*8192+16*n*(n+1)
        if '-append-' in w:return s+8192,s+8192
        if '-upsert-' in w:return s,2*min(8,n)*(8192+32*n)
        return s,0
    width=256 if w=='topk-matched' else 1
    frame=4096+width*4*8
    return 3*frame,frame*(2 if w=='topk-decay-one' else 1)
for name in ['twa-full','capacity-full']:
    r=json.loads((p/(name+'.full-review.json')).read_text());checks=0
    for c in r['cells']:
        for row in c['observations']:
            s,b=bounds(row['workload'],row['points'])
            assert (row['wal_setup_bound'],row['wal_bound_per_batch'])==(s,b),(name,row['workload'],row['points'])
            assert row['wal_bound_profile']=='source-v1'
            declared_maximum=1 if c['kind']=='smoke' else 100000000
            maximum=declared_maximum if row['mode']=='memory' or b==0 else min(declared_maximum,max(1,(512*1024*1024-s-4*b)//b))
            assert row['maximum_samples']==maximum,(name,row['workload'],row['maximum_samples'],maximum)
            checks+=3
    cells=[]
    for c in r['cells']:
        if c['kind']!='AB':continue
        item={k:c[k] for k in ['name','surface','mode','workload','regressions_beyond_declared_tolerance','raw_jsonl_sha256']}
        item['ratios']={k:c['recomputed']['paired_medians'][k] for k in metrics}
        item['all_pair_ratios']={k:c['recomputed']['ratios'][k] for k in metrics}
        item['absolute_medians']={k:{role:statistics.median(x[k] for x in c['observations'] if x['role']==role) for role in ['control','candidate']} for k in metrics}
        cells.append(item)
    reports.append({'name':name,'artifact':{k:r[k] for k in ['archive_sha256','archive_bytes','github_run_id','github_artifact_id']},'status':r['experiment_status_preserved'],'recomputation_checks':r['verification_checks'],'supplementary_source_v1_bound_checks':checks,'totals':r['totals'],'reopens_by_actual_source':{k:v['count'] for k,v in r['all_workload_reopens_by_actual_source'].items()},'untimed_ack_controls':len(r['generic_acknowledged_reopen_controls']),'inconclusive':r['missing_ab_due_to_actual_aa'],'cells':cells,'verdict':'Hold pending memory regression closure'+(' and seven declared inconclusive cells' if name=='capacity-full' else ''),'integrated_at_a_142825b2':False})
out={'schema':'pr158.session-g.twa-capacity.closeout.v1','reviewed_utc':'2026-12-11','baseline':'3207c15d75d926846fde6d3e368d4de81a4dca3d','study_head':'9200740bb0ca24f23b8b12785895952c17dc5edb','source_checks':'Inherited frozen product patch hashes, complete manifest/receipts, actual Cargo feature/fresh/profile records; all source recipes inspected. No Gorilla hunk in either selected recipe.','profile':'Rust1.100.0 O3 LTO-off debug0 CGU128 full service features','limitations':['Artifact excludes ELF bodies; original binary hash-to-row links verified, downloaded ELF bytes cannot be rehashed.','Four pairs on one VM per candidate; P99 is batch histogram, cloud co-tenancy cannot be ruled out.','TCP CPU is server-only; client CPU not measured.','Reopen evidence is ACK/OS-process recovery, not physical power-loss proof.','A/A tolerance is predeclared; every failed A/A and omitted A/B retained. No cross-runner pooling.'],'reviewer_provenance':{'inherited_verifier_ref':'bceb59f22eb94c4c0f36d1e8df2430edec773412:research/pr158-session-g-results-20261211/review/verify.py','inherited_sha256':hashlib.sha256((p/'inherited_verify.py').read_bytes()).hexdigest(),'followup_verifier_sha256':hashlib.sha256((p/'followup_verify.py').read_bytes()).hexdigest(),'adaptation':'Compare summaries with exact null-preserving ratios introduced by the already declared CPU-zero smoke repair; no gate/rows/threshold changes. Original legacy-only reviewer rejected zero smoke denominator; retained as reviewer-contract mismatch, not product failure.'},'reports':reports}
(p/'twa-capacity-closeout.json').write_text(json.dumps(out,ensure_ascii=False,indent=2)+'\n')
print('verified',sum(x['recomputation_checks']+x['supplementary_source_v1_bound_checks'] for x in reports),'written',p/'twa-capacity-closeout.json')

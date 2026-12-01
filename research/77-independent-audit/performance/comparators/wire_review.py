"""Independent paired reconstruction of frozen W2/W3 from process records and raw sample bytes."""
import argparse
import array
import csv
from collections import defaultdict
import hashlib
import itertools
import json
from pathlib import Path
from statistics import median
import sys
import zlib

F='0fbfb64d49ff960214e28e863bb10d13472a161302a5a0a44e726d2b0b53f675'
STATIC='d7be8885f0ff03ee5726b43792f45dd200b08f628e1fa184f2fbfd52d5cc2d7c'
def sha(data):
    return hashlib.sha256(data).hexdigest()

def validate_block(path, panel, mode, phase, rep, refs, witness):
    raw=path.read_bytes()
    if not raw.endswith(b'\n'):return None
    rows=[json.loads(line) for line in raw.splitlines()]
    if not rows:return None
    env=rows[0]
    s=int(mode=='sync')
    w2=panel.startswith('W2')
    if panel=='W2-internal':
        order=['baseline','dynamic'][::(-1 if (rep-1+s)%2 else 1)]
    elif panel=='W2-external':
        order=list(tuple(itertools.permutations(('dynamic','redis','valkey')))[(rep-1+s)%6])
    else:
        names=dict(A='baseline',B='dynamic',C='redis',D='valkey')
        order=[names[x] for x in ('ABCD','BDAC','CADB','DCBA','ACDB','BDCA')[(rep-1+3*s+int(phase=='latency'))%6]]
    assert env['order']==order and env['record']=='env' and env['mode']==mode and env['round']==rep
    if panel!='W2-internal':
        assert env['refs_sha256']==refs['receipt_sha256']
    fails=[r for r in rows if r['record']=='failure']
    if fails:raise ValueError(str(fails))
    if {r['arm'] for r in rows if r['record']=='lifecycle'}!=set(order):return None
    identities={'dynamic':F,'baseline':STATIC,**{k:refs[k]['binary_sha256'] for k in ('redis','valkey')}}
    count=(2560 if s else 81920) if w2 else (100000 if phase=='latency' else 262144)
    depth=(1 if s else 32) if w2 else (1 if phase=='latency' else 32)
    if w2:
        cases=['mixed20','set'] if rep%2==0 else ['set','mixed20']
    else:
        cases=['get1','exists1','two']; shift=(rep-1)%3
        cases=cases[shift:]+cases[:shift]
    values={}
    for index,arm in enumerate(order):
        records=[r for r in rows if r.get('arm')==arm]
        spawn,=[r for r in records if r['record']=='spawn']
        assert spawn['actual_elf_sha256']==identities[arm]
        if arm in ['redis','valkey']:
            conf=spawn['config']
            assert conf['appendonly']==('yes' if s else 'no') and conf['save']==''
            assert conf['io-threads']=='1' and conf['maxmemory']=='0' and conf['maxmemory-policy']=='noeviction'
            assert conf['auto-aof-rewrite-percentage']=='0'
            if s:assert conf['appendfsync']=='always' and conf['no-appendfsync-on-rewrite']=='no'
        reopened=[r for r in records if r['record']=='clean_reopen']
        assert len(reopened)==s
        if s:
            assert reopened[0]['verified_keys']==(32 if w2 else 128)
            if w2:assert reopened[0]['final_values_sha256']==sha(bytes([1])*(32*64))
        measured=[r for r in records if r['record']==phase]
        assert [r['case'] for r in measured]==cases
        for r in measured:
            case=r['case']
            assert r['offered']==r['completed']==count and r['oracle_errors']==0 and r['depth']==depth
            assert all(r[k]>0 for k in ['elapsed_ns','client_cpu_ns','server_cpu_ns'])
            if w2:
                assert r['writes']==(count if case=='set' else count//5) and r['reads']+r['writes']==count and r['verified_keys']==32
            else:
                assert r['ops']==count
            v={'throughput':count*1e9/r['elapsed_ns'],'server_cpu':r['server_cpu_ns']/count,
               'client_cpu':r['client_cpu_ns']/count,'total_cpu':(r['server_cpu_ns']+r['client_cpu_ns'])/count}
            for who in ['client','server']:
                for when in ['before','after']:
                    stat=r[(who+'_'+when) if w2 else ('rss_pss_'+who+'_'+when)]
                    assert stat['allowed_cpus']==([7] if who=='server' else [8])
                    for field in ['rss_kib','pss_kib']:
                        v['_'.join([who,field,when])]=stat[field]
                    if who=='server' and when=='after':v['server_process_hwm_kib']=stat['vmhwm_kib']
            if phase=='latency':
                payload=(path.parent/r['raw_file']).read_bytes()
                assert sha(payload)==r['stored_sha256']
                data=zlib.decompress(payload)
                assert sha(data)==r['raw_sha256'] and len(data)==8*count and count>=100000
                a=array.array('Q');a.frombytes(data)
                if sys.byteorder!='little':a.byteswap()
                dist=sorted(a)
                for field,rank in [('95',95_000),('99',99_000),('99.9',99_900)]:
                    v['rtt_p'+field]=dist[rank-1]
                    assert v['rtt_p'+field]==r['rtt_p'+field+'_ns']
                assert dist[-1]==r['max_ns']
                witness.append({'file':r['raw_file'],'payload_sha256':sha(data),'n':count})
            values[(arm,case)]=v
    return values,sha(raw)

def review(source,output):
    refs=json.loads((Path(__file__).parent/'references.json').read_text())
    w=source/'wire';audit={};ratios=defaultdict(dict);witness=[]
    for p in ['W2-internal','W2-external','W3']:
        reads=p=='W3';files={}
        for rep,mode,phase in itertools.product(range(1,7),['memory','sync'],['capacity','latency'] if reads else ['capacity']):
            name=f'r{rep}-{mode}-{phase}.jsonl' if reads else f'{p.split("-")[1]}-r{rep}-{mode}.jsonl'
            path=w/('reads' if reads else 'writes')/name
            if not path.exists():files[name]={'status':'missing'};continue
            try: block=validate_block(path,p,mode,phase,rep,refs,witness)
            except (AssertionError,KeyError,ValueError) as e:
                files[name]={'status':'failed','error':repr(e),'sha256':sha(path.read_bytes())};continue
            if block is None:files[name]={'status':'partial'};continue
            values,digest=block;files[name]={'status':'complete','sha256':digest}
            for (arm,case),measure in values.items():
                if arm=='dynamic':continue
                for metric,v in measure.items():
                    ratios[(p,mode,phase,case,arm,metric)][rep]=values[('dynamic',case)][metric]/v
        audit[p]=files
    out=[]
    for (panel,mode,phase,case,ref,metric),v in sorted(ratios.items()):
        threshold=.95 if metric=='throughput' else 1.10 if metric.startswith('rtt_p') else 1.05
        adverse=lambda x: x<threshold if metric=='throughput' else x>threshold
        eligible=len(v)==6
        out.append({'panel':panel,'mode':mode,'phase':phase,'case':case,'reference':ref,'metric':metric,
                    'pairs':len(v),'planned_complete':eligible,
                    'paired_median':round(median(v.values()),6) if eligible else '',
                    'review':adverse(median(v.values())) if eligible else '',
                    'adverse_reps':','.join(str(r) for r,x in sorted(v.items()) if adverse(x)),
                    **{'r'+str(i):round(v[i],6) if i in v else '' for i in range(1,7)}})
    with (output/'paired.csv').open('w') as f:
        fields=list(out[0]) if out else ['panel','mode','phase','case','reference','metric','pairs']
        writer=csv.DictWriter(f,fieldnames=fields);writer.writeheader();writer.writerows(out)
    (output/'blocks.json').write_text(json.dumps(audit,indent=2)+'\n')
    (output/'sample-identities.json').write_text(json.dumps(witness,indent=2)+'\n')
    print({p:{s:sum(v['status']==s for v in fs.values()) for s in ('complete','partial','missing','failed')} for p,fs in audit.items()})

if __name__=='__main__':
    cli=argparse.ArgumentParser(description=__doc__);cli.add_argument('u_root',type=Path);cli.add_argument('output',type=Path)
    o=cli.parse_args();review(o.u_root,o.output)

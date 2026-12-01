"""Run paired processes. Arguments: executable directory, output directory, phase."""
import csv
import fcntl
import hashlib
import itertools
import json
from pathlib import Path
import random
import subprocess
import sys

bin_dir, output = map(Path, sys.argv[1:3])
phase = sys.argv[3]
output.mkdir(parents=True, exist_ok=True)
finite = {'insert', 'growth', 'delete', 'getdel', 'nx_miss', 'persist'}
panel = 'read owned miss exists insert growth replace delete getdel nx_hit nx_miss incr rmw mget4 batch4 atomic4 ttlset ttl renew persist mix20 mix50'.split()
cells = []
if phase == 'primary':
    for threads in (1, 4):
        for op in ('getdel', 'delete'):
            for stride in (0, 4):
                cells.append((threads, op, 'central', stride))
    rounds = 6
elif phase == 'lifetime':
    for prod in ('central', 'same', 'rotate'):
        for op in ('getdel','hold','delete'):
            for stride in (0, 4):
                cells.append((4, op, prod, stride))
    rounds = 5
elif phase == 'native':
    cells = [(4,'native_atomic','central',q) for q in (0,8)]
    rounds = 3
elif phase == 'panel':
    for op in panel:
        if op not in ('getdel','delete'):
            for stride in (0, 1 if op == 'atomic4' else 4 if op in finite or op=='batch4' else 8):
                cells.append((4,op,'central',stride))
    rounds = 3
else:
    raise ValueError(phase)
output_file = output/(phase+'.csv')
done = set()
if output_file.exists():
    with output_file.open() as prev:
        for r in csv.DictReader(prev):
            done.add(r['id'])
sha = {name:hashlib.file_digest((bin_dir/name).open('rb'),'sha256').hexdigest()
       for name in ('stock','direct','lifetime-stock')}
with output_file.open('a') as out, open('/tmp/nazo-state-round5-timing.lock','a') as lock:
    wrote_header = bool(done)
    for rep in range(rounds):
        shuffled = cells.copy()
        random.Random(0x71f42 + rep).shuffle(shuffled)
        for threads,op,prod,stride in shuffled:
            arms = ['B','D','K']
            if phase == 'lifetime': arms=['B','K']
            if phase == 'native': arms=['B','D']
            elif phase == 'primary' and threads==4 and op=='getdel': arms.append('KD')
            if len(arms)==3:
                arms=list(itertools.permutations(arms))[rep % 6]
            else:
                offset=rep%len(arms)
                arms=arms[offset:]+arms[:offset]
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for arm in arms:
                    ident=f'{rep}-{threads}-{op}-{prod}-{stride}-{arm}'
                    if ident in done: continue
                    name = 'direct' if arm in ('D','KD') else 'stock'
                    engine = 'kevy' if arm in ('K','KD') else 'nazo'
                    pins=','.join(str(v+1) for v in range(threads))
                    n=524288 if op in finite or op in ('batch4','hold') else 131072 if op=='atomic4' else 1048576
                    keys=524288 if op in finite or op=='hold' else 65536
                    if phase=='lifetime':
                        name='lifetime-stock'
                        cmd=[bin_dir/name,engine,op,prod,str(n),str(stride),pins,'0']
                    else:
                        cmd=['taskset','-c','0',bin_dir/name,engine,op,str(threads),str(keys),'64',
                             str(n//threads),str(stride),'uniform',str(0x66f000+rep),pins,'256','-','0']
                    a=json.loads(subprocess.check_output(cmd,timeout=75))
                    row=dict(id=ident,rep=rep,t=threads,op=op,producer=prod,stride=stride,arm=arm,n=n,elf=sha[name])
                    if phase=='lifetime':
                        assert a['verified']==a['n']==n
                        wall=a['wall_full_ns']; pc=a['process_ns']; wc=a['worker_full_ns']
                        row.update(inner_worker_ns=a['worker_inner_ns'], inner_wall_ns=a['wall_inner_ns'])
                        rss=max(a[p]['rss_kib'] for p in ('before','after'))
                        pss=max(a[p]['pss_kib'] for p in ('before','after'))
                        q=a
                    else:
                        assert a['errors']==0 and a['oracle_passed'] and a['operations']==n
                        wall=a['wall_ns']; pc=a['cpu_ns']; wc=a['worker_cpu_ns']
                        rss=a['peak']['rss_kib']; pss=a['peak']['pss_kib']; q=a['api']
                    assert pc>0 and wc>0 and wall>0 and rss>0 and pss>0
                    assert q['samples']==(n//stride if stride else 0)
                    if stride: assert q['samples']>=100000 and 0<q['p95']<=q['p99']<=q['p999']
                    row.update(wall_ns=wall,process_ns=pc,worker_ns=wc,rss_kib=rss,pss_kib=pss,
                               samples=q['samples'],**{p:q[p] if stride else '' for p in ('p95','p99','p999')})
                    w=csv.DictWriter(out,fieldnames=list(row))
                    if not wrote_header: w.writeheader(); wrote_header=True
                    w.writerow(row); out.flush()
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
        print(phase, rep+1, flush=True)

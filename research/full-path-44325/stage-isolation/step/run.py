import itertools, json, os, subprocess, time
from pathlib import Path
from struct import iter_unpack

root=Path(__file__).resolve().parent
with (root/'trace-summary.jsonl').open('x',buffering=1) as out:
    for r,order in enumerate(itertools.permutations(('main-a','candidate','main-b'))):
        for arm in order:
            path=root/f'{r}-{arm}'
            path.mkdir()
            meta=dict(os.environ,NSTATE_STEP_TRACE=str(path/'steps.bin'))
            with subprocess.Popen(['taskset','-c','0',str(root/arm),'127.0.0.1:0','2'],stdout=subprocess.PIPE,text=True,env=meta) as p:
                try:
                    top=p.stdout.readline().strip()
                    assert top.startswith('127.0.0.1:'),top
                    meta=dict(os.environ,NSTATE_CLIENT_TRACE=str(path/'client.bin'))
                    j=json.loads(subprocess.check_output([str(root/'client'),top.rsplit(':',1)[1],'100000','25000','0','524288'],env=meta,timeout=30))
                    assert j['small']==100000 and j['cycles']==0
                    t=time.monotonic()+5
                    while not (path/'steps.ready').exists() and time.monotonic()<t: time.sleep(.02)
                    assert (path/'steps.ready').exists()
                finally:
                    p.kill(); p.wait(timeout=5)
            steps=list(iter_unpack('<QQQ',(path/'steps.bin').read_bytes()))
            raw=list(iter_unpack('<QQQ',(path/'client.bin').read_bytes()))
            assert len(raw)==100000 and steps[0][0]<raw[0][0] and raw[-1][2]<steps[-1][1]
            assert all(a<=b and c<=b-a for a,b,c in steps)
            assert all(l[1]<=r[0] for l,r in zip(steps,steps[1:]))
            assert all(d<=s<=e for d,s,e in raw)
            import bisect, statistics
            ends=[b for _,b,_ in steps]
            tail=sorted(raw,key=lambda x:x[2]-x[0])[-100:]
            cover=[]; cpu=[]; presend=[]
            for due,sent,end in tail:
                a=bisect.bisect_right(ends,sent)
                active_wall=active_cpu=0
                for i in range(a,len(steps)):
                    begin,finish,thread=steps[i]
                    if begin>=end:break
                    active_wall+=max(0,min(finish,end)-max(begin,sent))
                    active_cpu+=thread
                whole=end-due
                cover.append(active_wall/whole)
                cpu.append(min(whole,active_cpu)/whole)
                presend.append((sent-due)/whole)
            print(json.dumps(dict(round=r,arm=arm,steps=len(steps),samples=len(raw),
                schedule_p999_ns=j['scheduled'][-1], send_p999_ns=j['send'][-1],
                worst100_server_step_wall_fraction_median=statistics.median(cover),
                worst100_server_step_cpu_upper_fraction_median=statistics.median(cpu),
                worst100_presend_fraction_median=statistics.median(presend))),file=out)

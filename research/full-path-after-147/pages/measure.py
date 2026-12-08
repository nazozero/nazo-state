import csv,itertools,os,pathlib,resource,statistics,subprocess,sys
bin=sys.argv[1]
rows=[]; cols=['ns','p99','faults','before','idle','lazy','released','cpu_ms']
with open('page-windows.csv','w',buffering=1) as out:
    w=csv.writer(out);w.writerow(['round','arm','width','burst','clients','cycles']+cols)
    for r in range(6):
        modes=['drop','keep','lazy','discard'];modes=modes[r%4:]+modes[:r%4]
        if r%2:modes.reverse()
        for width,burst,clients,cycles in [(524288,1,1,320),(524288,8,1,192),(524288,1,16,96),(16384,8,1,512)]:
            for arm in modes:
                clock=lambda:sum(resource.getrusage(resource.RUSAGE_CHILDREN)[:2])*1000
                t=clock()
                raw=subprocess.check_output(['taskset','-c',str(min(os.sched_getaffinity(0))),bin,arm,*map(str,[width,burst,clients,cycles])],text=True)
                vals=[int(n) for n in raw.strip().split(',')]+[clock()-t];w.writerow([r,arm,width,burst,clients,cycles,*vals]);rows.append((r,arm,width,burst,clients,dict(zip(cols,vals))))
for case in dict.fromkeys(x[2:5] for x in rows):
    for arm in ('drop','keep','lazy','discard'):
        g=[x for x in rows if x[2:5]==case and x[1]==arm]
        comp=[x for x in rows if x[2:5]==case and x[1]=='drop']
        print('PAGE_RESULT',*case,arm, 'time,cpu,p99 vs drop',*[round(statistics.median(x[-1][c]/y[-1][c] for x,y in zip(g,comp)),3) for c in ('ns','cpu_ms','p99')], 'median faults/idle-increase/lazy/after-drop-KiB',*[statistics.median(x[-1][c]-(x[-1]['before'] if c in ('idle','released') else 0) for x in g) for c in ('faults','idle','lazy','released')],flush=True)

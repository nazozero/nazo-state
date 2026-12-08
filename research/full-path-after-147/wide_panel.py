import csv, itertools, os, pathlib, statistics, subprocess, sys, time, resource
root=pathlib.Path(sys.argv[1])
cpu=min(os.sched_getaffinity(0))
columns=['put_ns','pss_kib','read_ns','p99_ns','take_ns','total_cpu_s']
rows=[]
with open('wide-windows.csv','w',buffering=1) as out:
    wr=csv.DictWriter(out,fieldnames=['round','arm','rows','width','key']+columns)
    wr.writeheader()
    for index,order in enumerate(('AXB','BXA','XBA','ABX','BAX','XAB')):
        for width,key in [(64,8),(64,16),(64,0),(96,8),(48,16)]:
            for arm in order:
                p=root/('A' if arm=='X' else arm)
                clock=lambda: sum(resource.getrusage(resource.RUSAGE_CHILDREN)[:2])
                t=clock()
                data=subprocess.check_output(['taskset','-c',str(cpu),str(p),'1048576',str(width),str(key)],text=True)
                vals=[int(x) for x in data.strip().split(',')]+[clock()-t]
                row=dict(round=index,arm=arm,rows=1048576,width=width,key=key,**dict(zip(columns,vals)))
                wr.writerow(row); rows.append(row)
for width,key in sorted({(r['width'],r['key']) for r in rows}):
    group=[r for r in rows if r['width']==width and r['key']==key]
    result={}
    for col in columns:
        ratios=[]; control=[]
        for i in range(6):
            v={r['arm']:r[col] for r in group if r['round']==i}
            ratios.append(v['B']/(v['A']*v['X'])**.5);control.append(v['X']/v['A'])
        result[col]=[round(statistics.median(ratios),4),round(statistics.median(control),4),sum(x<1 for x in ratios)]
    print('WIDE_RESULT',width,key,result,flush=True)

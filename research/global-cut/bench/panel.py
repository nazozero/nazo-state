import hashlib,json,os,platform,shutil,subprocess,sys,tempfile,time
from pathlib import Path
p=Path(__file__).resolve().parent
host=sys.argv[1]
arms=['combined','local','aof_fence','aof_snapshot']
sha={a:hashlib.sha256((p/a).read_bytes()).hexdigest() for a in arms}
host_offset={'0js':0,'78t':1,'bad':2}[host]
aff=sorted(os.sched_getaffinity(0))
os.sched_setaffinity(0,aff[:5])
env={'host':host,'available':aff,'pinned':sorted(os.sched_getaffinity(0)),'kernel':platform.platform(),
     'fs':subprocess.check_output(['stat','-f','-c','%T',str(p)],text=True).strip(),
     'cpu':next(l.strip() for l in Path('/proc/cpuinfo').read_text().splitlines() if l.startswith('model name')),
     'cpu_quota':Path('/sys/fs/cgroup/cpu/cpu.cfs_quota_us').read_text().strip() if Path('/sys/fs/cgroup/cpu/cpu.cfs_quota_us').exists() else None}
(p/'env.json').write_text(json.dumps(env,indent=2)+'\n')
with (p/'raw.jsonl').open('x', buffering=1) as f:
    for load, repeats, rounds, steps, threshold in [('dispersed',4,8,1024,512*1024),('sparse',1,8,8,64*1024)]:
        for pair in range(repeats):
            seed=91111+17*pair
            for timed in [False,True]:
                shift=(host_offset+pair+int(timed)*2)%len(arms)
                order=arms[shift:]+arms[:shift]
                for pos,arm in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=p) as d:
                        args=[str(p/arm),d+'/db','8','4096','4096','4096','4',str(rounds),str(steps),str(seed),str(timed).lower()]
                        start=time.time_ns()
                        out=subprocess.run(args,env=dict(os.environ,PANEL_ROTATION_BYTES=str(threshold)),capture_output=True,text=True)
                        row=dict(host=host,workload=load,arm=arm,pair=pair,position=pos,seed=seed,timed=timed,threshold=threshold,
                                 sha256=sha[arm],returncode=out.returncode,start_ns=start,args=args[2:])
                        if out.returncode: row.update(stdout=out.stdout,stderr=out.stderr)
                        else: row['metrics']={k:int(v) for k,v in [line.split('\t') for line in out.stdout.splitlines()]}
                        print(json.dumps(row,separators=(',',':')),file=f)
                        if out.returncode: raise RuntimeError(out.stderr)
                        m=row['metrics']
                        assert m['verified_live']==m['verified_live_reopen']==4096
                        if arm=='combined': assert m['verified_archive_reopen']==4096
                        if arm in ['combined','local']:
                            assert m['physical_rotations']>0 and m['pending_after_drain']==0

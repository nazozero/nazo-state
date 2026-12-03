"""Trace diagnostic process trees. Overlap is observed syscall lifetime, not physical device parallelism."""
import collections, json, os, pathlib, re, statistics, subprocess, tempfile
p=pathlib.Path(__file__).resolve().parent
for arm in ("fixed-sync","sync-kevy"):
    with tempfile.TemporaryDirectory(dir=p) as work:
        wd=pathlib.Path(work)
        cmd=["strace","-ff","-y","-qq","-ttt","-T","-o",str(wd/"calls"),"-e","trace=fsync,fdatasync",
             str(p/arm),str(wd/"db"),"8","256","256","4096","4","1","256","731777","false"]
        res=subprocess.run(cmd,capture_output=True,text=True,env=dict(os.environ,BYTE_PUT="bulk",PANEL_FINAL_ONLY="1",PANEL_READ_PERCENT="0",PANEL_ROTATION_BYTES=str(2**40)))
        assert res.returncode==0 and "verified_live_reopen\t256" in res.stdout,res.stderr
        names=collections.Counter(); intervals=[]
        for trace in wd.glob("calls.*"):
            for line in trace.read_text().splitlines():
                m=re.match(r'(\d+\.\d+)\s+(f(?:data)?sync)\(\d+<([^>]+)>\)\s+= 0 <(\d+\.\d+)>',line)
                if not m: continue
                filename=pathlib.Path(m[3]).name
                names[filename]+=1
                if filename=="state.wal" or filename.endswith(".aof"):
                    start=float(m[1]);dur=float(m[4])
                    intervals.append((start,start+dur))
        events=sorted([(a,1) for a,b in intervals]+[(b,-1) for a,b in intervals])
        active=high=0
        for ts,delta in events:active+=delta;high=max(high,active)
        print(json.dumps(dict(arm=arm,scope="full process including 256 seeds, 1024 confirmed 4 KiB overwrites, barriers and reopen",success_by_filename=names,
                              measured_wal_aof_syncs=len(intervals),maximum_overlapping_syscalls=high,
                              median_observed_sync_us=(round(statistics.median(b-a for a,b in intervals)*1e6,2) if intervals else None))))

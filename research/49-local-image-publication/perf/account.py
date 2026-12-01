"""Untimed accounting. Reuse the byte/sync and smaps_rollup probes pinned at d7391484."""
import argparse, csv, gzip, json, os, statistics, subprocess, tempfile
from pathlib import Path

p=argparse.ArgumentParser(description=__doc__)
p.add_argument("bin",type=Path); p.add_argument("work",type=Path)
p.add_argument("prior",type=Path,help="research/49-resident-checkpoint at d7391484")
p.add_argument("output",type=Path)
a=p.parse_args()
a.output.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory() as b, gzip.open(a.output/"account.log.gz","wt") as raw, (a.output/"account.csv").open("w",newline="") as dest:
    shim=Path(b)/"account.so"
    subprocess.run(["cc","-O2","-Wall","-Werror","-shared","-fPIC",a.prior/"account.c","-o",shim],check=True)
    writer=None
    for case in ["small","ttl","mixed"]:
        for arm in ["production","encoder","local"]:
            with tempfile.TemporaryDirectory(dir=a.work) as d:
                d=Path(d); db=d/"db"; phases=d/"phases.csv"
                r=subprocess.run([a.bin.resolve()/arm,db,case,phases],capture_output=True,text=True,
                            env=dict(os.environ,LD_PRELOAD=str(shim),S49_RATE="8000"))
                if r.returncode: raise ValueError((case,arm,r.stderr[-3000:]))
                raw.write(f"=== {case} {arm} ===\n{r.stderr}")
                ios=[s.split() for s in r.stderr.splitlines() if s.startswith("io ")]
                memory=[list(map(int,s.split()[1:])) for s in r.stderr.splitlines() if s.startswith("mem ")]
                def amount(op,target):
                    return sum(int(s[3]) for s in ios if s[1]==op and s[2]==target)
                def calls(op,target):
                    return sum(s[1]==op and s[2]==target for s in ios)
                assert len(memory)==(6 if case=="mixed" else 4)
                # Exactly one magic write and two writes per frame for this known write_frame,
                # and every intercepted file write in these accounting runs succeeds in full.
                header_writes = [s for s in ios if s[1:3]==["write","stage"]]
                stage_syncs=calls("fsync","stage")
                frames=(len(header_writes)-stage_syncs)//2
                assert 2*frames+stage_syncs==len(header_writes)
                row=dict(case=case,arm=arm,recovery_read_bytes=amount("read","wal"),stage_read_bytes=amount("read","stage"),
                         active_write_bytes=amount("write","wal"),stage_write_bytes=amount("write","stage"),
                         stage_frames=frames,base_frames=stage_syncs,suffix_frames=frames-stage_syncs,
                         fg_fdatasync=calls("fdatasync","wal"),stage_fsync=stage_syncs,wal_fsync=calls("fsync","wal"),
                         dir_fsync=calls("fsync","directory"),
                         max_joint_file_bytes=max(int(s[4]) for s in ios),
                         max_joint_alloc_bytes=max(int(s[5]) for s in ios),
                         at_sync_median_pss_kib=statistics.median(m[1] for m in memory),
                         at_sync_max_pss_kib=max(m[1] for m in memory),at_sync_max_rss_kib=max(m[0] for m in memory),
                         post_reopen_wal_bytes=(db/"state.wal").stat().st_size)
                assert row["recovery_read_bytes"]==row["post_reopen_wal_bytes"] and row["stage_read_bytes"]==0
                if writer is None: writer=csv.DictWriter(dest,fieldnames=list(row));writer.writeheader()
                writer.writerow(row)

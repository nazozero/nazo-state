from pathlib import Path
import csv, subprocess, tempfile, sys
allbin, gatebin, disk, out = sys.argv[1:]
disk=Path(disk);disk.mkdir(parents=True, exist_ok=True)
floor=int(subprocess.check_output([gatebin,"size"]))
cells=[("none",32,131072,4,0,16),("one",32,131072,4,1,16),
 ("below",floor+3,8192,4,8192,1),("equal",floor+4,8192,4,8192,16),
 ("above",floor+5,8192,4,8192,16),("long-equal",floor+128,4096,128,4096,16),
 ("long-above",floor+129,4096,128,4096,16),("medium",16384,512,4,512,16),
 ("large",524288,32,4,32,16)]
with open(out,"w",newline="") as f:
 w=csv.writer(f);w.writerow("round case policy descriptor_B value_B keys key_B survivors depth write_ns write_cpu_ns batch_p99_ns delta_B tag wal_B open_ns open_cpu_ns hwm_KiB".split())
 for case,v,n,k,live,depth in cells:
  for rnd in range(4):
   arms=[("all",allbin),("gate",gatebin)]
   for pol,binary in (arms if rnd%2==0 else arms[::-1]):
    with tempfile.TemporaryDirectory(dir=disk) as db:
     args=[db,*map(str,(v,n,k,live,depth))]
     write=subprocess.check_output([binary,"write",*args],text=True).strip().split(",")
     read=subprocess.check_output([binary,"open",*args],text=True).strip().split(",")
     assert int(write[4])==(0 if pol=="gate" and v<=floor+k else 5),(pol,v,k,write)
     w.writerow([rnd,case,pol,floor,v,n,k,live,depth,*write,*read]);f.flush()
disk.rmdir()

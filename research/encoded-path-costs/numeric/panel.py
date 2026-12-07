import csv,itertools,subprocess,sys,time,statistics as S
from pathlib import Path
root=Path(__file__).resolve().parent
ords=list(itertools.permutations(["a","c","b"]))
cases=[("decimal",8),("decimal",16),("decimal",32),("owned",8),("borrowed",8),("vary",8),("keep",8)]
n=int(sys.argv[1])
file=root/sys.argv[2]
with file.open("w") as f:
 w=csv.writer(f); w.writerow(["round","order","mode","width","variant","n","ns","cpu_ns"])
 for r in range(6):
  for j,(m,k) in enumerate(cases):
   for o,v in enumerate(ords[(r+j)%6]):
    output=subprocess.check_output(["taskset","-c","5",str(root/("proto-physical" if v=="c" else "base-physical")),m,str(k),str(n)],text=True)
    ns,cs=map(int,output.strip().split(","))
    w.writerow([r,o,m,k,v,n,ns,cs]);f.flush()

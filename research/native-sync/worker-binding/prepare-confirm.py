#!/usr/bin/env python3
"""Derive the predeclared confirm study from the exact frozen screening runner."""
from pathlib import Path

root=Path(__file__).resolve().parent
s=(root/"run.py").read_text()
a,b=s.index("    cases = ["),s.index("    rows=[]")
s=s[:a]+'''    controls=("plain","worker","kevy")
    phases=("throughput","latency")
    cases = [
        ("four4k",4,4096,"changing_write",1024,controls,phases,6,False),
        ("one4k",1,4096,"changing_write",1024,controls,phases,6,False),
        ("four64-mixed20",4,64,"mixed20",2048,controls,phases,6,False),
        ("four4k-mixed20",4,4096,"mixed20",2048,controls,phases,6,False),
        ("four4k-tail100k",4,4096,"changing_write",25000,controls,("latency",),1,False),
    ]
'''+s[b:]
s=s.replace('screen.out = root/"measure"', 'screen.out = root/"confirm"')
s=s.replace('for cell,workers,budget,arms,phases,reps,diagnostic','for cell,workers,payload,work,budget,arms,phases,reps,diagnostic')
s=s.replace('"--payload","4096","--work","changing_write"','"--payload",str(payload),"--work",work')
s=s.replace("0x72B1A000+rep","0x72B2C000+rep")
s=s.replace('root/"PLAN.md"', 'root/"CONFIRM.md"').replace('root/"prepared-at.txt"','root/"confirm-at.txt"')
s=s.replace('for k in ("p95_ns","p99_ns","p999_ns"):\n                v=row["roles"]["write"]["api"][k]\n                if v is not None:\n                    metrics[cell,arm,k].append(v)',
'''for role in ("read","write"):
                for k in ("p95_ns","p99_ns","p999_ns"):
                    v=row["roles"][role]["api"][k]
                    if v is not None:
                        metrics[cell,arm,f"{role}_{k}"].append(v)''')
s=s.replace('"worker-summary.json"','"confirm-summary.json"').replace('"worker-rounds.jsonl"','"confirm-rounds.jsonl"')
(root/"confirm-run.py").write_text(s)


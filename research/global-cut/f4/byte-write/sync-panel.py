"""Four simultaneous writers; every successful overwrite requests native per-write Sync."""
from pathlib import Path
p=Path(__file__).resolve().parent
s=(p/"ready-panel.py").read_text()
s=s[:s.index("exec(compile")]
ctx={"__file__":str(p/"ready-panel.py")}
exec(s,ctx)
t=ctx["t"].replace('("batch","ready","kevy")','("batch","ready","kevy")')
t=t.replace('root/"batch"', 'root/"sync-original-elf"').replace('root/"ready"', 'root/"sync-ready"').replace('ref/"aof_fence"','root/"sync-kevy"')
t=t.replace('("ready-"+host+".jsonl")','("sync-"+host+".jsonl")').replace('for size in (64,4096):','for size in (4096,):')
t=t.replace('"8","4096","4096"', '"8","1024","1024"').replace('16384//threads','2048//threads')
t=t.replace('== 16384','== 2048').replace('== 4096','== 1024')
exec(compile(t,str(p/"panel.py"),"exec"),{"__file__":str(p/"panel.py"),"__name__":"__main__"})

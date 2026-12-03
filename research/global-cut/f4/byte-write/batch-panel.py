"""Run the identical predeclared schedules, checking the previous code path in the same round."""
from pathlib import Path
p = Path(__file__).resolve().parent
t = (p/"panel.py").read_text()
before = 'arms = {"generic": root/"codec", "bulk": root/"codec", "original": ref/"prodwrite", "kevy": ref/"aof_fence"}'
assert t.count(before)==1
t=t.replace(before,'arms = {"generic": root/"batch", "bulk": root/"batch", "original": root/"codec", "kevy": ref/"aof_fence"}')
t=t.replace('BYTE_PUT=arm','BYTE_PUT=("bulk" if arm=="original" else arm)')
t=t.replace('root / (host+".jsonl")','root / ("batch-"+host+".jsonl")')
exec(compile(t,str(p/"panel.py"),"exec"),{"__file__":str(p/"panel.py"),"__name__":"__main__"})

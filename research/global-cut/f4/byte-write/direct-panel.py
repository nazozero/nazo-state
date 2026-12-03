"""Use all four cells for the single-committer intervention; the scorer keeps every round."""
from pathlib import Path
p=Path(__file__).resolve().parent
s=(p/"ready-panel.py").read_text()
s=s.replace('root/"batch"', 'root/"ready"').replace('"ready": root/"ready"','"ready": root/"direct"')
s=s.replace('for threads in (4,):','for threads in (1,4):').replace('("ready-"+host+".jsonl")','("direct-"+host+".jsonl")')
exec(compile(s,str(p/"ready-panel.py"),"exec"),{"__file__":str(p/"ready-panel.py"),"__name__":"__main__"})

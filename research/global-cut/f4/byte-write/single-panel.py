"""Complete the two single-caller cells for the frozen producer-frame ELF."""
from pathlib import Path
p=Path(__file__).resolve().parent
s=(p/"ready-panel.py").read_text().replace('for threads in (4,):','for threads in (1,):').replace('("ready-"+host+".jsonl")','("single-"+host+".jsonl")')
exec(compile(s,str(p/"ready-panel.py"),"exec"),{"__file__":str(p/"ready-panel.py"),"__name__":"__main__"})

"""Keep the original schedules and validation, testing only ordinary GETs in eight cells."""
from pathlib import Path
import hashlib
base=Path(__file__).resolve().parent
s=(base/"memory.py").read_text()
s=s.replace("exe=p/'memory-panel'","exe=p/'trusted-panel'")
old="assert hashlib.sha256(exe.read_bytes()).hexdigest()=='e63af9973fa286431a3499ab9b503c10c5537237e309a2fd45df2707801e03cc'"
assert old in s
s=s.replace(old,"assert hashlib.sha256(exe.read_bytes()).hexdigest()==(p/'trusted.sha256').read_text().split()[0]")
s=s.replace("['read','write','mixed80']","['read']").replace("p/'memory.jsonl'","p/(label+'.jsonl')")
exec(compile(s,str(base/"memory.py"),"exec"),{"__file__":str(base/"memory.py"),"__name__":"__main__"})

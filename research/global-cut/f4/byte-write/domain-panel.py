"""Only the four-writer strong control. Each returned setter has paid its own native Sync."""
from pathlib import Path
p=Path(__file__).resolve().parent
s=(p/"selected-panel.py").read_text()
start=s.index("for name,arms,keys,rounds,steps,reads in [")
end=s.index("    with (p/",start)
s=s[:start]+'''for name,arms,keys,rounds,steps,reads in [("domains",("fixed-sync","sync-kevy","domain-nazo","domain-kevy"),1024,1,512,0)]:
'''+s[end:]
s=s.replace('if name=="strong":env','if name=="domains":env')
exec(compile(s,str(p/"selected-panel.py"),"exec"),{"__file__":str(p/"selected-panel.py"),"__name__":"__main__"})

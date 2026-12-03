import os,sys
from pathlib import Path
p=Path(__file__).resolve().parent
os.environ["LD_LIBRARY_PATH"]=str(p)
s=(p/"paired.py").read_text().replace('-combine.jsonl','-tier.jsonl').replace('if work=="read":arms+= [("nazo","prefix")]','').replace('for a in ("sys","tc"):','for a in ("tier",):').replace('p/("hold-"+b)','p/("tier-"+b)')
exec(compile(s,"paired.py","exec"))

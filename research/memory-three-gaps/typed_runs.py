import sys
from pathlib import Path
p=Path(__file__).resolve().parent
s=(p/"paired.py").read_text().replace('-combine.jsonl','-typed.jsonl').replace('if work=="read":arms+= [("nazo","prefix")]','').replace('("nazo","owned")','("nazo","typed")').replace('p/("hold-"+b)','(p/"typed" if b=="typed" else p/("hold-"+b))').replace('2023393+rnd*65537','3293119+rnd*65537')
exec(compile(s,"paired.py","exec"))

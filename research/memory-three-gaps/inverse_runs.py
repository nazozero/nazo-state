from pathlib import Path
import sys
p=Path(__file__).resolve().parent
s=(p/"paired.py").read_text().replace('-combine.jsonl','-inv.jsonl').replace('if work=="read":arms+= [("nazo","prefix")]','').replace('("nazo","owned")','("nazo","typed")').replace('for a in ("sys","tc"):','for a in ("inv",):').replace('if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")','env["LD_PRELOAD"]=str(p/"libtc.so")').replace('p/("hold-"+b)','p/("inv-"+b)').replace('2023393+rnd*65537','4331167+rnd*65537')
exec(compile(s,"paired.py","exec"))
s=(p/"cycle_runs.py").read_text().replace('-cycles.jsonl','-invcycles.jsonl').replace('("sys","tc","jem")','("tc",)').replace('p/"cycle"','p/"inv-cycles"')
exec(compile(s,"cycle_runs.py","exec"))

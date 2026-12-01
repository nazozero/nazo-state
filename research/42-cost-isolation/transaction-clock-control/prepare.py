#!/usr/bin/env python3
"""Extract only the baseline and the fixed lazy-transaction-clock candidate."""
import argparse, hashlib, json, subprocess
from pathlib import Path
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SPECS = {
    'baseline': ('af3f425c13d345e168eddb91dec60ee53baee237', '42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053'),
    'candidate': ('352140a095a9ea7e0bea85356b6a6bca3704480e', '08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e'),
}
p=argparse.ArgumentParser()
p.add_argument('--baseline-repo', type=Path, default=ROOT)
p.add_argument('--candidate-repo', type=Path, default=ROOT)
a=p.parse_args()
m={'schema':1, 'repository':'https://github.com/nazozero/nazo-state', 'path':'src/store.rs', 'sources':{},
   'compiled_aliases':{'A':'baseline','B':'lazy transaction clock','C':'baseline second module definition'},
   'scope':'New tiny ordinary transaction clock candidate only; P2 and durable reader reservation are not included.'}
for name,(commit,expected) in SPECS.items():
    data=subprocess.check_output(['git','-C',str(getattr(a,name+'_repo')),'show',commit+':src/store.rs'])
    digest=hashlib.sha256(data).hexdigest()
    if digest != expected: raise SystemExit('Unexpected source digest: '+name)
    (HERE/'sources'/f'{name}.rs').write_bytes(data)
    m['sources'][name]={'commit':commit,'sha256':digest,'bytes':len(data)}
(HERE/'source-manifest.json').write_text(json.dumps(m,indent=2)+'\n')
print(json.dumps({'prepared':True, 'candidate':m['sources']['candidate']}))

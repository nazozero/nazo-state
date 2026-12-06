from bench import sync
import json
for r in range(6):
 for arm in (['base','lean-on'] if r%2==0 else ['lean-on','base']):
  x=sync(arm,16384,False,256,r,policy='write');x.pop('raw_ns');print(json.dumps(x),flush=True)

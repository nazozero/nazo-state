from bench import sync,order
import json
for r in range(6):
    for width,workers,shared in [(16384,4,True),(16384,4,False),(16384,1,True),(64,4,False)]:
        for arm in order(r,['base','lean-on','control']):
            row=sync(arm,width,shared,256,r,workers=workers)
            print(json.dumps(row),flush=True)

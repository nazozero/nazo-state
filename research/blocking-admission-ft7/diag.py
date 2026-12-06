from bench import sync
import os,sys,json
for r in range(6):
 for balanced in ([False,True] if r%2==0 else [True,False]):
  if balanced: os.environ['DIAG_BALANCE']='1'
  else: os.environ.pop('DIAG_BALANCE',None)
  print('START',r,balanced,file=sys.stderr,flush=True)
  row=sync('lean-on',16384,False,256,r,probe=True);row.pop('raw_ns');row['balanced']=balanced
  print(json.dumps(row),flush=True)

from bench import *
orig=socket.create_connection
def connect(*args,**kwargs):
 mask=os.sched_getaffinity(0)
 try:
  os.sched_setaffinity(0,{357})
  return orig(*args,**kwargs)
 finally:
  os.sched_setaffinity(0,mask)
socket.create_connection=connect
for r in range(3):
 for balanced in ([False,True] if r%2==0 else [True,False]):
  if balanced: os.environ['DIAG_BALANCE']='1'
  else: os.environ.pop('DIAG_BALANCE',None)
  print('START',r,balanced,file=sys.stderr,flush=True)
  row=sync('lean-on',16384,False,256,r,probe=True);row.pop('raw_ns');row['balanced']=balanced
  print(json.dumps(row),flush=True)

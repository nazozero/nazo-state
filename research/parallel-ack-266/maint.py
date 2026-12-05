import tempfile,subprocess,sys,json
from pathlib import Path
h=sys.argv[1]
for r in range(4):
 for w in (64,16384):
  for a in (('extent','legacy') if (r+int(h=='bfk'))%2 else ('legacy','extent')):
   with tempfile.TemporaryDirectory(dir='.') as d:
    z=subprocess.run(['full/maint266',a,str(w),d],capture_output=True,text=True,check=True)
    before,after,ck,reopen=map(int,z.stdout.split())
    print(json.dumps(dict(host=h,r=r+1,width=w,format=a,allocated_before=before,allocated_after=after,checkpoint_us=ck,reopen_us=reopen,verified_keys=128)),flush=True)

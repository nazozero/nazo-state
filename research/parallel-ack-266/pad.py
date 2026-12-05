from pathlib import Path
import os,subprocess,tempfile,json
p=Path.cwd()
for mode in ('retry','zero'):
 with tempfile.TemporaryDirectory(dir=p) as d:
  q=Path(d); obs=q/'obs';z=subprocess.run(['full/pad266',str(q/'db')],capture_output=True,text=True,timeout=30,env=dict(os.environ,LD_PRELOAD=str(p/'full/pad.so'),SWITCH=str(q/'switch'),PAD_MODE=mode,OBS=str(obs)))
  count=obs.stat().st_size if obs.exists() else 0
  print(json.dumps(dict(mode=mode,rc=z.returncode,intercepted=count,passed=z.returncode==0 and count==(2 if mode=='retry' else 1),stderr=z.stderr[-350:])),flush=True)

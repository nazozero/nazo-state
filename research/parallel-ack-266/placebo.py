from pathlib import Path
import textwrap
exec(Path('extended.py').read_text().split('cases=[')[0])
source=Path('open.py').read_text()
exec(source.split("with open('offered.jsonl'")[0])
exec('def offered():\n'+textwrap.indent(textwrap.dedent(source.split('    def call():')[1].split('    x=dict')[0]),' '))
a='Nazo';verb='SETEX'
with open(host+'-placebo.jsonl','x',buffering=1) as out:
 for r in range(6):
  for arm in (['base','new'] if (idx+r)%2==0 else ['new','base']):
   progs[a]=str(p.parent/'full'/'affinity')
   for kind in ('scheduled',):
    x=dict(host=host,r=r,arm=arm,case=kind)
    if kind=='scheduled':
     x['m']=offered()
    else:
     with tempfile.TemporaryDirectory(dir=p) as td,serve(a,4,Path(td)) as (port,pr,_):
      for phase in ['fill','get','mix','verify']:
       x['m']=scale(port,pr,128,524288,16,2048,74119+r,phase,1)
    add(out,x)

"""Uninstrumented ELF. Attribute resident mappings separately, never time these runs."""
import os,re,collections,contextlib,json,io,pathlib
import run
snap=run.memory
def memory(pid):
    exe=os.readlink(f'/proc/{pid}/exe')
    groups=collections.defaultdict(lambda:[0,0,0,0])
    for line in pathlib.Path(f'/proc/{pid}/smaps').read_text().splitlines():
        if re.match(r'^[0-9a-f]+-',line):
            parts=line.split(None,5)
            label=parts[5] if len(parts)>5 else ''
            if label==exe:
                name='rx' if 'x' in parts[1] else 'rw' if 'w' in parts[1] else 'r0' if int(parts[2],16)==0 else 'r+'
            else:
                name='other_file' if label.startswith('/') else 'other'
            out=groups[name]
        elif line.startswith(('Pss:', 'Anonymous:', 'Rss:', 'Private_Dirty:')):
            k,v,*_=line.split()
            out[('Pss:','Anonymous:','Rss:','Private_Dirty:').index(k)]+=int(v)
    samples.append(dict(groups))
    return snap(pid)
run.memory=memory
for arm in ['main','latest','joined','stack']:
    samples=[]
    with contextlib.redirect_stdout(io.StringIO()):
        run.run(arm,('get',16,16,64,5),0)
    print(json.dumps(dict(arm=arm,warm=samples[0],end=samples[1])))

"""Static instruction evidence on x86_64. Not a dynamic event count."""
import sys,hashlib,json,re,subprocess
from pathlib import Path

def read(*args):
    return subprocess.check_output(args,text=True)
def inspect(arm,path,role):
    sections={}
    with path.open('rb') as f:
        for line in read('readelf','-SW',path).splitlines():
            row=line.split()
            if len(row)>6 and row[1] in ('.text','.rodata'):
                off=int(row[4],16);n=int(row[5],16);f.seek(off)
                sections[row[1]]=[n,hashlib.sha256(f.read(n)).hexdigest()]
    assert len(sections)==2
    ranges={}
    for l in read('nm','-CS','--defined-only',path).splitlines():
        cols=l.split(None,3)
        if len(cols)!=4:continue
        x,n,typ,name=cols
        if typ.lower()!='t':continue
        for tag,start in [
            ('tcp','<nazo_state_server::Connection>::step_with_session::<nazo_state::byte_memory::ByteStore>'),
            ('direct','nazo_state_server::engine::execute_observed::<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore>'),
            ('dispatch','nazo_state_server::embedded::dispatch_inner::<nazo_state::byte_memory::ByteStore>'),
            ('argv','<nazo_state_server::embedded::EmbeddedConnection>::command'),
            ('diagnostics','nazo_state_server::diagnostics::enter'),
            ('start','<nazo_state_server::diagnostics::Probe>::start'),
            ('slow','<nazo_state_server::diagnostics::Stats>::slow_entry'),
            ('report','<nazo_state_server::diagnostics::Probe>::report')]:
            if name.startswith(start) and (tag not in ranges or int(n,16)>ranges[tag][1]):
                ranges[tag]=(int(x,16),int(n,16))
    analysis={}
    for t,(x,n) in ranges.items():
        body=read('objdump','-d','--no-show-raw-insn','--start-address='+hex(x),'--stop-address='+hex(x+n),path)
        calls=[(m.group(1),int(m.group(2),16)) for m in re.finditer(r'\s+([0-9a-f]+):\s+(?:call[q]?|jmp[q]?)\s+([0-9a-f]+)\s',body)]
        edges={q:[at for at,dst in calls if dst==v[0]] for q,v in ranges.items()}
        analysis[t]=dict(at=hex(x),bytes=n,lock_sites=sum('lock ' in l for l in body.splitlines()),
                         edges={k:v for k,v in edges.items() if v})
    print(json.dumps(dict(arm=arm,role=role,sections=sections,code=analysis),separators=(',',':')),flush=True)
for arm in sys.argv[1:]:
    inspect(arm,Path(arm,'target-builtin/release/nazo-state-server'),'tcp')
    inspect(arm,Path('bin/sessions-'+arm+'-builtin'),'embedded')

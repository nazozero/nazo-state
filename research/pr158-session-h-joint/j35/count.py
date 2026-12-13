"""Count in a separate loopback process. No timing use."""
from pathlib import Path
import json,subprocess as sp,sys
sys.path.insert(0,str(Path('../joint33').resolve()))
from memory_wire import connect
a=sys.argv[1]
exe=f'diag-{a}/target-count/debug/nazo-state-server'
fields=Path('fields.txt').read_text().split()
with sp.Popen([exe,'127.0.0.1:0','128'],stdout=sp.PIPE,stderr=sp.PIPE,text=True) as s:
    try:
        addr=s.stdout.readline().strip()
        with connect(addr) as call:
            def count():
                assert b'used_memory_dataset' in call('INFO','memory')
                line=s.stderr.readline()
                assert line.startswith('H35 '),line
                return dict(zip(fields,json.loads(line[4:]),strict=True))
            for i,(size,delta) in enumerate([(64,0),(64,1),(16,1),(80,1),(4096,1)]):
                key=f'u001:key:{i:06}'.encode()
                vals=[bytes([37+y])*(size+y*delta) for y in range(2)]
                n=1024
                for y in (0,1,0):
                    assert call('SET',key,vals[y])==b'+OK'
                count()
                for k in range(n):
                    assert call('SET',key,vals[1-k%2])==b'+OK'
                steps=count()
                assert call('GET',key)==vals[0]
                print(json.dumps(dict(arm=a,size=size,delta=delta,completed=n,calls=steps)),flush=True)
    finally:
        s.terminate()
        s.wait(timeout=6)

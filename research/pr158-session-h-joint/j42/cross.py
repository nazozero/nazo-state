import subprocess as sp,tempfile,json
from pathlib import Path
for i,arm in enumerate(['anchor','direct']):
    with tempfile.TemporaryDirectory(dir='.') as tmp:
        def call(a,phase):
            sp.run([f'bin/contract-{a}',tmp,str(11+i),phase],check=True,timeout=90)
            print(json.dumps(dict(writer=arm,arm=a,phase=phase,completed=True)),flush=True)
        call(arm,'write')
        for reader in ['anchor','direct']:call(reader,'read')

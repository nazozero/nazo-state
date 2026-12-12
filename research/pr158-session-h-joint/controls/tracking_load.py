"""Same J1 driver, registrations turned on before warmup. No cross-client key overlap."""
from pathlib import Path
import subprocess as sp, os, sys, random, shutil
folder=Path(sys.argv[1]).resolve()
here=Path.cwd()
arms=sys.argv[2].split(',')
run=Path('j1/tcp/run.py')
dest=folder/'active'
if sys.argv[3]=='build':
    dest.mkdir(exist_ok=True)
    src=Path('j1/tcp/client.rs').read_text()
    key='            let mut blocks = vec![];'
    assert src.count(key)==1
    src=src.replace(key,
        r'''            exec(&mut s,b"*4\r\n$6\r\nCLIENT\r\n$8\r\nTRACKING\r\n$2\r\nON\r\n$6\r\nNOLOOP\r\n",b"+OK\r\n",&mut buf);
'''+key)
    (dest/'client.rs').write_text(src)
    (dest/'bin').mkdir(exist_ok=True)
    for a in arms:
        target=here/('neat' if a=='self' else a)/'target-builtin/release/nazo-state-server'
        link=dest/'bin'/a
        if not link.is_symlink():link.symlink_to(target)
    sp.run(['rustc','--edition','2024','-O','client.rs','-o','client'],check=True,cwd=dest)
    sp.run(['sha256sum','client','client.rs'],cwd=dest,check=True)
    sys.exit(0)
scope={'__name__':'control'}
exec(compile(run.read_text(),str(run),'exec'),scope)
os.chdir(dest)
cells=[('get',16,4,64,18),('mget',16,4,64,7),('mix',16,4,64,18)]
rng=random.Random(655159)
for r in range(1 if sys.argv[3]=='smoke' else 6):
    if not r%2:orders={c:rng.sample(arms,len(arms)) for c in cells}
    for c in rng.sample(cells,len(cells)):
        for a in orders[c][::-1] if r%2 else orders[c]:scope['run'](a,c,r)

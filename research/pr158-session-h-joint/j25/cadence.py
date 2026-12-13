"""Generate a sparse version of the same verified public command driver, keeping the batch outside the hot loop."""
from pathlib import Path
src=Path('sessions.rs').read_text()
assert src.count('const B: usize = 16;')==1
assert src.count('let now = Instant::now();\n                    run(j + 512);')==1
import re
src=re.sub(r'\bB\b','width',src).replace('const width: usize = 16;', '''let width: usize=a[7].parse().unwrap();
    let gap=std::time::Duration::from_micros(a[8].parse().unwrap());''')
src=src.replace('let now = Instant::now();\n                    run(j + 512);','thread::sleep(gap);\n                    let now = Instant::now();\n                    run(j + 512);')
Path('pace.rs').write_text(src)
sh=Path('link-control.sh').read_text()
assert 'blocked.rs' in sh and 'opt-level=1' in sh
Path('link-pace.sh').write_text(sh.replace('blocked','pace').replace('opt-level=1','opt-level=3'))
s=Path('emb13.py').read_text()
s=s[:s.index("if __name__")]
def edit(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
edit("b='bin/sessions-","b='bin/pace-")
edit('work=n*batches*16','work=n*batches*width')
edit('str(batches)]','str(batches),str(width),str(gap)]')
edit('batches=batches,work=work,','batches=batches,work=work,burst=width,gap_us=gap,')
Path('pace-panel.py').write_text(s+'''
signal.signal(signal.SIGALRM,cap)
d=sys.argv[1]=='count'
gap=100
arms=['anchor','solo'] if d else ['anchor','self','solo']
rng=random.Random(1582501)
cases=[(op,b) for op in ('get','mixed20') for b in (1,4,16,64)]
for r in range(1 if d else 6):
    if not r%2:orders={k:rng.sample(arms,len(arms)) for k in cases}
    for k in rng.sample(cases,len(cases)):
        op,width=k
        for a in orders[k][::-1] if r%2 else orders[k]:
            signal.alarm(25)
            call(a,r,'commands',op,1,64,512 if d else 1280,diag=d)
            signal.alarm(0)
''')

"""Release libraries untouched. Each test primes 16 identities with 16 PINGs.
The variant is the order, before timing, of the exact same registration calls."""
from pathlib import Path
src=Path('sessions.rs').read_text()
def swap(s,a,b):
    assert s.count(a)==1,a
    return s.replace(a,b)
src=swap(src,'    let ready = Barrier::new(n + 1);','''    assert!(n==1 || n==4 || n==8);
    let split=env::var("H_REGISTER").unwrap()=="spread";
    let issue: Vec<_>=(0..16).map(|_|Barrier::new(2)).collect();
    let launch=Barrier::new(17);
    let (issue,launch)=(&issue,&launch);
    let ready = Barrier::new(n + 1);''')
src=swap(src,'        let mut threads = Vec::new();','''        for row in issue.iter().skip(n) {
            scope.spawn(move || {
                let mut conn=service.connect(RespVersion::Resp2);
                row.wait();
                assert_eq!(conn.command(&[b"PING"]).unwrap(),b"+PONG\\r\\n");
                row.wait();
                launch.wait();
            });
        }
        let mut threads = Vec::new();''')
src=swap(src,'                let keys: Vec<_> = (0..64)','''                issue[t].wait();
                assert_eq!(conn.command(&[b"PING"]).unwrap(),b"+PONG\\r\\n");
                issue[t].wait();
                launch.wait();
                let keys: Vec<_> = (0..64)''')
src=swap(src,'        ready.wait();\n        sync("ready", "go");','''        for i in 0..16 {
            let pitch=16/n;
            let id=if split { (i%pitch)*n+i/pitch } else { i };
            issue[id].wait();
            issue[id].wait();
        }
        launch.wait();
        ready.wait();
        sync("ready", "go");''')
# Pin workers as in J10. The additional cores are for the 8-worker cross-check.
src=swap(src,'&(168 + t * 2).to_string()', '&[168,170,172,174,160,162,164,166][t].to_string()')
Path('positions.rs').write_text(src)
run=Path('session_panel.py').read_text()
run=swap(run,"    b='bin/sessions-'+binary+'-builtin'", """    source,placement=arm.split('_')
    b='positions/sessions-'+source+'-builtin'""")
run=swap(run,"    env=os.environ.copy()","    env=os.environ.copy();env['H_REGISTER']=placement")
run=run[:run.index("if __name__=='__main__':")]+'''
if __name__=='__main__':
    signal.signal(signal.SIGALRM,cap)
    rng=random.Random(202612130443)
    names=sys.argv[1].split(',')
    arms=[a+'_'+p for a in names for p in ('near','same','spread')]
    cells=[('request',o,n,64,16384 if n==8 else 32768) for n in (4,8) for o in ('get','set','mixed20')]
    for r in range(6):
        if r%2==0:order={k:rng.sample(arms,len(arms)) for k in cells}
        for k in rng.sample(cells,len(cells)):
            for name in order[k][::-1] if r%2 else order[k]:
                signal.alarm(50)
                call(name,r,*k)
                signal.alarm(0)
'''
Path('positions/panel.py').write_text(run)
link=Path('sessions_link.sh').read_text().replace('sessions.rs','positions.rs').replace('bin/sessions-', 'positions/sessions-')
Path('positions/link.sh').write_text(link)

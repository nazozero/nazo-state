"""Derive a lifecycle control from the same embedded driver; one work unit is one completed connection."""
from pathlib import Path
p=Path('sessions.rs').read_text()
i=p.index('                let mut conn = service.connect(RespVersion::Resp2);')
j=p.index('                ready.wait();',i)
p=p[:i]+'''                let mut lat=vec![u64::MAX;batches];
                assert!(!resp);
                let requests = match op.as_str() {
                    "open"=>0,
                    "ping"=>1,
                    "retain"=>32,
                    _=>panic!(),
                };
                let run=|_:usize|{
                    for _ in 0..B {
                        let mut c=service.connect(RespVersion::Resp2);
                        for _ in 0..requests {
                            assert_eq!(c.command(&[b"PING"]).unwrap(),b"+PONG\\r\\n");
                        }
                        drop(c);
                    }
                };
                for j in 0..32{run(j);}
'''+p[j:]
i=p.index('                for (idx, key) in get.iter().enumerate()',i)
p=p[:i]+p[p.index('                (lat, after[0]',i):]
p=p.replace('n, size, batches','n, _size, batches')
Path('life.rs').write_text(p)
p=Path('sessions_link.sh').read_text().replace('sessions.rs','life.rs').replace('bin/sessions-', 'bin/life-')
Path('life_link.sh').write_text(p)
p=Path('session_panel.py').read_text().replace("bin/sessions-","bin/life-")
i=p.index('    groups={')
p=p[:i]+"""    groups={'long':[('commands',op,n,0,1024 if op!='retain' else 512) for n in (1,4) for op in ('open','ping','retain')]}
"""+p[p.index('    cases=groups[panel]'):]
Path('life.py').write_text(p)

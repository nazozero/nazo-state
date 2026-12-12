"""Diagnostic controls only. Same server & client ELFs. No reduced-feature result is eligible."""
import json,os,pathlib,tempfile,random,subprocess,hashlib,contextlib,socket,io
from run import run
P=pathlib.Path
def tracking_off(addr,stack):
    host,port=addr.split(':')
    with socket.create_connection((host,int(port)),timeout=4) as c:
        c.sendall(b"CONFIG SET latency-tracking no\r\n")
        assert c.makefile('rb').readline()==b"+OK\r\n"
inject=r'''
            let opt = if std::env::var_os("H_NOTOUCH").is_some() {
                &b"CLIENT NO-TOUCH ON\r\n"[..]
            } else {
                &b"CLIENT NO-TOUCH OFF\r\n"[..]
            };
            exec(&mut s, opt, b"+OK\r\n", &mut buf);
'''
anchor='            let mut blocks = vec![];'
src=P('client.rs').read_text()
assert src.count(anchor)==1
with tempfile.TemporaryDirectory(dir='.') as tmp:
    d=P(tmp)
    (d/'bin').mkdir()
    (d/'diag.rs').write_text(src.replace(anchor,inject+anchor))
    subprocess.run(['rustc','-O','--edition=2024',d/'diag.rs','-o',d/'client'],check=True)
    print(hashlib.sha256((d/'client').read_bytes()).hexdigest(),'diag-client',file=__import__('sys').stderr)
    order=['stock','notouch','nohist','neither']
    for arm in order:
        (d/'bin'/arm).symlink_to(P('bin/stack').absolute())
    rng=random.Random(655)
    os.chdir(d)
    for r in range(6):
        seq=order[r//2:]+order[:r//2]
        for op in rng.sample(['get','set','mget','ping'],4):
            for arm in (seq if r%2==0 else seq[::-1]):
                if arm in ('notouch','neither'): os.environ['H_NOTOUCH']='1'
                else: os.environ.pop('H_NOTOUCH',None)
                run(arm,(op,16,16,64,42),r,setup=tracking_off if arm in ('nohist','neither') else None)
    os.chdir('..')

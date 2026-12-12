"""Correctness only, outside measurement. Check actual uninstrumented default release ELFs."""
import subprocess as sp,socket,sys,os,contextlib
def read(f):
    l=f.readline()
    assert l.endswith(b'\r\n'),l
    b=l[1:-2]
    if l[:1] in (b'+',b'-',b':',b'_',b'#'):return l[:-2]
    n=int(b)
    if n<0:return None
    if l[:1]==b'$':
        v=f.read(n); assert f.read(2)==b'\r\n';return v
    assert l[:1] in (b'*',b'>',b'%'),l
    return [read(f) for _ in range(n*(2 if l[:1]==b'%' else 1))]
def run(arm):
    p=sp.Popen(['bin/'+arm,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{32,34,36,38}))
    try:
        with contextlib.ExitStack() as stack:
            host,port=p.stdout.readline().split(':')
            def connect():
                s=stack.enter_context(socket.create_connection((host,int(port)),timeout=4))
                f=stack.enter_context(s.makefile('rb'))
                def send(*cmd):
                    args=[x if isinstance(x,bytes) else str(x).encode() for x in cmd]
                    s.sendall(b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(x)+x+b'\r\n' for x in args))
                    return read(f)
                return send,f
            a,_=connect(); b,bf=connect()
            ok=b'+OK'
            assert a('CONFIG','SET','slowlog-log-slower-than',0)==ok
            assert a('CONFIG','RESETSTAT')==ok
            assert a('SET','k',b'v\0')==ok
            for name in ['GET','get','GeT']:assert a(name,'k')==b'v\0'
            assert a('GET').startswith(b'-ERR')
            assert b'cmdstat_get:calls=3,' in a('INFO','COMMANDSTATS').lower()
            assert any(row[3][0].lower()==b'get' for row in a('SLOWLOG','GET',20))
            assert a('CONFIG','SET','slowlog-log-slower-than',-1)==ok
            assert a('MULTI')==ok and a('SET','k','one')==b'+QUEUED' and a('GET','k')==b'+QUEUED'
            assert a('EXEC')==[ok,b'one']
            assert isinstance(b('HELLO',3),list)
            assert b('CLIENT','TRACKING','ON','OPTIN')==ok
            assert b('CLIENT','CACHING','YES')==ok and b('GET','k')==b'one'
            assert a('SET','k',b'x'*4096)==ok
            assert read(bf)==[b'invalidate',[b'k']]
            assert b('GET','k')==b'x'*4096
            assert a('SET','k','end')==ok
            assert b('PING')==b'+PONG'
            assert b('CLIENT','TRACKING','OFF')==ok
            assert b('MONITOR')==ok
            assert a('GET','k')==b'end' and b'"GET" "k"' in read(bf)
            print(arm,'ok',flush=True)
    finally:
        p.terminate()
        p.wait(timeout=5)
for arm in sys.argv[1:]:run(arm)

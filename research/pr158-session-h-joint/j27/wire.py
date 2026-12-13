"""Read the actual command counters and error boundaries. Control only."""
from memory_wire import connect
import subprocess as sp,os,re,sys,json
for arm in sys.argv[1:]:
    with sp.Popen(['tcp/bin/'+arm,'127.0.0.1:0','128'],env=dict(os.environ,H_FOCUS=arm),stdout=sp.PIPE,text=True) as pr:
        try:
            addr=pr.stdout.readline().strip()
            with connect(addr) as q:
                assert q('CONFIG','RESETSTAT')==b'+OK'
                assert q('SET','x',b'x'*64)==b'+OK'
                for i in range(96):
                    assert q('gET' if i%2 else 'Get','x')==b'x'*64
                assert q('Get','x','extra').startswith(b'-ERR')
                assert q('GetXYZ','x').startswith(b'-ERR')
                assert q('MGET','x','missing')==[b'x'*64,None]
                assert q('MULTI')==b'+OK' and q('GeT','x')==b'+QUEUED'
                assert q('EXEC')==[b'x'*64]
                assert q('CLIENT','ID')>0
                assert q('CLIENT','ID')>0
                assert q('CLIENT','unknown-subcommand').startswith(b'-ERR')
                info=q('INFO','commandstats')
                commands={name.decode():[int(count),int(us)] for name,count,us in re.findall(rb'cmdstat_([^:]+):calls=(\d+),usec=(\d+)',info)}
                assert commands['get'][0]==97,commands
                assert commands['mget'][0]==1
                assert commands['set'][0]==1
                assert commands['client|id'][0]==2
                assert (commands['get'][1]==0)==(arm in ('still','both')),commands['get']
                print(json.dumps(dict(arm=arm,commands=commands),separators=(',',':')),flush=True)
        finally:
            if pr.poll() is None:pr.terminate()
            pr.wait(timeout=5)

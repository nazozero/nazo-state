import hashlib,json,os,socket,subprocess,sys,tempfile,time
from pathlib import Path
from services import cmd,serving,image,put
base,new,shim=sys.argv[1:]
for first,second in [(base,new),(new,base)]:
    with tempfile.TemporaryDirectory() as tmp:
        d=Path(tmp); expiry=int(time.time()*1000)+60000
        with serving(first,d,'write') as (f,_):
            assert cmd(f,b'SET',b'x',b'\0\xff',b'PXAT',str(expiry).encode())==b'+OK'
            assert cmd(f,b'NZSYNC')==b'+OK' and cmd(f,b'NZCHECKPOINT')==b'+OK'
            assert cmd(f,b'SET',b'tail',b'v')==b'+OK' and cmd(f,b'NZSYNC')==b'+OK'
        wal=d/'state.wal';before=wal.read_bytes()
        with serving(second,d,'sync') as (f,_):
            assert cmd(f,b'GET',b'x')==b'\0\xff' and cmd(f,b'GET',b'tail')==b'v'
            assert int(cmd(f,b'PTTL',b'x')[1:])>0 and wal.read_bytes()==before
        print(json.dumps(dict(test='cross-binary-checkpoint-and-tail',writer=first,reader=second,state='ok')))
for exe in (base,new):
    with tempfile.TemporaryDirectory() as tmp:
        d=Path(tmp); end=time.time_ns()+1_500_000_000
        wal=d/'state.wal';before=image(b'\x02'+put(b'x',b'permanent')+put(b'x',b'finite',end));wal.write_bytes(before)
        env={**os.environ,'LD_PRELOAD':shim,'V_READY':str(d/'ready'),'V_GO':str(d/'go')}
        p=subprocess.Popen([exe,'127.0.0.1:0','2',d,'sync'],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        try:
            until=time.monotonic()+8
            while not (d/'ready').exists():
                assert time.monotonic()<until and p.poll() is None
                time.sleep(.002)
            gate=time.time_ns();assert gate<end
            while time.time_ns()<=end+10_000_000:time.sleep(.002)
            (d/'go').touch()
            host,port=p.stdout.readline().decode().strip().split(':')
            with socket.create_connection((host,int(port)),timeout=3) as s,s.makefile('rwb',buffering=0) as f:
                assert cmd(f,b'GET',b'x') is None and cmd(f,b'PTTL',b'x')==b':-2'
            assert wal.read_bytes()==before
            print(json.dumps(dict(test='expiry-during-open',engine=exe,ms_before_deadline_at_gate=(end-gate)//1000000,get=None,pttl=-2)))
        finally:p.terminate();p.wait()


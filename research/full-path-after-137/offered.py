"""Re-run the 400k/s 4KiB GET and SETEX history with independent baseline processes."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import socket
import subprocess
import sys
import tempfile
import time

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('baseline', type=Path)
    p.add_argument('candidate', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--rate', type=int, choices=(100000,200000,400000), default=400000)
    args = p.parse_args()
    repo = Path(__file__).resolve().parents[2]
    out = args.output.resolve()
    out.mkdir(parents=True,exist_ok=True)
    sys.path.insert(0,str(repo/'research/encoded-engine/tcp'))
    from churn import frame, reply
    available = sorted(os.sched_getaffinity(0))
    if len(available) < 8:
        raise ValueError('The historical 4+4 CPU allocation requires eight logical CPUs')
    srv,cli = available[:4],available[4:8]
    mask=lambda cores: ','.join(map(str,cores))
    driver = repo/'research/command-panel-267/driver/paced.rs'
    bins = {'A':args.baseline.resolve(),'AA':args.baseline.resolve(),'C':args.candidate.resolve()}
    with tempfile.TemporaryDirectory() as temp:
        build = Path(temp)
        (build/'src').mkdir()
        source = driver.read_bytes()
        assert source.count(b')*2500)') == 1
        source = source.replace(b')*2500)', b')*' + str(1_000_000_000 // args.rate).encode() + b')')
        (build/'src/main.rs').write_bytes(source)
        (build/'Cargo.toml').write_text('[package]\nname="offered"\nversion="0.0.0"\nedition="2024"\n[dependencies]\nhdrhistogram={version="=7.6.0",default-features=false}\nlibc="=0.2.191"\nserde_json="1"\n')
        (build/'Cargo.lock').write_bytes((repo/'acceptance/Cargo.lock').read_bytes())
        subprocess.run(['cargo','build','--release','--manifest-path',str(build/'Cargo.toml')],check=True)
        client=build/'target/release/offered'
        digest=lambda path:hashlib.sha256(path.read_bytes()).hexdigest()
        (out/'identity.json').write_text(json.dumps({'baseline':digest(bins['A']),'candidate':digest(bins['C']),
            'client':digest(client),'driver':digest(driver),'compiled_source':hashlib.sha256(source).hexdigest(),'rate':args.rate,'server_cpus':srv,'client_cpus':cli,
            'rustc':subprocess.check_output(['rustc','-Vv'],text=True)},indent=2))
        (out/'Cargo.lock').write_bytes((build/'Cargo.lock').read_bytes())
        with (out/'windows.jsonl').open('w',buffering=1) as dest:
            for r,order in enumerate(itertools.permutations(bins),1):
                rng=random.Random(99191+r)
                keys=[b'k:%012d'%i for i in range(1024)]
                values=[b'0'+rng.randbytes(4095) for _ in keys]
                updated=b'1'+rng.randbytes(4095)
                corpus=build/'values'
                corpus.write_bytes(b''.join(values)+updated)
                for verb in (('GET','SETEX') if r%2 else ('SETEX','GET')):
                    for position,arm in enumerate(order,1):
                        with socket.socket() as available_port:
                            available_port.bind(('127.0.0.1',0));port=available_port.getsockname()[1]
                        address=('127.0.0.1',port)
                        process=subprocess.Popen(['taskset','-c',mask(srv),str(bins[arm]),f'127.0.0.1:{port}','64'],stdout=subprocess.DEVNULL)
                        try:
                            start=time.monotonic()
                            while True:
                                try:
                                    sock=socket.create_connection(address,2);break
                                except OSError:
                                    if process.poll() is not None or time.monotonic()-start>15:raise
                                    time.sleep(.01)
                            with sock,sock.makefile('rb') as rd:
                                sock.settimeout(20)
                                def pipe(cmds):
                                    sock.sendall(b''.join(frame(args) for args in cmds))
                                    return [reply(rd) for _ in cmds]
                                for i in range(0,len(keys),16):
                                    assert pipe([[b'SET',k,v] for k,v in zip(keys[i:i+16],values[i:i+16])])==[b'OK']*16
                                row=json.loads(subprocess.check_output([str(client),f'127.0.0.1:{port}',verb,'4096',str(99191+r),
                                    mask(cli),str(corpus),'16'],timeout=45,text=True))
                                for i in range(0,len(keys),16):
                                    vals=pipe([[b'GET',k] for k in keys[i:i+16]])
                                    ttls=pipe([[b'PTTL',k] for k in keys[i:i+16]])
                                    assert vals==(values[i:i+16] if verb=='GET' else [updated]*16)
                                    assert all(t==-1 if verb=='GET' else 0<t<=300000 for t in ttls)
                                assert row['ops']==131072
                                print(json.dumps(dict(row,round=r,arm=arm,position=position,command=verb,verified_keys=1024)),file=dest)
                        finally:
                            process.kill();process.wait()
if __name__=='__main__':
    main()

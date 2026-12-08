"""Isolated ordinary WAL source ablation and same-binary file controls."""
import hashlib
import json
import os
import random
import shutil
import subprocess as sp
import sys
import tempfile
from pathlib import Path

BASE = '14851df222f968d3a28d2e65f2cdbf646b3de6f4'
CORE = ('src/clock.rs', 'src/commit.rs', 'src/durable.rs', 'src/durable/recovery.rs', 'src/journal.rs')
ROOT = Path(sp.check_output(['git','rev-parse','--show-toplevel'],text=True).strip())
OUT = Path(sys.argv[1]).resolve()
PROBE = Path(__file__).with_name('file_panel.rs')
def record(out, **data):
    print(json.dumps(data), file=out, flush=True)

def main(work, out):
    src = work / 'source'
    sp.run(['git','clone','--quiet','--no-checkout',str(ROOT),str(src)],check=True)
    sp.run(['git','checkout','--quiet','--detach','9adddd0c39ce608e2e2b90dc70ddbcd242be2580'],cwd=src,check=True)
    shutil.copyfile(PROBE, src / 'examples/file_panel.rs')
    binaries = {}
    def build(arm):
        target = work / 'build'
        sp.run(['cargo','build','--locked','-p','nazo-state','--features','persistence','--example','file_panel','--release','--target-dir',str(target)],cwd=src,check=True)
        binary = work / arm
        shutil.copy(target / 'release/examples/file_panel', binary)
        binaries[arm]=binary
        record(out,arm=arm,sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    def checkout(ref):
        for p in CORE:
            (src / p).write_bytes(sp.check_output(['git','show',ref+':'+p],cwd=src))
    build('current')
    checkout(BASE)
    build('old')
    checkout('HEAD')
    journal = src / 'src/journal.rs'
    head,tail=journal.read_text().split('fn write_frame<const SYNC: bool>')
    split='file.write_all(&frame_header(payload))?;\n        file.write_all(payload)'
    assert tail.count(split)==1
    journal.write_text(head+'fn write_frame<const SYNC: bool>'+tail.replace(split,'write_pair(file, &frame_header(payload), payload)'))
    build('gathered')
    binaries['aa']=binaries['current']
    rng=random.Random(28519)
    panels=[
        ('raw','write',2048,1024,['split','aa','vec']),
        ('raw','sync',512,1024,['split','aa','vec']),
        ('ordinary','sync',512,24,['old','current','aa','gathered']),
        ('ordinary','sync',512,1024,['old','current','aa','gathered']),
        ('ordinary','sync',256,16384,['old','current','aa','gathered']),
        ('api','sync',512,1024,['old','current','aa']),
        ('ttl','write',2048,1024,['old','current','aa']),
        ('ttl','sync',256,1024,['old','current','aa']),
        ('api','write',2048,1024,['old','current','aa'])]
    def call(binary,*args):
        return sp.run([binary,*map(str,args)],text=True,capture_output=True,check=True).stdout.strip()
    for mode,policy,n,size,arms in panels:
        fixture=work/'fixture'
        if mode=='raw': call(binaries['current'],fixture,'fixture','write',n,size)
        rng.shuffle(arms)
        for block in range(8):
            offset=block//2%len(arms)
            order=arms[offset:]+arms[:offset]
            if block%2: order.reverse()
            for position,arm in enumerate(order):
                binary=binaries[arm] if mode!='raw' else binaries['current']
                func=mode if mode!='raw' else ('vec' if arm=='vec' else 'split')
                directory=work/'trial'
                wall,p99,count,cpu=map(int,call(binary,directory,func,policy,n,size,fixture/'state.wal').split())
                record(out,mode=mode,policy=policy,size=size,block=block,position=position,arm=arm,wall_ns=wall,p99_ns=p99,n=count,cpu_us=cpu)
                shutil.rmtree(directory)
        if fixture.exists(): shutil.rmtree(fixture)
if __name__=='__main__':
    with OUT.open('w') as out, tempfile.TemporaryDirectory(prefix='wal-native-',dir=os.getenv('RUNNER_TEMP')) as temp:
        main(Path(temp),out)

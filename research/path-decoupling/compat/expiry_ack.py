"""Kill immediately after an ordinary ACK, let the absolute deadline pass offline, reopen with the other ELF."""
import argparse
import itertools
import json
from pathlib import Path
import sys
import tempfile
import time

p = argparse.ArgumentParser()
for name in ('repository','baseline','candidate','disk','output'):
    p.add_argument(name,type=Path)
a = p.parse_args()
sys.path.insert(0, str(a.repository / 'research/encoded-engine/tcp'))
from churn import frame, reply, service, take

rows = []
for src, dst in [(a.baseline,a.candidate), (a.candidate,a.baseline)]:
    for writer,reader,checkpoint in itertools.product(('write','sync'), ('write','sync'), (False,True)):
        with tempfile.TemporaryDirectory(dir=a.disk) as scratch:
            path = Path(scratch) / 'db'
            long_key = b'\x00' * 29 + b'long'
            data = bytes(range(256)) * 256
            with service(src,path,writer) as (proc,sock,stream):
                take(sock,stream,[([b'MSET',long_key,data,b'cut',b'before',b'gone',b'old',b'permanent',b'pre'],b'OK')])
                if checkpoint:
                    take(sock,stream,[([b'NZCHECKPOINT'],b'OK')])
                now = time.time_ns() // 1_000_000
                due,future = now + 120,now + 3_600_000
                take(sock,stream,[([b'SET',b'cut',b'new',b'PXAT',str(due).encode()],b'OK'),
                                  ([b'PEXPIREAT',long_key,str(future).encode()],1),
                                  ([b'DEL',b'gone'],1),
                                  ([b'SET',b'permanent',b'last-ack'],b'OK')])
            assert proc.returncode == -9
            time.sleep(max(0, (due+2)/1000 - time.time()))
            with service(dst,path,reader) as (_,sock,stream):
                take(sock,stream,[([b'MGET',b'cut',b'gone',b'permanent',long_key],[None,None,b'last-ack',data]),
                                  ([b'PTTL',b'cut'],-2),([b'PTTL',b'permanent'],-1)])
                before=time.time_ns()//1_000_000
                sock.sendall(frame([b'PTTL',long_key])); ttl=reply(stream)
                after=time.time_ns()//1_000_000
                assert before-2 <= future-ttl <= after+2
            rows.append(dict(writer='baseline' if src==a.baseline else 'candidate',writer_policy=writer,reader_policy=reader,checkpoint=checkpoint,ack_then_sigkill=True,natural_expiry_offline=True,suffix='last-ack',ttl_roundtrip_error_bound_ms=2))
a.output.write_text(json.dumps(rows,indent=2)+'\n')

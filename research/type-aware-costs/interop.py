"""Cross between a Rust typed consumer and two independent generations of RESP servers."""
import concurrent.futures
import hashlib
import itertools
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

repo, probe, baseline, candidate, device, output = map(lambda s: Path(s).resolve(), sys.argv[1:])
sys.path.insert(0,str(repo/"research/encoded-engine/tcp"))
from churn import frame, reply, service, take

def increments(sock, reader):
    values = []
    for _ in range(8):
        sock.sendall(frame([b"INCR", b"counter"]) * 64)
        values.extend(reply(reader) for _ in range(64))
    assert values == sorted(values) and len(set(values)) == len(values)
    return values

def connect_and_increment(address):
    with socket.create_connection(address, timeout=30) as sock, sock.makefile("rb") as reader:
        return increments(sock, reader)

receipts = []
for fmt, mode, (arm, server), checkpoint in itertools.product(
        ("single","extent"), ("write","sync"), (("baseline",baseline),("candidate",candidate)), (False,True)):
    with tempfile.TemporaryDirectory(dir=device) as temp:
        db = Path(temp)/"store"
        millis = str(time.time_ns()//1000000 + 3600000)
        subprocess.run([probe,"seed",db,fmt,mode,millis],check=True)
        with service(server,db,mode) as (_,sock,reader):
            take(sock,reader,[([b"GET",b"counter"],b"9999")])
            with concurrent.futures.ThreadPoolExecutor(max_workers=4) as group:
                futures = [group.submit(connect_and_increment,sock.getpeername()) for _ in range(3)]
                values = increments(sock,reader)
                values.extend(v for future in futures for v in future.result())
            assert sorted(values) == list(range(10000,12048))
            for key,msg in [(b"max",b"-ERR increment or decrement would overflow\r\n"),(b"invalid",b"-ERR value is not an integer or out of range\r\n")]:
                sock.sendall(frame([b"INCR",key]))
                assert reader.readline() == msg
            if checkpoint: take(sock,reader,[([b"NZCHECKPOINT"],b"OK")])
            take(sock,reader,[([b"DECR",b"counter"],12046)])
        # service() sends SIGKILL, so this also covers the suffix after the last ACK.
        subprocess.run([probe,"verify",db,fmt,mode,millis],check=True)
        receipts.append(dict(format=fmt,mode=mode,server=arm,checkpoint=checkpoint,
                             incr_acks=len(values),last_ack=12046,expires_at_ms=millis))
identity = {k:hashlib.sha256(p.read_bytes()).hexdigest() for k,p in
            (("probe",probe),("baseline",baseline),("candidate",candidate))}
output.write_text(json.dumps({"binaries":identity,"windows":receipts},indent=2)+"\n")

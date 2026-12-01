"""Run only the real service_failure arm of d7277dd6 boundary80.py."""
import argparse
import hashlib
import json
import os
import tempfile
from pathlib import Path
import sys


parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("interposer", type=Path)
parser.add_argument("research", type=Path, help="pinned research/75-service checkout")
parser.add_argument("--core", type=int, default=min(os.sched_getaffinity(0)))
args = parser.parse_args()
sys.path.insert(0, str(args.research.resolve() / "round80"))
from boundary80 import frames, frame, peer, read, readback, server
args.binary = args.binary.resolve()
args.interposer = args.interposer.resolve()
receipt = dict(elf_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
               probe_ref="d7277dd69e06aa0a63a5c1ddb7aa4e4d6e60fd6a",
               control="actual inline service, same sendall, successful real fdatasync followed by injected EIO, SIGKILL/reopen", cases=[])
for operations, keys, expected in [
        ([(b'INCR', b'x'), (b'INCR', b'x')], [b'x'], ["b'1'"]),
        ([(b'SET', b'first', b'yes'), (b'SET', b'suffix', b'bad')], [b'first', b'suffix'], ["b'yes'", 'None'])]:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        gate, log, directory = root/'gate', root/'sync.log', root/'db'
        env = os.environ | dict(LD_PRELOAD=str(args.interposer), NAZO80_GATE=str(gate),
                                NAZO80_LOG=str(log), NAZO80_FAIL='1')
        with server('nazo',args.binary,args.core,directory=directory,sync=True,env=env) as (addr,p), peer(addr) as c:
            gate.touch()
            c[0].sendall(b''.join(frame(*op) for op in operations))
            reply = read(c[1])
            assert reply.startswith(b'-MISCONF') and c[1].read(1) == b''
            p.kill()
            assert p.wait() == -9
        spans = [list(map(int,r.split(','))) for r in log.read_text().splitlines()]
        assert len(spans) == 1 and spans[0][3:] == [0, -1], spans
        wal = (directory/'state.wal').read_bytes()
        assert len(frames(wal)) == 1
        recovered = readback(args,directory,keys)
        assert recovered == expected, recovered
        receipt["cases"].append(dict(commands=[[s.decode() for s in op] for op in operations], response=reply.decode().strip(),
                                     eof=True, real_sync_count=1, real_sync_rc=0, reported_sync_rc=-1,
                                     journal_records=1, journal_sha256=hashlib.sha256(wal).hexdigest(), recovered=recovered))
print(json.dumps(receipt, indent=2))

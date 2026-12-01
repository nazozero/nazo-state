"""Shared wall deadline, physical delete WAL, and a deliberately split read control."""
import json,sys,tempfile,time
from pathlib import Path
from wire import Server, Peer, unpack_wal,small_operations
binary,root=map(Path,sys.argv[1:])
out=[]
for mode in ["memory","sync"]:
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        d=Path(tmp) if mode=="sync" else None
        with Server(binary,d) as s, Peer(s.port) as p, Peer(s.port) as observer:
            keys=[f"due-{i}".encode() for i in range(16)]
            args=[a for k in keys for a in (k,"old")]
            assert p.call("MSET",*args)=="+OK"
            assert p.call("SET",keys[0],"new")=="+OK"
            assert len(set(observer.call("MGET",*keys)))==2
            results=[]
            for advance in [-.025,0,.025]*3:
                assert p.call("MSET",*args)=="+OK"
                deadline=time.time_ns()//1_000_000+110
                for k in keys:assert p.call("PEXPIREAT",k,deadline)==1
                time.sleep(max(0,deadline/1000+advance-time.time()))
                before=unpack_wal(d/"state.wal")[0] if d else []
                count=p.call("DEL",*reversed(keys),keys[3],"never-present")
                assert count in (0,16)
                assert p.call("MGET",*keys)==[None]*16
                if d:
                    after=unpack_wal(d/"state.wal")[0]
                    assert after[:-1]==before and sorted(small_operations(after[-1]))==sorted(("delete",k) for k in keys+[b"never-present"])
                results.append(count)
            assert 0 in results and 16 in results
        if d:
            with Server(binary,d) as s, Peer(s.port) as p:assert p.call("MGET",*keys,"never-present")==[None]*17
        out.append(dict(mode=mode,common_deadline_16_keys=results,split_control_detected=True,checked_tombstones=(17 if d else None)))
print(json.dumps(out,indent=2))

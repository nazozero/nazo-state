#!/usr/bin/env python3
"""Targeted real TCP read-buffer safety controls."""
import importlib.util
import json
from pathlib import Path
import socket
import tempfile

location=Path(__file__).resolve().parent/"sync-next.py"
sp=importlib.util.spec_from_file_location("sync_next",location)
w=importlib.util.module_from_spec(sp)
sp.loader.exec_module(w)
old=w.old
out={}
with old.lock(), tempfile.TemporaryDirectory(dir=w.ROOT/"data") as tmp:
    root=Path(tmp)
    for mode in ("zero","reuse"):
        data=root/mode
        data.mkdir()
        # Physical receive storage gets reused across small reads, binary values,
        # partial frames, compaction at MAX_FRAME and readable EOF.
        k=b"\xa7"*(512*1024)
        v=(bytes(range(256))*(512*1024//256))
        stats=[]
        with w.server(mode,data,root/(mode+".log")) as (addr,_,__,___):
            with old.connection(addr) as s, s.makefile("rb") as r:
                big=old.frame(b"SET",k,v)
                s.sendall(old.frame(b"SET",b"prefix",b"ok")+big[:47])
                assert r.read(5)==b"+OK\r\n"
                for at in range(47,len(big),17003):
                    s.sendall(big[at:at+17003])
                assert r.read(5)==b"+OK\r\n"
                old.exchange(s,r,old.read_reply(k,v))
                for idx in range(96):
                    kk=bytes([idx,0,255,idx])
                    payload=bytes([idx])*(7+idx)
                    old.exchange(s,r,old.write_reply(kk,payload))
                    old.exchange(s,r,old.read_reply(kk,payload))
                stats.extend(["MAX_BULK key/value fractured with preceding command",
                              "96 short binary get/set pairs after receive buffer reuse"])
            with old.connection(addr) as s, s.makefile("rb") as r:
                s.sendall(old.frame(b"SET",b"too-long",b"x"*(512*1024+1))[:100])
                assert r.readline().startswith(b"-ERR Protocol error:")
                assert r.read(1)==b""
                stats.append("overlength declaration rejected and closed")
            with old.connection(addr) as s, s.makefile("rb") as r:
                s.sendall(old.frame(b"SET",b"partial",b"v")[:-3])
                s.shutdown(socket.SHUT_WR)
                assert r.read(1)==b""
                stats.append("incomplete write plus FIN causes no ACK")
        with w.server(mode,data,root/(mode+"-reopen.log")) as (addr,_,__,___):
            with old.connection(addr) as s, s.makefile("rb") as r:
                old.exchange(s,r,old.read_reply(k,v))
                for absent in (b"too-long",b"partial"):
                    old.exchange(s,r,(old.frame(b"GET",absent),b"$-1\r\n"))
                stats.append("reopen validates original binary value and exact rejected absence")
        out[mode]=dict(passed=stats,elf_sha256=w.command_sha(w.STUDY))
print(json.dumps(out,indent=2))


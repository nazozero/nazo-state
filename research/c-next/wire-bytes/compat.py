#!/usr/bin/env python3
"""Byte-identical whole-WAL and bidirectional frozen/candidate REPL proof."""
import importlib.util
import json
from pathlib import Path
import tempfile
import time

location=Path(__file__).resolve().parent/"wire-bytes.py"
sp=importlib.util.spec_from_file_location("wire_bytes",location)
w=importlib.util.module_from_spec(sp)
sp.loader.exec_module(w)
old=w.old
blob=bytes(range(256))*16
big=bytes(range(256))*2048
deadline=str((int(time.time())+7200)*1000).encode()
commands=[
    ((b"SET",b"",b""),b"+OK\r\n"),
    ((b"SET",b"\x00\xff",b"\x80"*127),b"+OK\r\n"),
    ((b"SET",b"k128",b"\x80"*128),b"+OK\r\n"),
    ((b"SET",b"k4k",blob,b"PXAT",deadline),b"+OK\r\n"),
    ((b"GETEX",b"k4k",b"PERSIST"),old.bulk(blob)),
    ((b"SET",b"big",big),b"+OK\r\n"),
    ((b"INCR",b"counter"),b":1\r\n"),
    ((b"INCRBY",b"counter",b"-2"),b":-1\r\n"),
    ((b"SET",b"deleted",b"x"),b"+OK\r\n"),
    ((b"GETDEL",b"deleted"),old.bulk(b"x")),
    ((b"SET",b"ttl",blob,b"PXAT",deadline),b"+OK\r\n"),
]
want={b"":b"",b"\x00\xff":b"\x80"*127,b"k128":b"\x80"*128,
      b"k4k":blob,b"big":big,b"counter":b"-1",b"ttl":blob}
out={}
with old.lock(), tempfile.TemporaryDirectory(dir=w.ROOT/"data") as tmp:
    root=Path(tmp)
    for arm in ("frozen","vec","bytes"):
        directory=root/arm
        directory.mkdir()
        with w.launch(arm,directory,root/(arm+".log"),True) as (addr,_):
            with old.connection(addr) as c,c.makefile("rb") as r:
                for args,reply in commands:
                    old.exchange(c,r,(old.frame(*args),reply))
            old.verify(addr,want,want)
        wal=directory/"state.wal"
        out[arm]=dict(full_wal_sha256=w.sha(wal),bytes=wal.stat().st_size,
                      elf_sha256=w.sha(w.ARMS.get(arm,w.FROZEN)))
    assert len({a["full_wal_sha256"] for a in out.values()})==1,out
    transfers=[]
    for index,(src,dst) in enumerate((("frozen","bytes"),("bytes","frozen"))):
        directory=root/src
        with w.launch(dst,directory,root/(src+"-as-"+dst+".log"),True) as (addr,_):
            old.verify(addr,want,want)
            with old.connection(addr) as c,c.makefile("rb") as r:
                old.exchange(c,r,(old.frame(b"GET",b"deleted"),b"$-1\r\n"))
                old.exchange(c,r,(old.frame(b"EXISTS",b"",b"ttl",b"k4k",b"deleted"),b":3\r\n"))
                c.sendall(old.frame(b"PTTL",b"ttl"))
                assert 0<int(r.readline()[1:])<=7200000
                old.exchange(c,r,old.write_reply(b"cross",blob))
        with w.launch(src,directory,root/(src+"-again.log"),True) as (addr,_):
            old.verify(addr,want,want)
            old.verify(addr,[b"cross"],{b"cross":blob})
        transfers.append(dict(direction=[src,dst,src],verified=len(want)+1,
                              final_wal_sha256=w.sha(directory/"state.wal")))
    assert transfers[0]["final_wal_sha256"]==transfers[1]["final_wal_sha256"]
print(json.dumps(dict(fixture_wal=out, fixture_commands=len(commands),
                      complete_wal_bytes_equal=True, cross_open=transfers),indent=2))


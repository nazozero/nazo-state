"""Unacknowledged short EOF, repeated interruption inside open, and complete CRC rejection."""
import argparse, csv, os, signal, struct, subprocess, tempfile
from pathlib import Path

p=argparse.ArgumentParser(description=__doc__)
for k in ("binary","work","receipt"):p.add_argument(k,type=Path)
a=p.parse_args(); a.binary=a.binary.resolve()
with tempfile.TemporaryDirectory(dir=a.work) as directory, a.receipt.open("w",newline="") as f:
    root=Path(directory); db=root/"db"; wal=db/"state.wal"; shim=root/"reopen.so"
    subprocess.run(["cc","-O2","-Wall","-Werror","-shared","-fPIC",Path(__file__).with_name("reopen.c"),"-o",shim],check=True)
    def call(mode,*args,env=None):
        return subprocess.run([a.binary,db,mode,*args],env=env,capture_output=True,text=True,timeout=20)
    call("init").check_returncode()
    sent=call("run","2"); sent.check_returncode()
    assert sent.stdout.count("ack ")==12 and "checkpoint ok" in sent.stdout
    check=call("check");check.check_returncode();assert check.stdout.count(" 2\n")==12
    base=wal.read_bytes()
    w=csv.writer(f);w.writerow(["tail","operation","side","returncode","visible_wal_size","witness"])
    for tailname,tail in [("short-header",b"1"*9),("short-payload",struct.pack("<QQI",32,2**64-33,0)+b"12")]:
        with wal.open("ab") as out:out.write(tail)
        for op,side in [("truncate","before"),("truncate","before"),("truncate","after"),("file-sync","before"),("file-sync","after"),("dir-sync","before"),("dir-sync","after")]:
            r=call("check",env=dict(os.environ,LD_PRELOAD=str(shim),OPEN_CUT=op,OPEN_SIDE=side))
            assert r.returncode==-signal.SIGKILL and "reopen cut" in r.stderr,(op,side,r)
            w.writerow([tailname,op,side,r.returncode,wal.stat().st_size,1])
        r=call("check");r.check_returncode();assert r.stdout==check.stdout and wal.read_bytes()==base
        w.writerow([tailname,"reopen","complete",0,len(base),1])
    # Corrupt every complete frame individually, preserving length and the exact trailing frames.
    offset=8; frame=0
    while offset<len(base):
        length,=struct.unpack_from("<Q",base,offset)
        changed=bytearray(base);changed[offset+16]^=1;wal.write_bytes(changed)
        r=call("check")
        assert r.returncode and "checksum mismatch" in r.stderr and not r.stdout,(frame,r)
        w.writerow(["full-crc",f"frame-{frame}","reject",r.returncode,wal.stat().st_size,1])
        frame+=1;offset+=20+length
    assert offset==len(base) and frame>=5
    wal.write_bytes(base);assert call("check").stdout==check.stdout
print("passed repeated interrupted recovery and strict CRC rejection")

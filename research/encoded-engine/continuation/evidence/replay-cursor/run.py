"""Run against two reopen executables built from the same private-replay source plus/minus cursor patch."""
import csv
import hashlib
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

base, modified, work, output = map(Path,sys.argv[1:5])
cpu = sys.argv[5]
with output.open("w") as f:
    out=csv.writer(f, lineterminator="\n")
    out.writerow("case round arm n keys width batch elapsed_ns cpu_ns hwm_kib pss_kib wal_sha256".split())
    for case,n,keys,width,batch in [("single",65536,65536,8,1),("batch",65536,65536,8,32),("overwrite",4096,32,16384,1),("cross-window",256,256,131072,1),("dense-deletes",1,1,8,1)]:
        with tempfile.TemporaryDirectory(dir=work) as d:
            inputs=list(map(str,[d,n,keys,width,batch]))
            subprocess.run([base,"seed",*inputs],check=True)
            wal=Path(d)/"state.wal"
            if case=="dense-deletes":
                payload=bytes([0xfe,0xff,1])+bytes([1,0])*32766
                size=len(payload)
                header=struct.pack("<QQI",size,(2**64-1)^size,zlib.crc32(payload))
                with wal.open("ab") as w:
                    for _ in range(32):
                        w.write(header)
                        w.write(payload)
            with wal.open("rb") as w:
                digest=hashlib.file_digest(w,"sha256").hexdigest()
            for r in range(8):
                order=[("descriptors",base),("cursor",modified)]
                if r%2:order.reverse()
                for name,binary in order:
                    res=subprocess.check_output(["taskset","-c",cpu,binary,"write",*inputs],text=True)
                    out.writerow([case,r+1,name,n,keys,width,batch,*res.strip().split(","),digest]);f.flush()

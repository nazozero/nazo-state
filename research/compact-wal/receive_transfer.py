"""Rank a pre-parsed TCP receive-buffer transfer in full large-value lifecycles.
Usage: python3 research/.../receive_transfer.py OUTPUT.csv (Linux, Rust 1.100).
The published implementation is left untouched. The prototype only handles an
entire plain SET that is the sole frame in the receive buffer.
"""
import csv
import itertools
import math
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess
import sys
import tempfile
import time

ROOT = Path.cwd()
sys.path.insert(0, str(ROOT/"research/full-path-after-139"))
import mget_peer as peer

def edit(path, anchor, replacement):
    data = path.read_text()
    assert data.count(anchor) == 1, anchor
    path.write_text(data.replace(anchor,replacement))

def build(directory, enabled):
    for name in ("src","crates"):
        shutil.copytree(ROOT/name,directory/name)
    for name in ("Cargo.toml","Cargo.lock","rust-toolchain.toml","README.md"):
        shutil.copyfile(ROOT/name,directory/name)
    if enabled:
        p = directory/"crates/nazo-state-server/src"
        anchor = "    const MAY_BLOCK: bool = false;"
        edit(p/"engine.rs",anchor,anchor+"""
    fn take_input_set(&self, _decoder: &crate::resp::Decoder, _input: &mut Vec<u8>) -> io::Result<bool> {
        Ok(false)
    }
""")
        anchor = "    type Bytes = [u8];"
        edit(p/"memory.rs",anchor,anchor+"""
    fn take_input_set(&self, decoder: &crate::resp::Decoder, input: &mut Vec<u8>) -> io::Result<bool> {
        let args = decoder.command(input);
        if args.len() != 3 || !args.at(0).eq_ignore_ascii_case(b"SET") { return Ok(false) }
        let len = args.at(2).len();
        if len < crate::DIRECT_BULK { return Ok(false) }
        let key = args.at(1).to_vec();
        let start = input.len() - len - 2;
        input.copy_within(start..start+len, 0);
        input.truncate(len);
        let val = std::mem::take(input);
        Memory::update(self, &key, |_| (Change::Put { value:val, expires_at:None }, ()))?;
        // Enabled only for a separate untimed census.
        static CENSUS: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        if let Some(path) = CENSUS.get_or_init(|| std::env::var_os("NAZO_INPUT_CENSUS").map(Into::into)) {
            use std::io::Write;
            std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(b"x")?;
        }
        Ok(true)
    }
""")
        anchor="                let mut reply = self.tx.len();"
        edit(p/"main.rs",anchor,"""                if !E::MAY_BLOCK && self.decoder.start == 0 && end == self.rx.len() && end >= DIRECT_BULK
                    && db.take_input_set(&self.decoder, &mut self.rx)?
                {
                    self.decoder.consumed(0);
                    self.tx.extend_from_slice(resp::OK);
                    break;
                }
"""+anchor)
    env=dict(os.environ,CARGO_TARGET_DIR=str(directory/"target"))
    subprocess.run(["cargo","build","--locked","--release","-p","nazo-state-server"],
                   env=env,cwd=directory,check=True)
    return directory/"target/release/nazo-state-server"

def pss(pid):
    line=next(x for x in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines() if x.startswith("Pss:"))
    return int(line.split()[1])

def faults(pid):
    return int(Path(f"/proc/{pid}/stat").read_text().rsplit(")",1)[1].split()[7])

def workload(sock, shape, pid):
    import socket
    op,pipeline,width,steps=shape
    sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    keys=[f"big-{i}".encode() for i in range(pipeline)]
    stream=sock.makefile("rb",buffering=65536)
    def exchange(request, expected):
        sock.sendall(request)
        assert stream.read(len(expected)) == expected
    def get_bulk(value):
        return b"$%d\r\n" % len(value)+value+b"\r\n"
    values=[[bytes([48+j+i*16])*width for i in range(pipeline)] for j in range(2)]
    puts=[b"".join(peer.frame([b"SET",k,v]) for k,v in zip(keys,vs)) for vs in values]
    deletes=b"".join(peer.frame([b"GETDEL" if op=="GETDEL" else b"DEL",k]) for k in keys)
    removes=[b"".join(get_bulk(v) for v in vs) if op=="GETDEL" else b":1\r\n"*pipeline for vs in values]
    ok=b"+OK\r\n"*pipeline
    def cycle(i):
        exchange(puts[i%2],ok)
        if op!="overwrite":
            exchange(deletes,removes[i%2])
    for i in range(8):
        cycle(i)
    f0=faults(pid)
    tclock=(~pid<<3)|2
    c0=time.clock_gettime_ns(tclock)
    start=time.monotonic_ns()
    samples=[]
    for i in range(steps):
        before=time.monotonic_ns()
        cycle(i)
        samples.append(time.monotonic_ns()-before)
    elapsed=time.monotonic_ns()-start
    cpu=time.clock_gettime_ns(tclock)-c0
    minor=faults(pid)-f0
    if op=="overwrite":
        exchange(b"".join(peer.frame([b"GET",k]) for k in keys),b"".join(get_bulk(v) for v in values[(steps-1)%2]))
        exchange(deletes,removes[0])
    exchange(b"".join(peer.frame([b"GET",k]) for k in keys),b"$-1\r\n"*pipeline)
    low=pss(pid)
    exchange(puts[0],ok)
    live=pss(pid)
    exchange(deletes,removes[0])
    stream.close()
    return elapsed/(pipeline*steps),cpu/(pipeline*steps),sorted(samples)[math.ceil(.99*steps)-1],minor/(pipeline*steps),low,live

def slow(sock,shape,pid):
    import socket
    with sock.makefile("rb",buffering=65536) as ready:
        before=pss(pid)
        stalled=[]
        try:
            for i in range(4):
                other=socket.create_connection(sock.getpeername(),timeout=5)
                stalled.append(other)
                other.sendall(b"*3\r\n$3\r\nSET\r\n$4\r\nslow\r\n$8388608\r\n"+b"x"*2048)
            time.sleep(.05)
            sock.sendall(peer.frame([b"PING"])+peer.frame([b"GET",b"slow"]))
            assert ready.read(12)==b"+PONG\r\n$-1\r\n"
            return before,pss(pid)
        finally:
            for other in stalled:other.close()

def main():
    output = Path(sys.argv[1]).resolve()
    cpus=sorted(os.sched_getaffinity(0))
    server=str(cpus[0])
    os.sched_setaffinity(0,{cpus[-1]}) if len(cpus)>1 else None
    with tempfile.TemporaryDirectory() as tmp:
        tmp=Path(tmp)
        a=build(tmp/"baseline",False)
        b=build(tmp/"transfer",True)
        arms={"A":a,"X":a,"B":b}
        peer.workload=workload
        shapes=[(op,n,512*1024,128) for op in ("DEL","GETDEL") for n in (1,4)]+[("overwrite",1,512*1024,128)]
        ratios={}
        with output.open("w",buffering=1) as f:
            w=csv.writer(f); w.writerow(["round","arm","op","pipe","width","cycles","wall_ns_key","cpu_ns_key","batch_p99_ns","minflt_key","idle_pss_kib","live_pss_kib"])
            for i,order in enumerate(itertools.permutations(arms)):
                for shape in (shapes if i%2==0 else list(reversed(shapes))):
                    rows={}
                    for arm in order:
                        rows[arm]=peer.run(arm,arms[arm],server,shape)
                        w.writerow([i,arm,*shape,*rows[arm]])
                    ratios.setdefault(shape,[]).append([rows["B"][k]/math.sqrt(rows["A"][k]*rows["X"][k]) if rows["A"][k]*rows["X"][k] else 0.0 for k in range(6)])
        for shape,rs in ratios.items():
            print("RX",shape,"wall/cpu/p99/minflt/idle/live",*[round(median(x),4) for x in zip(*rs)],flush=True)
        for op,p,w,n in shapes:
            path=tmp/f"hits-{op}-{p}"
            os.environ["NAZO_INPUT_CENSUS"]=str(path)
            peer.run("B",b,server,(op,p,w,8))
            # 8 warmup SETs, 8 measured SETs and one final materialization, each of width p.
            print("RX_CENSUS",op,p,path.stat().st_size if path.exists() else 0,17*p,flush=True)
        del os.environ["NAZO_INPUT_CENSUS"]
        peer.workload=slow
        for arm in "AB":
            print("RX_PARTIAL",arm,*peer.run(arm,arms[arm],server,None),flush=True)
if __name__=="__main__":
    main()

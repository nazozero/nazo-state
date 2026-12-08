"""Run on Linux with an ordinary disk: wal.py BASE_CHECKOUT HEAD_CHECKOUT OUTPUT_DIR."""
import concurrent.futures
import csv
import hashlib
import importlib.util
import os
from pathlib import Path
import shutil
import signal
import socket
import statistics
import struct
import zlib
import subprocess
import sys
import tempfile
import threading
import time
import zipfile

BASE, HEAD, OUT = map(lambda p: Path(p).resolve(), sys.argv[1:4])
OUT.mkdir(parents=True, exist_ok=True)
CORES = os.getenv("NAZO_BENCH_CPU") or ",".join(map(str, sorted(os.sched_getaffinity(0))[:2]))
CARGO = os.getenv("CARGO", "cargo")
HERE = Path(__file__).resolve().parent
DISK = Path(os.getenv("NAZO_BENCH_DISK", OUT))
DISK.mkdir(parents=True, exist_ok=True)
if subprocess.check_output(["stat","-f","-c","%T", DISK], text=True).strip() in {"tmpfs", "ramfs"}:
    raise RuntimeError("ordinary WAL shared flush needs a disk-backed directory")


def wait_file(path, proc):
    end = time.monotonic() + 30
    while not path.exists():
        if proc.poll() is not None or time.monotonic() > end:
            raise RuntimeError(f"missing {path.name}, process status {proc.poll()}")
        time.sleep(.005)


def build(src, directory, archive, label):
    directory.mkdir()
    for d in ["src", "crates"]:
        shutil.copytree(src/d, directory/d)
    for f in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"]:
        shutil.copy(src/f, directory/f)
    examples = directory/"crates/nazo-state-server/examples"
    examples.mkdir(exist_ok=True)
    (examples/"groups.rs").write_bytes(archive.read("overlap/consumers/groups.rs"))
    shutil.copy(HERE/"wal_contract.rs", examples/"wal_contract.rs")
    with (directory/"src/durable/overlap.rs").open("a") as out:
        hooks = """
impl<const SYNC: bool> PersistentStore<SYNC> {
    pub fn study_shard(&self, key: &[u8]) -> usize { self.inner.write_route(key).1 }
    pub fn study_waiting(&self, key: &[u8]) -> usize {
        STUDY_READ_QUEUE
        q.entries.len() + usize::from(q.active)
    }
}
"""
        if "OnceLock<Box<overlap::Lane>>" in (directory/"src/durable.rs").read_text():
            queue = """let Some(lane) = self.put_lanes[self.study_shard(key)].get() else { return 0; };
        let q = lane.queue.lock();"""
        else:
            queue = "let _ = key; let q = self.put_lanes[0].queue.lock();"
        hooks = hooks.replace("STUDY_READ_QUEUE", queue)
        if "OnceLock<Box<overlap::Lane>>" in (directory/"src/durable.rs").read_text():
            enumeration = """
        let live = self.put_lanes.iter().filter_map(|slot|slot.get());
        let mut count=0;let mut waiting=0;
        for lane in live {count += 1;let q=lane.queue.lock();waiting+=q.entries.len()+usize::from(q.active);}
        (std::mem::size_of_val(&*self.put_lanes),count,count*std::mem::size_of::<Lane>(),waiting)
"""
        else:
            enumeration = """
        (std::mem::size_of_val(&*self.put_lanes),self.put_lanes.len(),0,0)
"""
        hooks += """
static STUDY_BYPASS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
impl<const SYNC: bool> PersistentStore<SYNC> {
    pub fn study_bypassed(&self) -> usize {STUDY_BYPASS.load(Ordering::Relaxed)}
    pub fn study_coordination(&self) -> (usize,usize,usize,usize) { ENUMERATE }
}
""".replace("ENUMERATE",enumeration)
        out.write(hooks)
    overlap = directory/"src/durable/overlap.rs"
    source = overlap.read_text()
    if "try_group_slot()" in source:
        start = source.index("pub(super) fn original_put")
        end = source.index("pub(super) fn blind_put",start)
        part = source[start:end]
        old = "direct.unwrap_or_else(|| native.write())"
        assert part.count(old)==1
        source=source[:start]+part.replace(old,"direct.unwrap_or_else(|| {STUDY_BYPASS.fetch_add(1, Ordering::Relaxed);native.write()})")+source[end:]
        overlap.write_text(source)
    dur = directory/"src/durable.rs"
    source = dur.read_text()
    gate = "let mut completed = self.checkpoint.lock();" if "checkpoint_capture" in source else "let _checkpoint = self.checkpoint.lock();"
    assert source.count(gate)==1
    hook = """
        if let Some(file) = std::env::var_os("CUT_ENTERS") {
            use std::io::Write;
            std::fs::OpenOptions::new().append(true).create(true).open(file)?.write_all(b"e")?;
        }
        """
    dur.write_text(source.replace(gate,hook+gate))
    target = directory.parent/"target"
    env = {**os.environ, "CARGO_TARGET_DIR": str(target)}
    subprocess.run([CARGO, "build", "--locked", "--release", "-p", "nazo-state-server",
                    "--bin", "nazo-state-server", "--example", "groups",
                    "--example", "wal_contract"], cwd=directory, env=env, check=True)
    result = {}
    for exe in ["examples/groups","examples/wal_contract","nazo-state-server"]:
        actual = target/"release"/exe
        copy = directory.parent/(label+"-"+actual.name)
        shutil.copy(actual,copy)
        result[actual.name] = str(copy)
    return result


def wal_frames(path):
    raw=path.read_bytes()
    assert raw[:8]==b"NZSTATE1"
    pos=8
    while pos<len(raw):
        length,inverted,crc=struct.unpack_from("<QQI",raw,pos)
        assert inverted == (length ^ 0xffffffffffffffff)
        pos+=20
        payload=raw[pos:pos+length]
        assert len(payload)==length and zlib.crc32(payload)==crc
        pos+=length
        yield payload
    assert pos==len(raw)


def contracts(binaries, hold, root, report):
    for mode in ["allow", "error", "pre-kill", "ack-kill"]:
        with tempfile.TemporaryDirectory(dir=root) as temp:
            d = Path(temp)
            env = {**os.environ, "LD_PRELOAD":str(hold), "ARM_FILE":str(d/"arm"),
                   "HIT_FILE":str(d/"hit"), "GO_FILE":str(d/"go")}
            if mode == "error":
                env["FAIL_SYNC"] = "1"
            p = subprocess.Popen([binaries["B"]["wal_contract"],d,mode], env=env)
            try:
                wait_file(d/"hit",p)
                assert not list(d.glob("ack-*"))
                if mode == "pre-kill":
                    p.kill()
                else:
                    (d/"go").touch()
                    wait_file(d/"done",p)
                    assert len(list(d.glob("ack-*"))) == (0 if mode == "error" else 16)
                    if mode == "ack-kill":
                        p.kill()
                status = p.wait(timeout=10)
                assert status == (-signal.SIGKILL if "kill" in mode else 0), status
            finally:
                if p.poll() is None:
                    p.kill()
                    p.wait()
            # Every frame was completely written when the injected fdatasync began.
            # Reopen on the same running kernel, with the independent BASE reader.
            subprocess.run([binaries["A"]["wal_contract"],d,"verify"],check=True)
            keys=(d/"key-order").read_bytes()
            last=[bytes([1,0,8])+keys[8*i:8*i+8]+bytes([8])+i.to_bytes(8,"little")+bytes([0]) for i in range(16)]
            frames=list(wal_frames(d/"db/state.wal"))
            assert len(frames)==21 and frames[-16:]==last
            label=mode if mode!="error" else mode+" "+(d/"errno").read_text()
            report.writerow(["embedded", label, "pass"])


def req(*parts):
    return (b"*%d\r\n"%len(parts)
            + b"".join(b"$%d\r\n"%len(v)+v+b"\r\n" for v in parts))


class Server:
    def __init__(self, exe, directory, mode):
        self.p = subprocess.Popen(["taskset","-c",CORES,exe,"127.0.0.1:0","16",directory,mode],
                                  stdout=subprocess.PIPE)
        self.port = int(self.p.stdout.readline().strip().rsplit(b":",1)[1])
    def peer(self):
        s = socket.create_connection(("127.0.0.1",self.port), timeout=10)
        s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        return s, s.makefile("rb")
    def close(self):
        self.p.kill()
        self.p.wait(timeout=5)
        self.p.stdout.close()


def tcp(exe, reader, directory, size, hot, count=80):
    # A real Write opener selects the ordinary NZSTATE1 WAL before Sync opens it.
    seed = Server(exe,directory,"write")
    seed.close()
    server = Server(exe,directory,"sync")
    n = 4
    barrier = threading.Barrier(n)
    def loop(i):
        key = b"tcp" if hot else b"tcp-%d"%i
        s,f = server.peer()
        barrier.wait()
        rows = []
        try:
            for j in range(count):
                value = bytes([i,j])* (size//2)
                start = time.monotonic_ns()
                s.sendall(req(b"SET",key,value))
                assert f.readline() == b"+OK\r\n"
                rows.append((start,time.monotonic_ns()))
        finally:
            f.close()
            s.close()
        return rows
    try:
        with concurrent.futures.ThreadPoolExecutor(n) as pool:
            rows = sum(pool.map(loop,range(n)), [])
    finally:
        server.close()
    server = Server(reader,directory,"write")
    try:
        s,f=server.peer()
        for i in range(1 if hot else n):
            s.sendall(req(b"GET",b"tcp" if hot else b"tcp-%d"%i))
            assert f.readline()==b"$%d\r\n"%size
            val=f.read(size)
            assert f.read(2)==b"\r\n"
            writer=val[0] if hot else i
            assert writer<n and val==bytes([writer,count-1])*(size//2)
        f.close()
        s.close()
    finally:
        server.close()
    p99 = sorted(b-a for a,b in rows)[(99*len(rows)+99)//100-1]/1000
    return len(rows)*1e9/(max(b for a,b in rows)-min(a for a,b in rows)),p99


def cut_control(exe, directory, report):
    for path, value in [(directory/"a",b"owner"),(directory/"b",b"foreign")]:
        srv=Server(exe,path,"write")
        s,f=srv.peer()
        s.sendall(req(b"SET",b"k",value)+req(b"NZCHECKPOINT"))
        assert [f.readline(),f.readline()]==[b"+OK\r\n"]*2
        s.close(); f.close(); srv.close()
    a,b=directory/"a",directory/"b"
    srv=Server(exe,a,"write")
    s,f=srv.peer()
    s.sendall(req(b"NZCHECKPOINT"))
    assert f.readline()==b"+OK\r\n"
    os.replace(b/"state.wal",a/"state.wal")
    c=directory/"skip"
    c.mkdir()
    shutil.copy(a/"state.wal",c/"state.wal")
    s.sendall(req(b"GET",b"k"))
    assert f.readline()==b"$5\r\n" and f.read(7)==b"owner\r\n"
    s.sendall(req(b"NZCHECKPOINT"))
    assert f.readline()==b"+OK\r\n"
    s.close(); f.close(); srv.close()
    for path,expected in [(a,b"owner"),(c,b"foreign")]:
        srv=Server(exe,path,"write")
        s,f=srv.peer(); s.sendall(req(b"GET",b"k"))
        assert f.readline()==b"$%d\r\n"%len(expected) and f.read(len(expected)+2)==expected+b"\r\n"
        s.close(); f.close(); srv.close()
    report.writerow(["checkpoint","foreign pathname: skipped rebuild recovers foreign, real cut restores owner","pass"])


with tempfile.TemporaryDirectory(dir=DISK) as tmp:
    root = Path(tmp)
    archive_name = BASE/"research/full-path-after-142/receipts.zip"
    with zipfile.ZipFile(archive_name) as archive:
        for name in ["overlap/windows.py","overlap/consumers/flush_trace.c","overlap/consumers/queue_hold.c"]:
            (root/Path(name).name).write_bytes(archive.read(name))
        binaries={a:build(path,root/a,archive,a) for a,path in [("A",BASE),("B",HEAD)]}
    with (OUT/"binaries.txt").open("w") as out:
        for arm, exes in binaries.items():
            for name,path in exes.items():
                print(arm,name,hashlib.sha256(Path(path).read_bytes()).hexdigest(),file=out)
    for name in ["flush_trace","queue_hold"]:
        subprocess.run(["cc","-O2","-fPIC","-shared",root/(name+".c"),"-o",root/(name+".so")],check=True)
    spec=importlib.util.spec_from_file_location("wal_windows",root/"windows.py")
    mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
    subprocess.run([sys.executable,HERE/"tcp_checkpoint.py",binaries["A"]["nazo-state-server"],
                    binaries["B"]["nazo-state-server"],OUT,root],check=True)
    with (OUT/"coordination.csv").open("w") as out:
        print("case,shards,slot_storage_bytes,active_lanes,heap_lane_bytes,ready_pss_kib,total_pss_kib",file=out)
        for arm in ["A","B"]:
            with tempfile.TemporaryDirectory(dir=root) as d:
                result=subprocess.check_output([binaries[arm]["wal_contract"],d,"layout"],text=True)
                out.write(result.replace("layout,",arm+"-layout,"))
        if "try_group_slot" in (HEAD/"src/commit.rs").read_text():
            with tempfile.TemporaryDirectory(dir=root) as d:
                result=subprocess.check_output([binaries["B"]["wal_contract"],d,"saturated"],text=True)
                frames=list(wal_frames(Path(d)/"db/state.wal"))
                assert len(frames)==80
                out.write(result)
    with (OUT/"contracts.csv").open("w",newline="") as out:
        w=csv.writer(out);w.writerow(["path","case","status"])
        contracts(binaries,root/"queue_hold.so",root,w)
        cut_control(binaries["B"]["nazo-state-server"],root,w)
    with (OUT/"embedded.csv").open("w",newline="") as out:
        w=csv.writer(out);w.writerow("round arm mode threads width calls fdatasync rate p99_us cpu_ns_process_per_op rss_kib wal_bytes median_flush_us".split())
        panels=[("same-shard",4,16384,120),("hot",4,16384,120),("distinct",4,16384,120),
                ("two-same",8,16384,60),("two-hot",8,16384,60),("same-shard",8,262144,12)]
        for i in range(6):
            for mode,n,size,calls in panels[::1 if i%2==0 else -1]:
                for arm in ("AB" if i%2==0 else "BA"):
                    row=mod.run(binaries[arm]["groups"],root,str(root/"flush_trace.so"),CORES,mode,n,size,calls)
                    w.writerow([i,arm,mode,n,size,calls,*row]);out.flush()
    with (OUT/"tcp.csv").open("w",newline="") as out:
        w=csv.writer(out);w.writerow(["round","arm","hot","size","rate","p99_us"])
        for i in range(6):
            for hot in [False,True]:
                for arm in ("AB" if i%2==0 else "BA"):
                    with tempfile.TemporaryDirectory(dir=root) as db:
                        w.writerow([i,arm,int(hot),16384,*tcp(binaries[arm]["nazo-state-server"],
                                   binaries["A" if arm=="B" else "B"]["nazo-state-server"],Path(db),16384,hot)])
                        out.flush()

    noise_spec=importlib.util.spec_from_file_location("wal_noise",HERE/"wal_noise.py")
    noise=importlib.util.module_from_spec(noise_spec);noise_spec.loader.exec_module(noise)
    noise.compare(root,OUT,mod,binaries,CORES,Server,req)

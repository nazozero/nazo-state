"""Native read-only replay of an experimental ordinary WAL. Run from repository:
python3 research/compact-wal/rescue_native.py OUT.csv DISK_DIR [--rounds 3]
Two private tags used across the experiments differ. This driver emits tag 5 with nullable UTC.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

import rescue as model

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
prior = model.prior


def prepare(dst):
    for path in ("Cargo.toml", "Cargo.lock", "README.md", "rust-toolchain.toml"):
        shutil.copy(ROOT / path, dst / path)
    for sub in ("src", "crates"):
        shutil.copytree(ROOT / sub, dst / sub)
    def edit(path, needle, new):
        f = dst / path
        s = f.read_text()
        assert s.count(needle) == 1, (path, needle)
        f.write_text(s.replace(needle, new))
    edit("src/durable.rs", "}\n\nimpl Operation<&[u8], &[u8]> {",
         "    Rescue { key: K, expires_at: Option<SystemTime> },\n}\n\nimpl Operation<&[u8], &[u8]> {")
    edit("src/durable.rs", "            Self::Delete { key } => table.restore(key, None, None),",
         '            Self::Rescue { .. } => return Err(invalid("private research record")),\n'
         "            Self::Delete { key } => table.restore(key, None, None),")
    (dst/"src/durable.rs").open("a").write("\npub(crate) mod research_rescue;\n")
    (dst/"src/lib.rs").open("a").write('\n#[cfg(feature="persistence")] pub use durable::research_rescue::run as research_rescue;\n')
    shutil.copy(HERE/"rescue_native.rs",dst/"src/durable/research_rescue.rs")
    # The ordinary reader uses its production length, complement and torn-tail rules.
    # An analysis-only scan never truncates the original file.
    j = dst/"src/journal.rs"
    s=j.read_text()
    f=s[s.index("fn recover(\n"):s.index("\nfn invalid(", s.index("fn recover(\n"))]
    cut="    if valid_end != length {\n        file.set_len(valid_end)?;\n    }"
    assert cut in f
    j.open("a").write("\n"+f.replace("fn recover(", "pub(crate) fn research_scan(").replace(cut,""))
    # Expose the production large-frame streaming decoder to the same visitor
    # used for buffered frames. Error priority remains I/O, CRC, syntax, replay.
    r=dst/"src/durable/byte_recovery.rs"
    s=r.read_text()
    f=s[s.index("pub(super) fn read_operations("):s.index("\n#[cfg(all(test",s.index("pub(super) fn read_operations("))]
    params="    table: &mut ByteStore,\n    wall: SystemTime,\n    mono: Instant,"
    assert params in f and "op.replay(table, wall, mono)" in f
    r.open("a").write("\n"+f.replace("fn read_operations(","fn research_visit(").replace(params,"    apply: &mut impl FnMut(BorrowedOperation<'_>) -> io::Result<()>,").replace("op.replay(table, wall, mono)","apply(op)"))
    b = dst/"src/byte_memory/mod.rs"
    b.open("a").write("""
#[cfg(feature="persistence")]
impl ByteStore {
    pub(crate) fn research_change_deadline(&mut self,k:&[u8],at:Option<Instant>)->bool {
        let (hash,s)=self.write_route(k);
        let table=self.shards[s].table.get_mut();
        let Some(bucket)=table.find(hash,k) else {return false};
        table.set_deadline(bucket,at);
        self.note(&self.shards[s],k,at);
        true
    }
    pub(crate) fn research_row(&self,k:&[u8],mono:Instant)->Option<(Vec<u8>,Option<Instant>)> {
        let (hash,s)=self.write_route(k);
        let table=self.shards[s].table.read();
        let (_,r)=table.locate(hash,k,||mono)?;
        r.map(|e|(e.value.to_vec(),e.expires_at))
    }
}
""")
    (dst/"examples").mkdir(exist_ok=True)
    (dst/"examples/rescue_replay.rs").write_text("""
#[repr(C)]
struct Timespec { sec:i64, ns:i64 }
unsafe extern "C" { fn clock_gettime(clock:i32, stamp:*mut Timespec)->i32; }
fn cpu() -> u64 {
    let mut t=Timespec{sec:0,ns:0};
    assert_eq!(unsafe{clock_gettime(3,&mut t)},0);
    t.sec as u64 * 1_000_000_000 + t.ns as u64
}
fn main()->std::io::Result<()> { nazo_state::research_rescue(cpu) }
""")


def expiry(k,d):
    return b"\x01\x05"+prior.length(k)+prior.times(d)


def patches(full,delta):
    # One complete checkpoint-style PUT frame larger than the streaming window,
    # followed by witnessed field updates, resurrections, overwrites and deletes.
    n=256
    live={}
    initial=[]
    for i in range(n):
        k=i.to_bytes(4,"big")
        v=bytes([i % 17])*4096
        initial.append(prior.put(k,v,prior.PAST)[1:])
        live[k]=(v,prior.PAST)
    with full.open("wb") as a, delta.open("wb") as b:
        for f in (a,b):
            f.write(model.MAGIC)
            prior.frame(f,prior.var(n)+b"".join(initial))
        for i in range(0,n,4):
            k=i.to_bytes(4,"big")
            v,d=live[k]
            off=27
            patch=b"\x01\x04"+prior.length(k)+prior.var(off)+prior.var(d)+b"\x00"+prior.length(b"XY")
            v=v[:off]+b"XY"+v[off+2:]
            prior.frame(b,patch)
            prior.frame(a,prior.put(k,v,d))
            # Finite field was already expired relative to restart, then revived.
            prior.frame(a,prior.put(k,v,None))
            prior.frame(b,expiry(k,None))
            v=v[:5]+b"x"+v[6:]
            prior.frame(a,prior.put(k,v,None))
            prior.frame(b,b"\x01\x03"+prior.length(k)+prior.var(5)+prior.length(b"x"))
            if i%16 == 0:
                for f in (a,b): prior.frame(f,b"\x01\x01"+prior.length(k))
                del live[k]
            elif i%16 == 4:
                v,d=b"replacement",prior.FUTURE
                for f in (a,b): prior.frame(f,prior.put(k,v,d))
                live[k]=v,d
            else:
                live[k]=v,None
    rows={k:s for k,s in live.items() if model.visible(s[1])}
    return len(rows),model.digest(rows)


def check_errors(binary,tmp):
    key=b"\x00"*4
    base=tmp/"error.wal"
    expected=tmp/"state"
    def proc(ok):
        original=base.read_bytes()
        p=subprocess.run([binary,base,"delta","1",expected],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
        assert (p.returncode==0)==ok,(ok,p.stderr)
        assert base.read_bytes()==original
    with base.open("wb") as f:
        f.write(model.MAGIC)
        prior.frame(f,expiry(key,None))
    proc(False)
    with base.open("wb") as f:
        f.write(model.MAGIC)
        prior.frame(f,prior.put(key,b"ab",prior.PAST))
        prior.frame(f,expiry(key,None))
        prior.frame(f,b"\x01\x03"+prior.length(key)+prior.var(2)+prior.length(b"X"))
    proc(False)
    with base.open("wb") as f:
        f.write(model.MAGIC)
        prior.frame(f,prior.put(key,b"ab",prior.PAST))
        prior.frame(f,expiry(key,None))
    data=base.read_bytes()
    for tail in (b"x",bytes(19)):
        base.write_bytes(data+tail)
        proc(True)
    bad=bytearray(data);bad[-1]^=1
    base.write_bytes(bad)
    proc(False)


def run(binary,output,root,rounds):
    import csv
    root.mkdir(parents=True,exist_ok=True)
    prior.expiry=expiry
    with tempfile.TemporaryDirectory(dir=root) as work:
        check_errors(binary,Path(work))
    with output.open("w",newline="") as f:
        w=csv.writer(f)
        w.writerow("case round policy wal_bytes rows scans rescued wall_ns cpu_ns peak_KiB sha256".split())
        for case in ("none","sparse","all","revivals","wide-none","fields-checkpoint"):
            with tempfile.TemporaryDirectory(dir=root) as work:
                tmp=Path(work)
                full,delta=tmp/"full.wal",tmp/"delta.wal"
                cnt,expected=patches(full,delta) if case=="fields-checkpoint" else model.build(full,delta,case)
                n=131072 if case=="wide-none" else 256 if case=="fields-checkpoint" else 2048
                dump=tmp/"state.bin"
                for rnd in range(rounds):
                    arms=[("full",full),("deferred",delta)]
                    for pol,p in (arms if rnd%2==0 else arms[::-1]):
                        row=subprocess.check_output([binary,p,pol,str(n),dump],text=True).strip().split(",")
                        with dump.open("rb") as inp:
                            actual=hashlib.file_digest(inp,"sha256").hexdigest()
                        assert actual==expected and int(row[0])==cnt,(case,pol,row[0],actual)
                        w.writerow([case,rnd,pol,p.stat().st_size,*row,actual]);f.flush()
                        dump.unlink()


def main():
    a=argparse.ArgumentParser()
    a.add_argument("output",type=Path);a.add_argument("disk",type=Path)
    a.add_argument("--rounds",type=int,default=3)
    a.add_argument("--binary",type=Path)
    args=a.parse_args()
    if args.binary:
        return run(args.binary,args.output,args.disk,args.rounds)
    with tempfile.TemporaryDirectory() as td:
        dst=Path(td)
        prepare(dst)
        result=subprocess.run(["cargo","build","--release","--features","fixed-clock","--locked",
                               "--example","rescue_replay","--message-format=json"],cwd=dst,
                              stdout=subprocess.PIPE,text=True,check=True)
        binary=next(o["executable"] for l in result.stdout.splitlines()
                    if (o:=json.loads(l)).get("executable") and o["target"]["name"]=="rescue_replay")
        run(binary,args.output,args.disk,args.rounds)


if __name__=="__main__":
    main()


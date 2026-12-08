"""Linux disk check. Invoke with independent BASE, HEAD, output directories."""
import csv
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

BASE, HEAD, OUT = map(lambda p: Path(p).resolve(), sys.argv[1:4])
OUT.mkdir(parents=True, exist_ok=True)
DISK = Path(os.getenv("NAZO_BENCH_DISK", OUT))
CORES = os.getenv("NAZO_BENCH_CPU") or ",".join(map(str,sorted(os.sched_getaffinity(0))[:2]))
SHIM = r"""
#define _GNU_SOURCE
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <stdatomic.h>
static int marker(const char *id){int f=open(getenv(id), O_WRONLY|O_CREAT|O_APPEND,0600);if(f<0)_exit(104);write(f,"x",1);close(f);return 1;}
static int armed(void){const char *a=getenv("ARM");return a && !access(a,F_OK);}
static int mode(const char *v){const char *m=getenv("MODE");return m && !strcmp(m,v);}
static int once=0;
int fsync(int fd){
    char path[64],target[4096];snprintf(path,sizeof(path),"/proc/self/fd/%d",fd);
    ssize_t n=readlink(path,target,sizeof(target)-1);
    if(n>0 && armed()) {target[n]=0; const char *file=strrchr(target,'/');
        if(file && (!strcmp(file,"/checkpoint.tmp") || !strcmp(file,"/prefix.tmp"))) {
            marker("TRACE");
            if(mode("sync-error")) {errno=EIO;return -1;}
            if(mode("late") && !__atomic_exchange_n(&once,1,__ATOMIC_SEQ_CST)) {
                marker("HIT");for(int i=0;access(getenv("GO"),F_OK);i++){if(i>30000)_exit(105);usleep(1000);}
            }
        }
    }
    return syscall(SYS_fsync,fd);
}
static int reject(const char *p){return armed() && mode("retire-error") && strstr(p,"p256-") && strlen(p)>6 && !strcmp(p+strlen(p)-6,".write");}
int unlink(const char *p){if(reject(p)){errno=EIO;return -1;}return syscall(SYS_unlinkat,AT_FDCWD,p,0);}
int unlinkat(int d,const char *p,int flags){if(reject(p)){errno=EIO;return -1;}return syscall(SYS_unlinkat,d,p,flags);}
"""
def build(src,root,arm):
    copy=root/arm
    copy.mkdir()
    for folder in ["src","crates"]: shutil.copytree(src/folder,copy/folder)
    for name in ["Cargo.toml","Cargo.lock","rust-toolchain.toml"]: shutil.copy(src/name,copy/name)
    ex=copy/"examples"
    ex.mkdir()
    shutil.copy(Path(__file__).with_name("checkpoint.rs"),ex/"cut.rs")
    dur=copy/"src/durable.rs"
    source=dur.read_text()
    gate="let mut completed = self.checkpoint.lock();" if "checkpoint_capture" in source else "let _checkpoint = self.checkpoint.lock();"
    assert source.count(gate)==1
    source=source.replace(gate,"STUDY_CUTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);\n        "+gate)
    source+="""
static STUDY_CUTS: std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
impl<const SYNC:bool> PersistentStore<SYNC> {
    pub fn study_cuts(&self)->usize {STUDY_CUTS.load(std::sync::atomic::Ordering::SeqCst)}
}
"""
    dur.write_text(source)
    target=root/"target"
    subprocess.run(["cargo","build","--release","--locked","--features","persistence","--example","cut"],
                   cwd=copy,env={**os.environ,"CARGO_TARGET_DIR":str(target)},check=True)
    binary=root/("cut-"+arm);shutil.copy(target/"release/examples/cut",binary);return binary

with tempfile.TemporaryDirectory(dir=DISK) as tmp:
    root=Path(tmp)
    (root/"shim.c").write_text(SHIM)
    subprocess.run(["cc","-shared","-O2","-fPIC",root/"shim.c","-o",root/"shim.so"],check=True)
    bins={a:build(src,root,a) for a,src in [("A",BASE),("B",HEAD)]}
    with (OUT/"checkpoint.csv").open("w",newline="") as out:
        w=csv.writer(out);w.writerow("round arm format mode width clients images elapsed_ns wchar".split())
        for run in range(6):
            for fmt in ["ordinary","extent"]:
                modes=["overlap","single"] if run else ["overlap","single","late","serial","ttl","sync-error","kill"]
                if not run and fmt=="extent":modes.append("retire-error")
                for mode in modes:
                    n=1 if mode=="single" else 4
                    width=2**20 if mode in ["overlap","single"] else 16384
                    for arm in ("AB" if run%2==0 else "BA"):
                        with tempfile.TemporaryDirectory(dir=root) as db:
                            d=Path(db)
                            env={**os.environ,"LD_PRELOAD":str(root/"shim.so"),"ARM":str(d/"arm"),
                                 "HIT":str(d/"hit"),"GO":str(d/"go"),"TRACE":str(d/"trace"),"MODE":mode}
                            cmd=["taskset","-c",CORES,bins[arm],d,fmt,mode,str(width),str(n)]
                            p=subprocess.Popen(cmd,stdout=subprocess.PIPE,text=True,env=env)
                            try:
                                if mode=="kill":
                                    until=time.monotonic()+60
                                    while not (d/"done").exists():
                                        assert p.poll() is None and time.monotonic()<until
                                        time.sleep(.005)
                                    p.kill()
                                result,_=p.communicate(timeout=90)
                                assert p.returncode==(-9 if mode=="kill" else 0),cmd
                            finally:
                                if p.poll() is None: p.kill();p.wait()
                            row=result.strip().split(",")
                            count=int(row[4])
                            expected=(n if arm=="A" or mode in ["ttl","serial"] else
                                      2 if mode=="late" else 1)
                            if mode in ["sync-error","retire-error"]: expected=1
                            assert count==expected,(arm,mode,count,expected)
                            subprocess.run([bins["B" if arm=="A" else "A"],d,fmt,"verify",str(width),"1"],check=True)
                            w.writerow([run,arm,*row]);out.flush()

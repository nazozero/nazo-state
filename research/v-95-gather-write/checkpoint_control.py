"""Linux-only checkpoint WAL short-write control. Run with a frozen #95 checkout path."""
import hashlib
import json
import os
from pathlib import Path
import resource
import shutil
import signal
import struct
import subprocess
import sys
import tempfile

API = r"""
use nazo_state::WriteStore;
use std::{env, fs, io, path::PathBuf};
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let dir = PathBuf::from(&args[2]);
    let db = WriteStore::<u8, Vec<u8>>::open_with_shards(&dir, 16)?;
    let values = || db.read_many_dyn(&[&1, &2], |v| [v[0].cloned(), v[1].cloned()]);
    let expected = [Some(vec![11; 64]), Some(vec![22; 64])];
    match args[1].as_str() {
        "seed" => {
            db.replace_many_owned(vec![(1, vec![11; 64]), (2, vec![22; 64])])?;
            assert_eq!(values()?, expected);
            db.written_prefix()?.sync()?;
        }
        "partial" => {
            let receipt = db.written_prefix()?;
            let error = db.checkpoint().unwrap_err();
            assert_eq!(error.raw_os_error(), Some(27)); // Linux EFBIG
            assert!(values().is_err());
            assert!(db.insert(3, vec![33]).is_err());
            assert!(db.written_prefix().is_err());
            assert!(receipt.sync().is_err());
            assert!(db.checkpoint().is_err());
            assert_eq!(fs::metadata(dir.join("checkpoint.tmp"))?.len(),31);
        }
        "recover" => {
            assert_eq!(values()?, expected);
            assert!(db.read(&3, |x| x.is_none())?);
            db.insert(3, vec![44])?;
            db.checkpoint()?;
            drop(db);
            let next = WriteStore::<u8, Vec<u8>>::open_with_shards(dir, 16)?;
            assert_eq!(next.read(&3, |x| x.cloned())?,Some(vec![44]));
            assert_eq!(next.read(&1, |x| x.cloned())?,expected[0]);
            assert_eq!(next.read(&2, |x| x.cloned())?,expected[1]);
        }
        _ => panic!("unknown phase"),
    }
    Ok(())
}
"""

# Observe the unmodified kernel return. The file limit generates the short write.
TRACE = r"""
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <unistd.h>
ssize_t writev(int fd, const struct iovec *v, int n) {
    ssize_t rc = syscall(SYS_writev,fd,v,n);
    int saved = errno;
    char name[64], target[4096];
    snprintf(name,sizeof(name),"/proc/self/fd/%d",fd);
    ssize_t len=readlink(name,target,sizeof(target)-1);
    if (len>=0 && n>0) {
        target[len]=0;
        const char *leaf=strrchr(target,'/');
        if (leaf && strcmp(leaf,"/checkpoint.tmp")==0) {
            dprintf(2,"V_WRITEV %d %zu %zu %zd %d\n",n,v[0].iov_len,
                    n>1?v[1].iov_len:0,rc,rc<0?saved:0);
        }
    }
    errno=saved;
    return rc;
}
"""

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def limit_checkpoint():
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    resource.setrlimit(resource.RLIMIT_FSIZE, (31,31))

def main():
    source = Path(sys.argv[1]).resolve()
    assert digest(source/"src/journal.rs") == "72a1a8bc1a7788aa5ee6aa960f656c51d1d147277f34536a85fdd44b48847496"
    assert digest(source/"Cargo.lock") == "9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02"
    with tempfile.TemporaryDirectory(prefix="v95-") as tmp:
        root=Path(tmp)
        work=root/"build"
        work.mkdir()
        for name in ["Cargo.toml","Cargo.lock","rust-toolchain.toml"]:
            shutil.copy2(source/name,work/name)
        for name in ["src","crates"]:
            shutil.copytree(source/name,work/name)
        (work/"examples").mkdir()
        (work/"examples/v95.rs").write_text(API)
        target=root/"target"
        subprocess.run(["cargo","+1.100.0","build","--locked","--release","--features","persistence",
                        "--example","v95","--target-dir",target],check=True,cwd=work)
        binary=target/"release/examples/v95"
        fixture=root/"observer.c"
        fixture.write_text(TRACE)
        so=root/"observer.so"
        subprocess.run(["cc","-O2","-Wall","-Wextra","-shared","-fPIC",fixture,"-o",so],check=True)
        db=root/"db"
        subprocess.run([binary,"seed",db],check=True)
        wal=db/"state.wal"
        original=wal.read_bytes()
        child=subprocess.run([binary,"partial",db],env=dict(os.environ,LD_PRELOAD=str(so)),
                             preexec_fn=limit_checkpoint,check=True,capture_output=True,text=True)
        calls=[list(map(int,l.split()[1:])) for l in child.stderr.splitlines() if l.startswith("V_WRITEV ")]
        assert len(calls)==2
        payload=calls[0][2]
        assert payload>3 and calls == [[2,20,payload,23,0],[1,payload-3,0,-1,27]], calls
        assert wal.read_bytes()==original
        torn=(db/"checkpoint.tmp").read_bytes()
        length, complement, _=struct.unpack_from("<QQI",torn,8)
        assert torn[:8]==b"NZSTATE1" and len(torn)==31 and length==payload and length^complement==2**64-1
        subprocess.run([binary,"recover",db],check=True)
        print(json.dumps({"control":"checkpoint: real cross-iovec short write followed by Linux EFBIG",
            "rustc":subprocess.check_output(["rustc","+1.100.0","-V"],text=True).strip(),
            "kernel":os.uname().release,"control_elf_sha256":digest(binary),
            "file_limit_bytes":31,"writev_fields":["iovcnt","first_len","second_len","return","errno_on_failure"],
            "writev":calls,"temp_file_bytes":len(torn),"old_wal_unchanged":True,
            "read_write_prefix_barrier_checkpoint_fail_closed":True,
            "confirmed_pair_recovered":True,"later_write_checkpoint_reopen_passed":True},indent=2))

if __name__=="__main__":
    main()

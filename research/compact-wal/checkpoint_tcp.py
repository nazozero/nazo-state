"""Run the #144 TCP gate with a finite live deadline in each cut."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import checkpoint_window as cut

root=Path.cwd()
out=Path(sys.argv[1]).resolve()
disk=Path(sys.argv[2]).resolve()
out.mkdir(parents=True,exist_ok=True)
disk.mkdir(parents=True,exist_ok=True)
script=cut.previous("tcp_checkpoint.py")
script=cut.change(script,'        send(0,resp(b"NZSYNC"),b"+OK\\r\\n")\n        (d/"ARM").touch()',
    '        send(0,resp(b"PEXPIRE",bytes([0]),b"600000"),b":1\\r\\n")\n        send(0,resp(b"NZSYNC"),b"+OK\\r\\n")\n        (d/"ARM").touch()')
script=cut.change(script,'        f.close();s.close()','''        s.sendall(resp(b"PTTL",bytes([0])))
        assert 0 < int(f.readline().strip()[1:]) <= 600000
        f.close();s.close()''')
with tempfile.TemporaryDirectory() as work:
    work=Path(work)
    bins=[]
    for arm,rule in [("base",cut.OLD),("candidate",cut.NEW)]:
        d=work/arm
        d.mkdir()
        for name in ("src","crates"):shutil.copytree(root/name,d/name)
        for name in ("Cargo.toml","Cargo.lock","rust-toolchain.toml","README.md"):shutil.copyfile(root/name,d/name)
        p=d/"src/durable.rs"
        text=p.read_text()
        text=cut.change(text,cut.NEW if cut.NEW in text else cut.OLD,rule)
        anchor="let mut completed = self.checkpoint.lock();"
        text=cut.change(text,anchor,'''if let Some(path) = std::env::var_os("CUT_ENTERS") {
            use std::io::Write;
            std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(b"x")?;
        }
        '''+anchor)
        p.write_text(text)
        target=work/"target"
        subprocess.run(["cargo","build","--release","--locked","-p","nazo-state-server"],
                       env=dict(os.environ,CARGO_TARGET_DIR=str(target)),cwd=d,check=True)
        bins.append(shutil.copy(target/"release/nazo-state-server",work/("tcp-cut-"+arm)))
    trial=work/"tcp_checkpoint.py"
    trial.write_text(script)
    subprocess.run([sys.executable,trial,*bins,out,disk],check=True)

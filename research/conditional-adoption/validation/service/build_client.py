"""Build only the TCP part of the project's pinned native-I/O probe."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

repo, binary = sys.argv[1:3]
raw = subprocess.check_output(["git", "-C", repo, "show",
    "9adddd0c39ce608e2e2b90dc70ddbcd242be2580:research/native-io/probe.rs"])
blob = hashlib.sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest()
assert blob == "ccb86180ecaa03afe567290a34ff49afad2d2ac1"
src = raw.decode().split("// Keep the sole admitted peer")[0]
for line in ["use nazo_state::{NazoState, PersistentStore};\n","use std::hint::black_box;\n","use std::path::Path;\n"]:
    src=src.replace(line,"")
src=src.replace("let elapsed = start.elapsed().as_nanos();","let elapsed = start.elapsed().as_nanos();\n    meter(\"done\");")
src=src.replace("    let start = Instant::now();\n    gate.wait();","    meter(\"ready\");\n    let start = Instant::now();\n    gate.wait();")
src+='''
fn meter(name:&str) {
    println!("{name}"); io::stdout().flush().unwrap();
    let mut ack=String::new(); assert!(io::stdin().read_line(&mut ack).unwrap()>0);
}
fn main()->io::Result<()>{
    let args:Vec<_>=std::env::args().collect();
    tcp(&args[1],args[2].parse().unwrap(),args[3].parse().unwrap(),args[4].parse().unwrap(),64,true)
}
'''
with tempfile.TemporaryDirectory() as t:
    p=Path(t)/"client.rs";p.write_text(src)
    subprocess.run(["rustc","--edition=2024","-O","-D","warnings",str(p),"-o",str(Path(binary).resolve())],check=True)

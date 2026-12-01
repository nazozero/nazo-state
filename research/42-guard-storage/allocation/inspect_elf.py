"""Identify the full Nazo worker and selected call sites; report static facts only."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

def output(*args):
    return subprocess.check_output(args, text=True)

def inspect(path):
    match = next(line for line in output("nm", "-nSC", path).splitlines()
                 if "begin_short_backtrace::<acceptance_closed::phase<acceptance_closed::engines::Nazo>" in line
                 and line.endswith("::{closure#0}::{closure#0}, ()>"))
    start, size = (int(v, 16) for v in match.split()[:2])
    line = next(s for s in output("readelf", "-WS", path).splitlines() if " .text " in s)
    match = re.search(r'\.text\s+PROGBITS\s+(\w+)\s+(\w+)\s+(\w+)', line)
    address, offset, section_size = (int(v, 16) for v in match.groups())
    with path.open("rb") as f:
        f.seek(offset)
        section = f.read(section_size)
    code = section[start-address:start-address+size]
    asm = output("objdump", "-dC", "--start-address="+hex(start), "--stop-address="+hex(start+size), path)
    frame = int(re.search(r'sub\s+\$0x([\da-f]+),%rsp', asm).group(1), 16)
    sites = {"malloc": [], "smallvec_reserve": [], "smallvec_drop": []}
    for line in asm.splitlines():
        if not re.search(r'\bcall\b', line):
            continue
        if "malloc@GLIBC_" in line:
            kind = "malloc"
        elif "smallvec::SmallVec<" in line and "reserve_one_unchecked" in line:
            kind = "smallvec_reserve"
        elif "drop_glue::<smallvec::SmallVec<" in line:
            kind = "smallvec_drop"
        else:
            continue
        pc = line.split(":")[0].strip()
        positions = output("addr2line", "-ie", path, pc).splitlines()
        sites[kind].append({"call":pc, "locations":[p.rsplit("/",1)[-1] for p in positions
                           if "/src/store.rs:" in p or "/closed/engines.rs:" in p]})
    return {"elf_sha256":hashlib.sha256(path.read_bytes()).hexdigest(), "start":hex(start),
            "worker_bytes":size, "worker_sha256":hashlib.sha256(code).hexdigest(),
            "text_sha256":hashlib.sha256(section).hexdigest(), "prologue_sub_rsp":frame, "calls":sites}

if __name__ == "__main__":
    print(json.dumps({Path(p).name:inspect(Path(p)) for p in sys.argv[1:]}, indent=2))

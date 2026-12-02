#!/usr/bin/env python3
"""Collect independent thread CPU around the intercepted write/sync calls."""
import importlib.util
import json
from pathlib import Path
import subprocess

root=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location("lane_diag",root/"lane-diag.py")
diag=importlib.util.module_from_spec(spec)
spec.loader.exec_module(diag)
frozen=json.loads((root/"lane-diag/receipt.json").read_text())
assert diag.sha(diag.binary)==frozen["elf_sha256"]

p=root/"probe.c"
s=p.read_text()
s=s.replace("static counter mallocs,", "static counter write_cpu_ns, sync_cpu_ns;\nstatic counter mallocs,")
start=s.index("void *malloc(")
s=s[:start]+'''static inline uint64_t thread_cpu_ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t);
    return (uint64_t)t.tv_sec * 1000000000u + t.tv_nsec;
}

'''+s[start:]
for call in ("syscall(SYS_write, fd, ptr, n)", "syscall(SYS_writev, fd, iov, n)"):
    a=f"ssize_t r = {call};\n    if (enabled()) {{"
    b=f'''int measured = enabled();
    uint64_t begin_cpu = measured ? thread_cpu_ns() : 0;
    ssize_t r = {call};
    if (measured) {{
        ADD(write_cpu_ns, thread_cpu_ns() - begin_cpu);'''
    assert s.count(a)==1
    s=s.replace(a,b)
a="    int r = (int)syscall(call, fd);\n    ADD(sync_ns, now() - t);"
b='''    uint64_t begin_cpu = thread_cpu_ns();
    int r = (int)syscall(call, fd);
    ADD(sync_cpu_ns, thread_cpu_ns() - begin_cpu);
    ADD(sync_ns, now() - t);'''
assert s.count(a)==1
s=s.replace(a,b)
s=s.replace(r'"sync\":%lu,\"errors\":%lu', r'"sync\":%lu,\"write_cpu_ns\":%lu,\"sync_cpu_ns\":%lu,\"errors\":%lu')
s=s.replace("(unsigned long)syncs,(unsigned long)errors,", "(unsigned long)syncs,(unsigned long)write_cpu_ns,(unsigned long)sync_cpu_ns,(unsigned long)errors,")
assert 'write_cpu_ns\\":%lu' in s
source=root/"probe-cpu.c"
source.write_text(s)
probe=root/"probe-cpu.so"
subprocess.run(["cc","-O2","-Wall","-Wextra","-Werror","-shared","-fPIC","-o",str(probe),str(source)],check=True)
diag.probe=probe
diag.output=root/"lane-cpu"
diag.build=lambda:frozen["diag_harness_sha256"]
diag.main_entry()

receipt=diag.output/"receipt.json"
report=json.loads(receipt.read_text())
report["probe_cpu_source_sha256"]=diag.sha(source)
for r in report["rounds"]:
    m=json.loads((diag.output/f'r{r["rep"]}-{r["mode"]}'/"stdout").read_text())
    n,d=r["ops"],r["counts"]
    r["process_cpu_ns_op"]=m["process_cpu_ns"]/n
    r["write_cpu_ns_op"]=d["write_cpu_ns"]/n
    r["sync_cpu_ns_op"]=d["sync_cpu_ns"]/n
    r["other_process_cpu_ns_op"]=(m["process_cpu_ns"]-d["write_cpu_ns"]-d["sync_cpu_ns"])/n
receipt.write_text(json.dumps(report,indent=2)+"\n")

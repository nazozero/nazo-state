"""Record software identity and actually exposed guest counters."""
import ctypes
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import struct
import subprocess
import sys

def pmu(kind, config):
    if platform.machine()!="x86_64":
        return "probe defined for x86_64 only"
    c=ctypes.CDLL(None,use_errno=True)
    attr=ctypes.create_string_buffer(128)
    struct.pack_into("=IIQ",attr,0,kind,128,config)
    struct.pack_into("=Q",attr,40,96)
    fd=c.syscall(298,ctypes.byref(attr),0,-1,-1,8)
    if fd<0:
        return errno.errorcode.get(ctypes.get_errno(),str(ctypes.get_errno()))
    os.close(fd)
    return "available"
elf=Path(sys.argv[1])
workers=list(os.sched_getaffinity(0))
fields = {k.strip():v.strip() for k,v in (l.split(":",1) for l in Path("/proc/cpuinfo").read_text().split("\n\n")[0].splitlines() if ":" in l)}
print(json.dumps({
    "elf_sha256":hashlib.sha256(elf.read_bytes()).hexdigest(),
    "rustc":subprocess.check_output(["rustc","+1.100.0","-Vv"],text=True).splitlines(),
    "cargo":subprocess.check_output(["cargo","+1.100.0","-V"],text=True).strip(),
    "kernel":platform.release(),"machine":platform.machine(),"libc":platform.libc_ver(),
    "cpu":fields.get("model name"),"process_affinity":workers,
    "hypervisor_flag":"hypervisor" in fields.get("flags","").split(),
    "pmu":{"cycles":pmu(0,0),"instructions":pmu(0,1),"cache_misses":pmu(0,3),"task_clock":pmu(1,1)},
    "cgroup_cpu_stat_visible":any(Path(p).is_file() for p in ["/sys/fs/cgroup/cpu.stat","/sys/fs/cgroup/cpu/cpu.stat"]),
    "physical_core_exclusivity":"unverified",
    "sched_switch_accessible":any(os.access(p,os.R_OK) for p in ["/sys/kernel/tracing/events/sched/sched_switch/format","/sys/kernel/debug/tracing/events/sched/sched_switch/format"]),
    "glibc_tunables":os.environ.get("GLIBC_TUNABLES"),"ld_preload":os.environ.get("LD_PRELOAD"),
    "source":"af3f425c13d345e168eddb91dec60ee53baee237",
    "edition":2024, "profile":"release ThinLTO, one CGU, debug=2",
},indent=2))

"""Record guest CPU and whether this Linux x86-64 process can open count events."""
import ctypes
import errno
import json
import os
import platform
import struct
from pathlib import Path

libc = ctypes.CDLL(None, use_errno=True)
events = {}
for name, typ, config in [("cycles",0,0), ("cache_misses",0,3), ("task_clock",1,1), ("context_switches",1,3)]:
    if platform.machine() != "x86_64":
        events[name] = "syscall number here only covers x86-64"
        continue
    attr = ctypes.create_string_buffer(128)
    struct.pack_into("IIQ", attr, 0, typ, 128, config)
    struct.pack_into("Q", attr, 40, 1 | (1 << 5) | (1 << 6))
    fd = libc.syscall(298, ctypes.byref(attr), 0, -1, -1, 0)
    if fd >= 0:
        os.close(fd)
    events[name] = "opened" if fd >= 0 else errno.errorcode.get(ctypes.get_errno(), "unknown")
print(json.dumps({"kernel":platform.uname()._asdict(),"affinity":sorted(os.sched_getaffinity(0)),
    "events":events,"cpuinfo":Path("/proc/cpuinfo").read_text().split("\n\n")[0],
    "meminfo_head":Path("/proc/meminfo").read_text().splitlines()[:3],
    "loadavg":Path("/proc/loadavg").read_text().strip()}, ensure_ascii=False, indent=2))

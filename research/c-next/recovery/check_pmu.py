import ctypes
import errno
import json
import os
import platform
from pathlib import Path
# Linux x86-64 perf_event_open: process-local hardware CPU cycles, exclude kernel/hypervisor.
if platform.machine() != 'x86_64':
    raise SystemExit("probe supports Linux x86-64 only")
class Attr(ctypes.Structure):
    _fields_=[("type",ctypes.c_uint32),("size",ctypes.c_uint32),("config",ctypes.c_uint64),("padding",ctypes.c_uint64*3),("flags",ctypes.c_uint64),("rest",ctypes.c_uint64*2)]
attr=Attr();attr.size=ctypes.sizeof(attr);attr.flags=(1<<5)|(1<<6)
lib=ctypes.CDLL(None,use_errno=True)
fd=lib.syscall(298,ctypes.byref(attr),0,-1,-1,0)
err=ctypes.get_errno() if fd<0 else 0
if fd>=0: os.close(fd)
print(json.dumps({"kernel":platform.release(),"arch":platform.machine(),"perf_event_paranoid":int(Path('/proc/sys/kernel/perf_event_paranoid').read_text()),"cycles_open":fd>=0,"errno":errno.errorcode.get(err,"OK"),"cpu_allowed":sorted(os.sched_getaffinity(0))}))

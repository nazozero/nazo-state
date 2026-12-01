"""Check exact Linux x86_64 perf_event_open capabilities without a workload."""
import ctypes
from datetime import datetime, timezone
import errno
import json
import os
from pathlib import Path
import platform
import struct

if platform.system() != 'Linux' or platform.machine() != 'x86_64':
    raise SystemExit('This probe uses the x86_64 Linux perf_event_open syscall number.')
libc = ctypes.CDLL(None, use_errno=True)
events = {}
for name, event_type, config in [
    ('cycles', 0, 0), ('instructions', 0, 1), ('cache-misses', 0, 3),
    ('context-switches', 1, 3), ('cpu-migrations', 1, 4),
]:
    attr = ctypes.create_string_buffer(128)
    struct.pack_into('=IIQ', attr, 0, event_type, len(attr), config)
    struct.pack_into('=Q', attr, 40, (1 << 5) | (1 << 6))
    ctypes.set_errno(0)
    fd = libc.syscall(298, ctypes.byref(attr), 0, -1, -1, 8)
    err = ctypes.get_errno() if fd < 0 else 0
    if fd >= 0:
        os.close(fd)
    events[name] = dict(type=event_type, config=config, opened=fd>=0,
                        errno=err, errno_name=errno.errorcode.get(err))
report = dict(timestamp_utc=datetime.now(timezone.utc).isoformat(), platform=platform.platform(),
              model=next((line.split(':',1)[1].strip() for line in Path('/proc/cpuinfo').read_text().splitlines() if line.startswith('model name')),None),
              pid_argument=0,cpu=-1,group_fd=-1,flags=8,attr_size=128,exclude_kernel=True,
              exclude_hv=True,allowed_cpus=sorted(os.sched_getaffinity(0)),
              perf_event_paranoid=Path('/proc/sys/kernel/perf_event_paranoid').read_text().strip(),
              cgroup=Path('/proc/self/cgroup').read_text().strip(),visible_sysfs=Path('/sys/fs').exists(),
              events=events)
print(json.dumps(report,indent=2))

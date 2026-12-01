#!/usr/bin/env python3
"""Linux x86-64 perf_event_open capability probe for local instruction-cache attribution."""
import ctypes
import errno
import json
import os
import platform
import struct

if platform.machine() != "x86_64":
    raise SystemExit("x86_64 syscall table required")
libc = ctypes.CDLL(None, use_errno=True)
for name, event_type, config in [("cycles", 0, 0), ("instructions", 0, 1), ("L1I_read_miss", 3, 1 | (1 << 16))]:
    # perf_event_attr (size 64). User events only, exclude_kernel / exclude_hv.
    attr = struct.pack("=IIQQQQQIIQ", event_type, 64, config, 0, 0, 0, 0x60, 0, 0, 0)
    fd = libc.syscall(298, ctypes.c_char_p(attr), 0, -1, -1, 0)
    if fd < 0:
        err = ctypes.get_errno()
        result = {"errno": err, "error": errno.errorcode.get(err,str(err))}
    else:
        result = {"count": int.from_bytes(os.read(fd, 8), "little")}
        os.close(fd)
    print(json.dumps({"event": name, **result}))

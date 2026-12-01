"""Private test bridge. A live Store may be shared. Close only after all callers join."""
import ctypes as C
import os
import struct
from pathlib import Path

lib = C.CDLL(str(Path(os.environ.get("DELTA_LIB", Path(__file__).resolve().parent /
                         "target/release/libnazo_delta_reuse_probe.so")).resolve()))

def bind(name, result, *args):
    func = getattr(lib, name)
    func.restype = result
    func.argtypes = args
    return func

ptr, size, key_t = C.c_void_p, C.c_size_t, C.c_uint64
last_error = bind("ns_error", C.c_char_p)
opener = bind("ns_open", ptr, C.c_char_p, C.c_bool)
closer = bind("ns_close", None, ptr)
writer = bind("ns_commit", C.c_ssize_t, ptr, size, C.c_char_p, size)
reader = bind("ns_get", C.c_ssize_t, ptr, key_t, ptr, size)
reclaimer = bind("ns_reclaim", C.c_ssize_t, ptr, size)
marker = bind("ns_mark", C.c_ssize_t, ptr, size)
trimmer = bind("ns_trim", C.c_ssize_t, ptr, size)
copier = bind("ns_copy", C.c_ssize_t, ptr, size, key_t, key_t)

class Corrupt(OSError):
    pass

def fail():
    message = last_error().decode()
    raise (Corrupt if message.startswith("corrupt:") else OSError)(message)

def check(n):
    if n == -1:
        fail()
    return n

class Store:
    def __init__(self, path, create, lanes):
        if lanes != 3:
            raise ValueError("fixed three-lane format")
        self.handle = opener(os.fsencode(path), create)
        if not self.handle:
            fail()

    @classmethod
    def create(cls, path, lanes=3):
        return cls(path, True, lanes)

    @classmethod
    def open(cls, path, lanes=3):
        return cls(path, False, lanes)

    def _live(self):
        if not self.handle:
            raise ValueError("closed handle")
        return self.handle

    def close(self):
        if self.handle:
            closer(self.handle)
            self.handle = None

    def commit(self, lane, changes):
        encoded = b"".join(struct.pack("<QI", k, 0xffffffff if v is None else len(v))
                           + (b"" if v is None else v) for k, v in sorted(changes.items()))
        check(writer(self._live(), lane, encoded, len(encoded)))

    def get(self, key):
        limit = 4096
        while True:
            buf = C.create_string_buffer(limit)
            n = check(reader(self._live(), key, buf, limit))
            if n == -2:
                return None
            if n <= limit:
                return buf.raw[:n]
            limit = n

    def copy_value(self, lane, source, dest):
        check(copier(self._live(), lane, source, dest))

    def reclaim(self, lane):
        return bool(check(reclaimer(self._live(), lane)))

    def mark(self, lane):
        check(marker(self._live(), lane))

    def trim(self, lane):
        return bool(check(trimmer(self._live(), lane)))

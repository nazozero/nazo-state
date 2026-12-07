import gc
import sys
import weakref
from concurrent.futures import ThreadPoolExecutor

from nazo import Store

path = sys.argv[1]
a, b = Store(path), Store(path)
key = bytes([0, 255, 0, 4])
value = bytearray([0xc3]) * (512 * 1024)
assert a.get(b"") is None
a.set(b"", b"")
assert a.get(b"") == b""
a.set(key, value)
value[0] = 0
read = a.get(key)
assert read == bytes([0xc3]) * len(value)
assert b.get(key) is None
a.set(key, b"v2")
assert a.get(key) == b"v2"
assert a.delete(key)
assert not a.delete(key)
assert read == bytes([0xc3]) * len(value)


def roundtrip(i):
    k = i.to_bytes(4, "little")
    v = k * 50
    a.set(k, v)
    assert a.get(k) == v


with ThreadPoolExecutor(4) as threads:
    list(threads.map(roundtrip, range(300)))

owner = weakref.ref(a)
del a
gc.collect()
assert owner() is None
print("Python WASI: binary keys, empty values, owned reads, isolation, host threads and release passed")

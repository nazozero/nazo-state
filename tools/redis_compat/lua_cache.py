#!/usr/bin/env python3
"""Compare the Redis EVAL LRU and explicit SCRIPT LOAD lifecycle."""
from hashlib import sha1

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    client = Connection(port, version)
    rows = []

    def check(label, *args):
        rows.append((label, client.request(*args)))

    def source(n):
        return f"return {10000 + n}".encode()

    def digest(n):
        return sha1(source(n)).hexdigest()

    try:
        check("load before evaluating", "SCRIPT", "LOAD", source(-1))
        check("evaluate already pinned", "EVAL_RO", source(-1), 0)
        for n in range(500):
            check(f"admit {n}", "EVAL" if n % 2 else "EVAL_RO", source(n), 0)
        check("500 transient entries", "SCRIPT", "EXISTS", digest(0), digest(499))
        check("refresh via EVALSHA", "EVALSHA", digest(0).upper(), 0)
        check("refresh via EVAL", "EVAL", source(1), 0)
        check("duplicate load does not pin or refresh", "SCRIPT", "LOAD", source(2))
        check("exists does not refresh", "SCRIPT", "EXISTS", digest(3))
        check("overflow one", "EVAL", source(500), 0)
        check("overflow two", "EVAL_RO", source(501), 0)
        check("eviction order and pinned", "SCRIPT", "EXISTS",
              *(digest(n) for n in (-1, 0, 1, 2, 3, 4, 499, 500, 501)))
        check("refresh through EVALSHA_RO", "EVALSHA_RO", digest(4), 0)
        check("runtime error", "EVAL", "error('test')", 0)
        # Lua engines report source locations differently; compare cache effects
        # and error category, not formatting of the script's error.
        label, reply = rows[-1]
        rows[-1] = (label, reply[0])
        check("runtime error cached", "SCRIPT", "EXISTS", sha1(b"error('test')").hexdigest())
        check("read-only refresh and next eviction", "SCRIPT", "EXISTS", digest(4), digest(5))
        check("syntax failure", "EVAL", "return )", 0)
        label, reply = rows[-1]
        rows[-1] = (label, reply[0])
        check("syntax failure not cached", "SCRIPT", "EXISTS", sha1(b"return )").hexdigest())
        check("evicted digest misses", "EVALSHA", digest(2), 0)
        check("async flush", "SCRIPT", "FLUSH", "ASYNC")
        check("both classes gone", "SCRIPT", "EXISTS", digest(-1), digest(0), digest(500))
        return rows
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)

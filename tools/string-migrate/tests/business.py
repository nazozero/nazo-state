import os
import sys
import time
from pathlib import Path

import redis

conn = (
    redis.Redis(unix_socket_path=os.environ["NAZO_SOCKET"])
    if "NAZO_SOCKET" in os.environ
    else redis.Redis(port=int(os.environ["NAZO_PORT"]))
)
key = b"\x00k\xff"
due = int(sys.argv[2])


def check(ok):
    if not ok:
        raise RuntimeError("business verification failed")


if sys.argv[1] == "seed":
    check(conn.set(key, b"\xff\x00v"))
    check(conn.set(b"empty", b""))
    check(conn.set(b"cancel", b"c", pxat=due))
    check(conn.set(b"renew", b"lease", pxat=due))
elif sys.argv[1] == "edit":
    check(conn.get(key) == b"\xff\x00v" and conn.get(b"empty") == b"")
    check(
        conn.set(key, b"new\xff")
        and conn.set(b"post\x00", b"born\x00")
        and conn.delete(b"empty") == 1
    )
    if conn.get(b"renew") is not None:
        check(conn.pexpireat(b"renew", due + 5000) and conn.persist(b"cancel"))
    check(conn.execute_command("NZSYNC") == b"OK")
    check(conn.execute_command("NZCHECKPOINT") == b"OK")
elif sys.argv[1] == "check":
    check(
        conn.get(key) == b"new\xff"
        and conn.get(b"post\x00") == b"born\x00"
        and conn.get(b"empty") is None
    )
    check(conn.execute_command("PEXPIRETIME", b"renew") == due + 5000)
    check(conn.execute_command("PEXPIRETIME", b"cancel") == -1)
elif sys.argv[1] == "wrongtype":
    conn.hset(b"wrong", b"field", b"v")
elif sys.argv[1] == "hold":
    flag = Path(sys.argv[3])
    flag.touch()
    for _ in range(1000):
        if not flag.exists():
            break
        time.sleep(0.01)
    else:
        raise RuntimeError("observer timeout")
conn.close()

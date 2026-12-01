#!/usr/bin/env python3
"""Official same-version CLI and redis-py functional reference controls."""
import os
from pathlib import Path
import time
import tempfile
import redis

from common import ROOT,t,redis_client,cli_json,cli_error,py_error,out

os.sched_setaffinity(0,{t.CLIENT})
controls=[]
K=b"binary\x00\xff"
V=b"\x00a\r\nb\xff"
for engine,cli in t.CLI.items():
    with t.timing_lock(),tempfile.TemporaryDirectory(dir=ROOT/"out") as temp:
        with t.server(engine,"memory",Path(temp)) as (port,_),redis_client(port) as r:
            t.exact(cli,port,["MSET","z","first","b","second","z","last"],b"OK\n")
            assert cli_json(cli,port,["MGET","b","z","z","missing"])==["second","last","last",None]
            t.exact(cli,port,["DEL","z","missing","z","b"],b"2\n")
            assert cli_json(cli,port,["MGET","z","b","missing"])==[None,None,None]
            malformed={n:cli_error(cli,port,cmd)
                       for n,cmd in [("mget_empty",["MGET"]),("mset_odd",["MSET","odd","v","dangling"]),
                                     ("del_empty",["DEL"])]}
            assert r.mget("odd","dangling")==[None,None]

            q=(t.frame(b"MSET",K,V,b"empty",b"")+
               t.frame(b"MGET",b"empty",K,b"nonexistent",K))
            pi=t.check_pipe(cli,port,q,2,True)
            binary=r.mget(b"empty",K,b"nonexistent",K)
            assert binary==[b"",V,None,V]

            assert r.set(b"ttl",b"old",px=120000)
            before=r.pttl(b"ttl")
            assert r.mget(b"ttl",b"missing",b"ttl")==[b"old",None,b"old"]
            after=r.pttl(b"ttl")
            assert 0<after<=before
            assert r.execute_command("MSET",b"ttl",b"early",b"other",b"second",b"ttl",b"late")
            assert r.mget(b"other",b"ttl")==[b"second",b"late"]
            assert r.pttl(b"ttl")==-1
            assert r.set(b"expired",b"value",px=1)
            begin=time.monotonic()
            while r.exists(b"expired") and time.monotonic()-begin<2:
                time.sleep(.001)
            assert r.mget(b"expired",b"other")==[None,b"second"]
            assert r.delete(b"expired",b"other",b"other",b"missing")==1
            assert r.mget(b"other",b"expired")==[None,None]

            assert r.lpush(b"list",b"x")==1
            assert r.mget(b"list",b"ttl",b"missing")==[None,b"late",None]
            assert r.exists(b"list")==1
            malformed_py={
                "mget_empty":py_error(lambda:r.execute_command("MGET"),"wrong number"),
                "mset_odd":py_error(lambda:r.execute_command("MSET",b"ttl",b"error",b"new"),"wrong number"),
                "del_empty":py_error(lambda:r.execute_command("DEL"),"wrong number"),
            }
            assert r.mget(b"ttl",b"new")==[b"late",None]
            # Standard redis-py mapping API, then multi-DEL on a duplicate.
            assert r.mset({b"alias":b"v1",b"second":b"v2"})
            assert r.mget(b"second",b"alias",b"second")==[b"v2",b"v1",b"v2"]
            assert r.delete(b"alias",b"alias",b"second",b"missing")==2

            controls.append(dict(engine=engine,server_elf=t.digest(t.SERVERS[engine]),cli_elf=t.digest(cli),
                redis_py=redis.__version__,cli_order=["second","last","last",None],cli_del=2,
                mset_duplicate_last_value=True,mset_clears_ttl=True,
                mget_preserves_live_ttl=True,mget_non_string_nil=True,expired_key_not_counted=True,
                del_multi_duplicate_and_missing=2,cli_errors=malformed,py_errors=malformed_py,
                binary_mget_hex=[x.hex() if x is not None else None for x in binary],binary_pipe=pi))
out(ROOT/"upstream.json",controls)


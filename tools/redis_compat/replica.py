#!/usr/bin/env python3
"""Use an actual Redis upstream to exercise full sync, PSYNC resume, ACK and promotion."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import subprocess
import tempfile
import time
from topology import free_port, wait_for, request
from wire import Connection


def fields(port, section):
    return dict(line.split(":", 1) for line in bytes.fromhex(
        request(port, "INFO", section)[1]).decode().splitlines() if ":" in line)


def process(stack, cmd, directory, *, log_name=None):
    log = stack.enter_context((directory / (log_name or Path(cmd[0]).name + ".log")).open("ab"))
    proc = subprocess.Popen(cmd, cwd=directory, stdout=log, stderr=log)
    def stop():
        if proc.poll() is None:
            proc.kill()
        proc.wait()
    stack.callback(stop)
    return proc


def standalone(stack, binary, redis, *, clients=64, protocol=2, log_name=None):
    directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
    port = free_port()
    args = (["--bind", "127.0.0.1", "--port", str(port), "--save", ""]
            if redis else [f"127.0.0.1:{port}", str(clients)])
    child = process(stack, [binary, *args], directory, log_name=log_name)

    def ready():
        if child.poll() is not None:
            raise RuntimeError(f"{binary} exited during startup with status {child.returncode}")
        return request(port, "PING") == ["+", "PONG"]

    wait_for(ready)
    return stack.enter_context(closing(Connection(port, protocol))), directory


def run(redis, candidate):
    with ExitStack() as stack:
        primary, replica = free_port(), free_port()
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        process(stack, [redis, "--port", str(primary), "--save", "", "--appendonly", "no",
                        "--repl-diskless-sync-delay", "0"], root)
        wait_for(lambda: request(primary, "PING") == ["+", "PONG"])
        a = Connection(primary)
        stack.callback(a.close)
        assert a.request("SET", "int", "2147483647") == ["+", "OK"]
        large = b"x\0great " * 4096
        assert a.request("SET", "compressed", large, "PX", "60000") == ["+", "OK"]
        deadline = a.request("PEXPIRETIME", "compressed")
        for i in range(150):
            assert a.request("SET", f"row:{i}", i) == ["+", "OK"]
        for req in (["RPUSH","list","a","b","3"],["SADD","intset","1","2","3"],
                    ["SADD","strset","a","b"],["HSET","hash","f","v","other","5"],
                    ["ZADD","zset","1.3","a","2","b"]):
            assert a.request(*req)[0] != "-"
        assert a.request("SELECT", 4) == ["+", "OK"]
        assert a.request("SET", b"\xffdb-key", b"pre\0sync") == ["+", "OK"]
        folder = root / "durable"
        proc = process(stack, [candidate, f"127.0.0.1:{replica}", "8", str(folder), "sync",
                              "--replicaof", "127.0.0.1", str(primary)], root)
        wait_for(lambda: request(replica, "GET", "int") == ["$", b"2147483647".hex()])
        b = Connection(replica, 3)
        stack.callback(b.close)
        assert b.request("GET", "compressed") == ["$", large.hex()]
        assert b.request("PEXPIRETIME", "compressed") == deadline
        assert b.request("GET", "row:149") == ["$", b"149".hex()]
        for query in (["LRANGE","list",0,-1],["SMEMBERS","intset"],["SMEMBERS","strset"],
                      ["HGETALL","hash"],["ZRANGE","zset",0,-1,"WITHSCORES"]):
            source = Connection(primary, 3)
            try:
                x,y=source.request(*query), b.request(*query)
                if query[0]=="SMEMBERS":
                    x[1].sort()
                    y[1].sort()
                assert x==y,(query,x,y)
            finally:
                source.close()
        assert b.request("SELECT", 4) == ["+", "OK"]
        assert b.request("GET", b"\xffdb-key") == ["$", b"pre\0sync".hex()]
        assert b.request("SET", "x", "rejected")[1].startswith("READONLY ")
        for row in (["MULTI"], ["SET", "tx", 1], ["INCR", "tx"], ["EXEC"]):
            assert a.request(*row)[0] != "-"
        assert a.request("WAIT", 1, 3000) == [":", "1"]
        assert b.request("GET", "tx") == ["$", b"2".hex()]
        before = fields(primary, "stats")
        assert a.request("CLIENT", "KILL", "TYPE", "replica") == [":", "1"]
        assert a.request("INCR", "tx") == [":", "3"]
        wait_for(lambda: b.request("GET", "tx") == ["$", b"3".hex()])
        assert a.request("WAIT", 1, 3000) == [":", "1"]
        after = fields(primary, "stats")
        assert int(after["sync_partial_ok"]) > int(before["sync_partial_ok"])
        assert after["sync_full"] == before["sync_full"]
        assert b.request("REPLICAOF", "NO", "ONE") == ["+", "OK"]
        assert b.request("ROLE")[1][0] == ["$", b"master".hex()]
        assert b.request("SET", "tx", "promoted") == ["+", "OK"]
        proc.kill()
        proc.wait()
        process(stack, [candidate, f"127.0.0.1:{replica}", "8", str(folder), "sync"], root)
        wait_for(lambda: request(replica, "PING") == ["+", "PONG"])
        c = Connection(replica)
        stack.callback(c.close)
        assert c.request("SELECT", 4) == ["+", "OK"]
        assert c.request("GET", "tx") == ["$", b"promoted".hex()]
        return {"full_sync": "Redis RDB string, integer, LZF, quicklist2, intset, listpack Hash/Set/Zset", "absolute_deadline": True,
                "binary_key_db": 4, "replica_write_rejected": True, "same_connection_wait": 1,
                "partial_sync_ok": int(after["sync_partial_ok"])-int(before["sync_partial_ok"]),
                "full_sync_after_disconnect": int(after["sync_full"])-int(before["sync_full"]),
                "promotion_and_sync_reopen": True}


def reverse(redis, candidate):
    with ExitStack() as stack:
        root=Path(stack.enter_context(tempfile.TemporaryDirectory()))
        primary,replica=free_port(),free_port()
        process(stack,[candidate,f"127.0.0.1:{primary}","8"],root)
        wait_for(lambda:request(primary,"PING")==["+","PONG"])
        a=Connection(primary)
        stack.callback(a.close)
        queries=[]
        for req,query in ((["SET","string",b"a\0b"],["GET","string"]),
                          (["RPUSH","list","x","y","z"],["LRANGE","list",0,-1]),
                          (["SADD","set","1","2","3"],["SMEMBERS","set"]),
                          (["HSET","hash","foo","bar","a","b"],["HGETALL","hash"]),
                          (["ZADD","zset","1.3","X","2","Y"],["ZRANGE","zset",0,-1,"WITHSCORES"])):
            assert a.request(*req)[0]!="-"
            queries.append(query)
        process(stack,[redis,"--port",str(replica),"--save","","--appendonly","no",
                       "--replicaof","127.0.0.1",str(primary)],root)
        wait_for(lambda: fields(replica,"replication").get("master_link_status")=="up")
        b=Connection(replica)
        stack.callback(b.close)
        for query in queries:
            x,y=a.request(*query),b.request(*query)
            if query[0] in ["SMEMBERS","HGETALL"]:
                x[1].sort()
                y[1].sort()
            assert x==y,(query,x,y)
        assert a.request("SET","new","arrived")==["+","OK"]
        assert a.request("WAIT",1,4000)==[":","1"]
        assert b.request("GET","new")==["$",b"arrived".hex()]
        assert a.request("MULTI")==["+","OK"]
        for req in (["INCR","counter"],["INCR","counter"],["PEXPIRE","counter",60000]):
            assert a.request(*req)==["+","QUEUED"]
        assert a.request("EXEC")==["*",[[":","1"],[":","2"],[":","1"]]]
        assert a.request("WAIT",1,4000)==[":","1"]
        assert b.request("GET","counter")==["$",b"2".hex()]
        assert a.request("PEXPIRETIME","counter")==b.request("PEXPIRETIME","counter")
        role=a.request("ROLE")
        assert int(role[1][1][1])>0
        assert bytes.fromhex(role[1][2][1][0][1][1][1])==str(replica).encode()
        return {"full_sync_types":["string","list","set","hash","zset"],
                "same_connection_wait":1,"transaction_and_absolute_deadline":True,
                "advertised_replica_port":replica,"actual_replication_offset":int(role[1][1][1])}


def sentinel(redis,candidate):
    with ExitStack() as stack:
        root=Path(stack.enter_context(tempfile.TemporaryDirectory()))
        primary,replica,sent=free_port(),free_port(),free_port()
        first=process(stack,[candidate,f"127.0.0.1:{primary}","8"],root)
        wait_for(lambda:request(primary,"PING")==["+","PONG"])
        process(stack,[candidate,f"127.0.0.1:{replica}","8","--replicaof","127.0.0.1",str(primary)],root)
        a=Connection(primary)
        stack.callback(a.close)
        assert a.request("SET","survivor","replicated")==["+","OK"]
        wait_for(lambda:request(replica,"GET","survivor")==["$",b"replicated".hex()])
        assert a.request("WAIT",1,4000)==[":","1"]
        conf=root/"sentinel.conf"
        conf.write_text(f"port {sent}\nbind 127.0.0.1\nsentinel monitor localgroup 127.0.0.1 {primary} 1\nsentinel down-after-milliseconds localgroup 500\nsentinel failover-timeout localgroup 8000\n")
        process(stack,[redis,str(conf),"--sentinel"],root)
        wait_for(lambda:len(request(sent,"SENTINEL","REPLICAS","localgroup")[1])==1)
        first.kill()
        first.wait()
        wait_for(lambda:request(replica,"ROLE")[1][0]==["$",b"master".hex()],35)
        assert request(replica,"GET","survivor")==["$",b"replicated".hex()]
        assert request(replica,"SET","survivor","promoted")==["+","OK"]
        return {"external_redis_sentinel":True,"discovered_replica":True,
                "failed_primary_process":"killed","promoted_replica_retains_data":True,
                "promoted_replica_accepts_writes":True}



if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--redis", required=True, type=Path)
    p.add_argument("--candidate", required=True, type=Path)
    args = p.parse_args()
    redis,candidate=args.redis.resolve(),args.candidate.resolve()
    print(json.dumps({"redis_to_nazo":run(redis,candidate),
                      "nazo_to_redis":reverse(redis,candidate),
                      "sentinel":sentinel(redis,candidate)},indent=2))

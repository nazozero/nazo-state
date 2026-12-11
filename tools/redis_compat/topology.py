#!/usr/bin/env python3
"""Exercise actual Redis replication, Sentinel promotion, Cluster redirection and restart."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time

from wire import Connection


def free_ports(count):
    with ExitStack() as stack:
        ports = []
        for _ in range(count):
            reservation = stack.enter_context(socket.socket())
            reservation.bind(("127.0.0.1", 0))
            ports.append(reservation.getsockname()[1])
        return ports


def free_port():
    return free_ports(1)[0]


def wait_for(test, timeout=15):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            result = test()
            if result:
                return result
        except (ConnectionError, EOFError, OSError):
            pass
        time.sleep(.05)
    raise TimeoutError("local topology did not reach expected state")


def request(port, *args, protocol=2):
    c = Connection(port, protocol)
    try:
        return c.request(*args)
    finally:
        c.close()


def bulk(reply):
    return bytes.fromhex(reply[1]).decode() if reply[0] == "$" else None


class Fixture:
    def __init__(self, server, cli, stack):
        self.server = server
        self.cli = cli
        self.stack = stack

    def start(self, options=(), directory=None, port=None, sentinel=None):
        directory = directory or Path(self.stack.enter_context(tempfile.TemporaryDirectory()))
        port = port or free_port()
        log = self.stack.enter_context((directory / f"{port}.log").open("ab"))
        cmd = [self.server]
        if sentinel is not None:
            conf = directory / "sentinel.conf"
            conf.write_text(sentinel)
            cmd += [conf, "--sentinel"]
        cmd += ["--bind", "127.0.0.1", "--port", str(port), "--dir", str(directory),
                "--save", "", *options]
        p = subprocess.Popen(cmd, stdout=log, stderr=log)
        def stop():
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()
        self.stack.callback(stop)
        def ready():
            if p.poll() is not None:
                raise RuntimeError((directory / f"{port}.log").read_text()[-2000:])
            return request(port, "PING") == ["+", "PONG"]
        wait_for(ready)
        return port, p


def replication(f):
    primary, proc = f.start(["--repl-diskless-sync-delay", "0"])
    replica, _ = f.start(["--replicaof", "127.0.0.1", str(primary), "--replica-read-only", "yes"])
    client = Connection(primary)
    try:
        assert client.request("SET", "probe", "replicated") == ["+", "OK"]
        wait_for(lambda: bulk(request(replica, "GET", "probe")) == "replicated")
        assert client.request("WAIT", "1", "2000") == [":", "1"]
        assert bulk(request(replica, "ROLE")[1][0]) == "slave"
        assert request(replica, "SET", "probe", "illegal")[1].startswith("READONLY ")
        assert bulk(request(replica, "GET", "probe")) == "replicated"
        config = (f"sentinel monitor localgroup 127.0.0.1 {primary} 1\n"
                  "sentinel down-after-milliseconds localgroup 500\n"
                  "sentinel failover-timeout localgroup 8000\n")
        sent, _ = f.start(sentinel=config)
        wait_for(lambda: len(request(sent, "SENTINEL", "REPLICAS", "localgroup")[1]) == 1)
        proc.kill()
        proc.wait()
        def promoted():
            addr = request(sent, "SENTINEL", "GET-MASTER-ADDR-BY-NAME", "localgroup")[1]
            return addr and bulk(addr[1]) == str(replica) and bulk(request(replica, "ROLE")[1][0]) == "master"
        wait_for(promoted, 35)
        assert bulk(request(replica, "GET", "probe", protocol=3)) == "replicated"
        assert request(replica, "SET", "probe", "promoted", protocol=3) == ["+", "OK"]
        return {"full_sync":True,"same_connection_wait_ack":1,"replica_write_rejected":True,
                "sentinel_discovered_replica":True,"old_master_process":"killed",
                "promoted_replica_retained_value":True,"promoted_replica_accepted_write":True}
    finally:
        client.close()


def cluster(f):
    ports = []
    for _ in range(3):
        port,p = f.start(["--cluster-enabled","yes","--cluster-port",str(free_port()),
                          "--cluster-bus-port-protected-mode","no","--cluster-node-timeout","1000"])
        ports.append(port)
    subprocess.run([f.cli,"--cluster","create",*[f"127.0.0.1:{p}" for p in ports],
                    "--cluster-replicas","0","--cluster-yes"], check=True, stdout=subprocess.PIPE, timeout=35)
    key = b"{topology}:key"
    wait_for(lambda: all(b"cluster_state:ok" in bytes.fromhex(request(port,"CLUSTER","INFO")[1]) for port in ports))
    traces = []
    for proto in (2,3):
        replies = [request(p,"SET",key,"v",protocol=proto) for p in ports]
        slot = int(request(ports[0],"CLUSTER","KEYSLOT",key,protocol=proto)[1])
        assert ["+","OK"] in replies, replies
        owner = ports[replies.index(["+","OK"])]
        assert all(r==["+","OK"] if p==owner else r==["-",f"MOVED {slot} 127.0.0.1:{owner}"]
                   for p,r in zip(ports,replies))
        assert bulk(request(owner,"GET",key,protocol=proto))=="v"
        assert request(owner,"MGET",key,b"{other}:key",protocol=proto)[1].startswith("CROSSSLOT ")
        traces.append({"protocol":proto,"slot":slot,"owners_accepting_write":1,"moved_replies":2,
                       "owner_read":True,"crossslot_rejected":True})
    return traces


def persistence(f):
    results=[]
    # This reference-only fixture checks the portable RDB path. Candidate
    # native Write/Sync recovery is exercised by the native durability suites.
    for mode,opts in [("RDB",[])]:
        directory=Path(f.stack.enter_context(tempfile.TemporaryDirectory()))
        port,proc=f.start(opts,directory)
        c=Connection(port)
        try:
            assert c.request("MULTI")==["+","OK"]
            assert c.request("SET","a","one")==["+","QUEUED"]
            assert c.request("SET","b","two")==["+","QUEUED"]
            assert c.request("EXEC")==["*",[["+","OK"],["+","OK"]]]
            if mode=="RDB":
                assert c.request("SAVE")==["+","OK"]
        finally:
            c.close()
        proc.kill()
        proc.wait()
        f.start(opts,directory,port)
        assert [bulk(x) for x in request(port,"MGET","a","b")[1]]==["one","two"]
        results.append({"mode":mode,"reopen_after_kill":True,"both_keys_recovered":True})
    return results


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("redis-server","redis-cli","candidate","output"):
        parser.add_argument("--"+name,required=True,type=lambda s:Path(s).resolve())
    args=parser.parse_args()
    with ExitStack() as stack:
        f=Fixture(args.redis_server,args.redis_cli,stack)
        result={"reference":args.redis_server.name, "replication_and_sentinel":replication(f),
                "cluster":cluster(f), "persistence":persistence(f)}
    # Probe candidate startup only against its public CLI. A rejected profile is
    # recorded as unavailable; a future implementation must run the same topology.
    with tempfile.TemporaryDirectory() as tmp:
        for mode,opts in (("cluster",["--cluster-enabled","yes"]),("replica",["--replicaof","127.0.0.1","1"]),
                          ("sentinel",["--sentinel"])):
            cmd=[args.candidate,"127.0.0.1:0","2",*opts]
            proc=subprocess.Popen(cmd,cwd=tmp,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            try:
                stdout,stderr=proc.communicate(timeout=.5)
                result.setdefault("candidate_startup",{})[mode]={"exit":proc.returncode,"stderr":stderr.decode().strip()}
            except subprocess.TimeoutExpired:
                proc.kill()
                stdout,stderr=proc.communicate()
                result.setdefault("candidate_startup",{})[mode]={"exit":None,"started":bool(stdout),
                    "topology_tested":False}
    args.output.write_text(json.dumps(result,indent=2,sort_keys=True)+"\n")
    print(json.dumps(result,sort_keys=True))


if __name__=="__main__":
    main()

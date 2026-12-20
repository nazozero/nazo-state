#!/usr/bin/env python3
"""Exercise three persistent Nazo nodes with the official Redis Cluster CLI."""
import argparse
from contextlib import ExitStack, closing, contextmanager
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import traceback
from persistence import plain
from replica import process
from topology import free_ports, wait_for, request
from wire import Connection


@contextmanager
def reverse_failover_receipt(root, ports, master, replica, *,
                             stage="reverse manual failover role convergence"):
    """Retain the failed wait before fixture cleanup, without replacing it."""
    try:
        yield
    except Exception as original:
        def capture(read):
            try:
                return {"value": read()}
            except Exception as error:
                return {"exception_type": type(error).__name__, "message": str(error)}

        def log_tail(path):
            with path.open("rb") as log:
                log.seek(0, 2)
                log.seek(max(0, log.tell() - 65536))
                return log.read().decode(errors="replace")

        # Failure collection is best effort. In particular an unavailable node,
        # unreadable log, or failed stderr writer must not hide the original wait.
        try:
            receipt = {
                "event": "cluster-failover-exception",
                "stage": stage,
                "master_port": master,
                "replica_port": replica,
                "exception_type": type(original).__name__,
                "message": str(original),
                "traceback": "".join(traceback.format_exception(original)),
                "observations": [],
            }
            for port in (replica, master):
                for command in (("ROLE",), ("INFO", "REPLICATION")):
                    receipt["observations"].append({
                        "port": port, "command": command,
                        **capture(lambda: request(port, *command)),
                    })
            for port in ports:
                for command in (("CLUSTER", "INFO"), ("CLUSTER", "NODES")):
                    receipt["observations"].append({
                        "port": port, "command": command,
                        **capture(lambda: request(port, *command)),
                    })
            receipt["logs"] = capture(lambda: [
                {"name": path.name, **capture(lambda: log_tail(path))}
                for path in sorted(root.glob("*.log"))
            ])
            print(json.dumps(receipt), file=sys.stderr, flush=True)
        except Exception:
            pass
        raise


def native_transfer(source, dest, dest_id):
    # The third voter can be Redis. Only native endpoints participate in transfer.
    def directions():
        links = plain(request(source, "CLUSTER", "LINKS", protocol=3))
        return {link["direction"] for link in links if link["node"] == dest_id}

    wait_for(lambda: directions() == {"from", "to"})
    key = "native:2"  # Slot 887 belongs to the first CLI-assigned range.
    slot = plain(request(source, "CLUSTER", "KEYSLOT", key))
    assert request(source, "SET", key, "transfer", "PX", 120000) == ["+", "OK"]
    expiry = request(source, "PEXPIRETIME", key)
    assert expiry[0] == ":" and plain(expiry) > 0
    # An existing destination row must stop the transfer before ownership
    # changes. Leave a conflicting row with the classic ASKING procedure.
    source_id = plain(request(source, "CLUSTER", "MYID"))
    assert request(dest, "CLUSTER", "SETSLOT", slot, "IMPORTING", source_id) == ["+", "OK"]
    with closing(Connection(dest)) as importing:
        assert importing.request("ASKING") == ["+", "OK"]
        assert importing.request("SET", key, "existing") == ["+", "OK"]
    assert request(dest, "CLUSTER", "SETSLOT", slot, "STABLE") == ["+", "OK"]
    rejected = plain(request(dest, "CLUSTER", "MIGRATION", "IMPORT", slot, slot))

    def state(port, task):
        rows = plain(request(port, "CLUSTER", "MIGRATION", "STATUS", "ID", task, protocol=3))
        return rows[0]["state"] if rows else None

    for port in (dest, source):
        wait_for(lambda: state(port, rejected) == "failed")
    assert plain(request(source, "GET", key)) == "transfer"
    assert request(dest, "CLUSTER", "SETSLOT", slot, "IMPORTING", source_id) == ["+", "OK"]
    with closing(Connection(dest)) as importing:
        assert importing.request("ASKING") == ["+", "OK"]
        assert plain(importing.request("GETDEL", key)) == "existing"
    assert request(dest, "CLUSTER", "SETSLOT", slot, "STABLE") == ["+", "OK"]
    reply = request(dest, "CLUSTER", "MIGRATION", "IMPORT", slot, slot)
    assert reply[0] == "$" and len(plain(reply)) == 40, reply
    task = plain(reply)

    def completed():
        rows = plain(request(dest, "CLUSTER", "MIGRATION", "STATUS", "ID", task, protocol=3))
        assert len(rows) == 1 and rows[0]["state"] not in ("failed", "canceled"), rows
        return rows[0]["state"] == "completed"

    wait_for(completed)
    wait_for(lambda: request(source, "CLUSTER", "COUNTKEYSINSLOT", slot) == [":", "0"])
    assert request(source, "GET", key) == ["-", f"MOVED {slot} 127.0.0.1:{dest}"]
    assert plain(request(dest, "GET", key)) == "transfer"
    assert request(dest, "PEXPIRETIME", key) == expiry
    assert request(source, "CLUSTER", "FORGET", dest_id) == ["+", "OK"]
    assert dest_id not in plain(request(source, "CLUSTER", "NODES"))
    assert not directions()


def run(candidate, cli, reference=None):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        endpoints = free_ports(6)
        ports, buses = endpoints[:3], endpoints[3:]
        commands=[]
        processes=[]
        for i,(port,bus) in enumerate(zip(ports,buses)):
            cmd=[candidate,f"127.0.0.1:{port}","12",str(root/f"db{i}"),"sync",
                 "--cluster-enabled","yes","--cluster-bus-port-protected-mode","no","--cluster-port",str(bus),
                 "--cluster-config-file",str(root/f"node{i}.conf"),
                 "--cluster-node-timeout","2000"]
            if reference is not None and i==2:
                # Redis uses its own AOF for this restart check; candidate
                # nodes above use native Sync and never enable Redis AOF.
                (root/f"db{i}").mkdir()
                cmd=[reference,"--bind","127.0.0.1","--port",str(port),"--dir",str(root/f"db{i}"),
                     "--appendonly","yes","--appendfsync","always","--save","",
                     "--cluster-enabled","yes","--cluster-bus-port-protected-mode","no","--cluster-port",str(bus),
                     "--cluster-config-file",str(root/f"node{i}.conf"),"--cluster-node-timeout","2000"]
            commands.append(cmd)
            processes.append(process(stack,cmd,root))
            def ready():
                if processes[-1].poll() is not None:
                    raise RuntimeError((root/(Path(cmd[0]).name+".log")).read_text()[-3000:])
                return request(port,"PING")==["+","PONG"]
            wait_for(ready)
        try:
            created=subprocess.run([cli,"--cluster","create",*[f"127.0.0.1:{p}" for p in ports],
                                    "--cluster-replicas","0","--cluster-yes"],
                                   stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=35)
        except subprocess.TimeoutExpired as error:
            state = {port: bytes.fromhex(request(port,"CLUSTER","NODES")[1]).decode()[:3000]
                     for port in ports}
            logs = {path.name: path.read_text()[-4000:] for path in root.glob("*.log")}
            raise AssertionError({"cli": error.stdout, "nodes": state, "logs": logs})
        if created.returncode:
            raise AssertionError(created.stdout.decode())
        checked=subprocess.run([cli,"--cluster","check",f"127.0.0.1:{ports[0]}"],
                               stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=15)
        assert checked.returncode==0,checked.stdout.decode()
        wait_for(lambda:all(b"cluster_state:ok" in bytes.fromhex(
            request(port,"CLUSTER","INFO")[1]) for port in ports))
        ids=[request(p,"CLUSTER","MYID") for p in ports]
        moved=[]
        for protocol in (2,3):
            replies=[request(p,"SET","{cluster}:key","value",protocol=protocol) for p in ports]
            assert replies.count(["+","OK"])==1,replies
            owner=ports[replies.index(["+","OK"])]
            slot=request(owner,"CLUSTER","KEYSLOT","{cluster}:key")[1]
            assert all(r==["+","OK"] if p==owner else
                       r==["-",f"MOVED {slot} 127.0.0.1:{owner}"] for p,r in zip(ports,replies))
            assert request(owner,"GET","{cluster}:key",protocol=protocol)==["$",b"value".hex()]
            assert request(owner,"MGET","{a}:a","{b}:b",protocol=protocol)[1].startswith("CROSSSLOT ")
            assert request(owner,"SELECT",0,protocol=protocol)==["+","OK"]
            assert request(owner,"SELECT",1,protocol=protocol)==["-","ERR SELECT is not allowed in cluster mode"]
            assert request(owner,"SWAPDB",0,0,protocol=protocol)==["-","ERR SWAPDB is not allowed in cluster mode"]
            assert request(owner,"SWAPDB","bad","bad",protocol=protocol)==["-","ERR SWAPDB is not allowed in cluster mode"]
            moved.append({"protocol":protocol,"slot":int(slot),"owner":owner})
        sub=Connection(ports[0],3)
        stack.callback(sub.close)
        assert sub.request("SUBSCRIBE","global")==[">",[["$",b"subscribe".hex()],["$",b"global".hex()],[":","1"]]]
        assert request(ports[1],"PUBLISH","global","remote")==[":","0"]
        assert sub.read()==[">",[["$",b"message".hex()],["$",b"global".hex()],["$",b"remote".hex()]]]
        if reference is not None:
            assert request(ports[2], "PUBLISH", "global", "reference")==[":", "0"]
            assert sub.read()==[">",[["$",b"message".hex()],["$",b"global".hex()],["$",b"reference".hex()]]]
            reference_sub = Connection(ports[2], 3)
            stack.callback(reference_sub.close)
            reference_sub.request("SUBSCRIBE", "reference-channel")
            assert request(ports[0], "PUBLISH", "reference-channel", "candidate") == [":", "0"]
            assert reference_sub.read()==[">",[["$",b"message".hex()],["$",b"reference-channel".hex()],["$",b"candidate".hex()]]]
        shard=Connection(owner,3)
        stack.callback(shard.close)
        channel="{cluster}:channel"
        assert shard.request("SSUBSCRIBE",channel)==[">",[["$",b"ssubscribe".hex()],["$",channel.encode().hex()],[":","1"]]]
        assert request(owner,"SPUBLISH",channel,"sharded")==[":","1"]
        assert shard.read()==[">",[["$",b"smessage".hex()],["$",channel.encode().hex()],["$",b"sharded".hex()]]]
        assert shard.request("SUNSUBSCRIBE",channel)==[">",[["$",b"sunsubscribe".hex()],["$",channel.encode().hex()],[":","0"]]]
        slot=int(slot)
        other=next(p for p in ports if p!=owner)
        own_id=bytes.fromhex(request(owner,"CLUSTER","MYID")[1]).decode()
        other_id=bytes.fromhex(request(other,"CLUSTER","MYID")[1]).decode()
        assert request(other,"CLUSTER","SETSLOT",slot,"IMPORTING",own_id)==["+","OK"]
        assert request(owner,"CLUSTER","SETSLOT",slot,"MIGRATING",other_id)==["+","OK"]
        assert request(owner,"GET","{cluster}:missing")==["-",f"ASK {slot} 127.0.0.1:{other}"]
        ask=Connection(other)
        stack.callback(ask.close)
        assert ask.request("ASKING")==["+","OK"]
        assert ask.request("SET","{cluster}:migrated","imported")==["+","OK"]
        assert ask.request("GET","{cluster}:migrated")==["-",f"MOVED {slot} 127.0.0.1:{owner}"]
        payload = bytes.fromhex(request(owner, "DUMP", "{cluster}:key")[1])
        for protocol in (2, 3):
            importing = Connection(other, protocol)
            stack.callback(importing.close)
            restored = f"{{cluster}}:restore-asking:{protocol}"
            # The alias has an implicit, command-local ASKING flag. Ordinary
            # RESTORE remains routed to the owner, and the next GET must not
            # inherit the alias's permission to serve an importing slot.
            assert importing.request("RESTORE", restored, 0, payload) == ["-", f"MOVED {slot} 127.0.0.1:{owner}"]
            assert importing.request("RESTORE-ASKING", restored, 0, payload) == ["+", "OK"]
            assert importing.request("RESTORE-ASKING", restored, "bad", b"bad") == ["-", "BUSYKEY Target key name already exists."]
            assert importing.request("GET", restored) == ["-", f"MOVED {slot} 127.0.0.1:{owner}"]
            assert importing.request("ASKING") == ["+", "OK"]
            assert importing.request("GET", restored) == ["$", b"value".hex()]
            assert importing.request("GET", restored) == ["-", f"MOVED {slot} 127.0.0.1:{owner}"]
        assert request(other,"CLUSTER","SETSLOT",slot,"STABLE")==["+","OK"]
        assert request(owner,"CLUSTER","SETSLOT",slot,"STABLE")==["+","OK"]
        i=ports.index(owner)
        processes[i].kill()
        processes[i].wait()
        processes[i]=process(stack,commands[i],root)
        wait_for(lambda:request(owner,"PING")==["+","PONG"])
        assert request(owner,"CLUSTER","MYID")==ids[i]
        wait_for(lambda:request(owner,"GET","{cluster}:key")==["$",b"value".hex()])
        native_transfer(ports[0], ports[1], plain(ids[1]))
        return {"native_slot_transfer_and_expiry": True, "native_links_and_forget": True,
                "official_cli_create":True,"official_cli_check":True,"cluster_bus":"Redis RCmb protocol v1",
                "nodes":3,"reference_nodes":int(reference is not None),"slots":16384,"moved":moved,"crossslot_rejected":True,
                "global_publish_cross_node":True,"sharded_pubsub":True,"ask_import":True,
                "restore_asking_implicit_import_and_no_session_flag_leak":True,
                "swapdb_rejected_in_cluster_before_index_parsing":True,
                "node_id_slots_and_data_after_restart":True}


def failover(candidate, cli, reference=None, master_index=0):
    from redis.cluster import ClusterNode, RedisCluster
    import redis

    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        endpoints = free_ports(8)
        ports, buses = endpoints[:4], endpoints[4:]
        master = ports[master_index]
        survivors = [port for i, port in enumerate(ports) if i != master_index]
        processes = []
        commands = []
        for i, (port, bus) in enumerate(zip(ports, buses)):
            directory = root / f"db{i}"
            directory.mkdir()
            common = ["--cluster-enabled", "yes", "--cluster-bus-port-protected-mode", "no",
                      "--cluster-port", str(bus), "--cluster-node-timeout", "1000",
                      "--cluster-config-file", str(root / f"node{i}.conf")]
            if reference and i == 2:
                # This configures only the Redis participant's durability.
                cmd = [reference, "--bind", "127.0.0.1", "--port", str(port), "--dir", str(directory),
                       "--appendonly", "yes", "--appendfsync", "always", "--save", "", *common]
            else:
                cmd = [candidate, f"127.0.0.1:{port}", "12", str(directory), "sync", *common]
            commands.append(cmd)
            processes.append(process(stack, cmd, root, log_name=f"node-{i}-generation-0.log"))
            wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        created = subprocess.run(
            [cli, "--cluster", "create", *[f"127.0.0.1:{p}" for p in ports[:3]],
             "--cluster-replicas", "0", "--cluster-yes"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35,
        )
        assert created.returncode == 0, created.stdout.decode()
        def healthy(port):
            return b"cluster_state:ok" in bytes.fromhex(request(port, "CLUSTER", "INFO")[1])
        wait_for(lambda: all(healthy(port) for port in ports[:3]))
        assert request(ports[3], "CLUSTER", "MEET", "127.0.0.1", ports[0], buses[0]) == ["+", "OK"]
        wait_for(lambda: all(b"cluster_known_nodes:4" in bytes.fromhex(
            request(port, "CLUSTER", "INFO")[1]) for port in ports))
        master_id = bytes.fromhex(request(master, "CLUSTER", "MYID")[1]).decode()
        assert request(ports[3], "CLUSTER", "REPLICATE", master_id) == ["+", "OK"]
        wait_for(lambda: request(ports[3], "ROLE")[1][0] == ["$", b"slave".hex()])
        member = plain(request(ports[3], "CLUSTER", "MYID"))
        for command in ("REPLICAS", "SLAVES"):
            rows = plain(request(ports[3], "CLUSTER", command, master_id))
            assert len(rows) == 1 and rows[0].split()[0] == member and rows[0].split()[3] == master_id, rows
        clients = []
        for protocol in (2, 3):
            client = RedisCluster(
                startup_nodes=[ClusterNode("127.0.0.1", port) for port in ports[:3]],
                protocol=protocol, socket_timeout=2, socket_connect_timeout=1,
            )
            stack.callback(client.close)
            for i in range(24):
                assert client.set(f"client:{protocol}:{i}", str(i))
            pipe = client.pipeline()
            for i in range(24):
                pipe.get(f"client:{protocol}:{i}")
            assert pipe.execute() == [str(i).encode() for i in range(24)]
            clients.append(client)
        lower, upper = [(0, 5461), (5461, 10923), (10923, 16384)][master_index]
        key = next(f"{{failover:{i}}}:key" for i in range(100)
                   if lower <= int(request(master, "CLUSTER", "KEYSLOT", f"{{failover:{i}}}:key")[1]) < upper)
        writer = Connection(master)
        stack.callback(writer.close)
        assert writer.request("SET", key, "committed") == ["+", "OK"]
        wait_for(lambda: writer.request("WAIT", 1, 500) == [":", "1"])
        reader = Connection(ports[3])
        stack.callback(reader.close)
        assert reader.request("READONLY") == ["+", "OK"]
        assert reader.request("GET", key) == ["$", b"committed".hex()]
        started = time.monotonic()
        processes[master_index].kill()
        processes[master_index].wait()
        def promoted():
            return request(ports[3], "ROLE")[1][0] == ["$", b"master".hex()] and all(
                healthy(port) for port in survivors)
        try:
            wait_for(promoted, 35)
        except TimeoutError:
            observations = {port: request(port, "CLUSTER", "NODES") for port in survivors}
            logs = {path.name: path.read_text()[-4000:] for path in root.glob("*.log")}
            raise AssertionError({"nodes": observations, "logs": logs})
        elapsed = time.monotonic() - started
        assert request(ports[3], "GET", key) == ["$", b"committed".hex()]
        assert request(ports[3], "SET", key, "promoted") == ["+", "OK"]
        for client in clients:
            assert client.get(key) == b"promoted"
        checked = subprocess.run(
            [cli, "--cluster", "check", f"127.0.0.1:{ports[3]}"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=15,
        )
        assert checked.returncode == 0, checked.stdout.decode()
        processes[master_index] = process(stack, commands[master_index], root,
                                          log_name=f"node-{master_index}-generation-1.log")
        wait_for(lambda: request(master, "PING") == ["+", "PONG"])
        wait_for(lambda: request(master, "ROLE")[1][0] == ["$", b"slave".hex()], 15)
        returned = Connection(master)
        stack.callback(returned.close)
        assert returned.request("READONLY") == ["+", "OK"]
        wait_for(lambda: returned.request("GET", key) == ["$", b"promoted".hex()])
        wait_for(lambda: all(healthy(port) for port in ports))
        assert request(master, "CLUSTER", "FAILOVER") == ["+", "OK"]
        try:
            wait_for(lambda: request(master, "ROLE")[1][0] == ["$", b"master".hex()]
                     and request(ports[3], "ROLE")[1][0] == ["$", b"slave".hex()]
                     and all(healthy(port) for port in ports), 15)
        except TimeoutError:
            raise AssertionError({"nodes": {p: request(p, "CLUSTER", "NODES") for p in ports},
                                  "roles": {p: request(p, "ROLE") for p in ports},
                                  "logs": {p.name: p.read_text()[-4000:] for p in root.glob("*.log")}})
        assert request(master, "GET", key) == ["$", b"promoted".hex()]
        for client in clients:
            assert client.set(key, "manual")
            assert client.get(key) == b"manual"
        checked = subprocess.run(
            [cli, "--cluster", "check", f"127.0.0.1:{master}"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=15,
        )
        assert checked.returncode == 0, checked.stdout.decode()
        if master_index == 2:
            # The Nazo replica initiates the protocol against a real Redis master.
            try:
                wait_for(lambda: reader.request("GET", key) == ["$", b"manual".hex()])
            except TimeoutError:
                raise AssertionError({"last_read": reader.request("GET", key),
                                      "role": request(ports[3], "ROLE"),
                                      "nodes": request(ports[3], "CLUSTER", "NODES"),
                                      "replication": request(master, "INFO", "REPLICATION"),
                                      "logs": {p.name: p.read_text()[-6000:] for p in root.glob("*.log")}})
            replica_id = bytes.fromhex(request(ports[3], "CLUSTER", "MYID")[1]).decode()

            def redis_knows_replica():
                nodes = bytes.fromhex(request(master, "CLUSTER", "NODES")[1]).decode()
                for line in nodes.splitlines():
                    node, _, flags, parent, *_ = line.split()
                    if node == replica_id:
                        return "slave" in flags.split(",") and parent == master_id
                return False

            # Redis ignores MFSTART until its cluster view names the sender as its replica.
            with reverse_failover_receipt(root, ports, master, ports[3],
                                           stage="Redis replica topology readiness"):
                wait_for(redis_knows_replica)
            with reverse_failover_receipt(root, ports, master, ports[3]):
                assert request(ports[3], "CLUSTER", "FAILOVER") == ["+", "OK"]
                wait_for(lambda: request(ports[3], "ROLE")[1][0] == ["$", b"master".hex()]
                         and request(master, "ROLE")[1][0] == ["$", b"slave".hex()], 15)
            assert request(ports[3], "GET", key) == ["$", b"manual".hex()]
        return {"nodes": 4, "reference_voters": int(reference is not None), "initial_master": "Redis" if master_index == 2 else "Nazo",
                "real_psync_and_wait_before_failure": True, "readonly_replica_read": True,
                "master_process_killed": True, "majority_election_promoted_replica": True,
                "promoted_replica_retained_value": True, "official_cli_check_after_promotion": True,
                "old_master_rejoined_as_replica": True, "coordinated_manual_failover": True,
                "manual_failover_retained_values": True, "official_cli_check_after_manual_failover": True,
                "failover_seconds": round(elapsed, 3), "redis_py": redis.__version__,
                "client_protocols": [2, 3], "client_routing_pipeline_and_failover": True}


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--candidate",type=Path,required=True)
    p.add_argument("--cli",type=Path,required=True)
    p.add_argument("--reference",type=Path)
    p.add_argument("--failover",action="store_true")
    a=p.parse_args()
    candidate, cli = a.candidate.resolve(), a.cli.resolve()
    reference = a.reference.resolve() if a.reference else None
    result = run(candidate, cli, reference)
    if a.failover:
        result["replica_failover_and_clients"] = failover(candidate, cli, reference)
        if reference:
            result["reference_master_failover_and_rejoin"] = failover(candidate, cli, reference, 2)
    print(json.dumps(result,indent=2))

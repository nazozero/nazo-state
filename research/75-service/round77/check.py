#!/usr/bin/env python3
"""Targeted new compatibility and aggregate-resource acceptance."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import socket
import struct
import sys
import tempfile
import time
from study import LOCK, command, connection, frame, read, resources, server


def transaction_probe(addr):
    with connection(addr) as ctl, connection(addr) as c:
        command(ctl,b"DEL",b"transaction-sentinel")
        c[0].sendall(frame(b"MULTI")+frame(b"SET",b"transaction-sentinel",b"bad")+frame(b"NO_SUCH_COMMAND")+frame(b"EXEC"))
        replies=[]
        try:
            for _ in range(4):
                replies.append(repr(read(c[1])))
        except EOFError:
            replies.append("EOF")
        state=command(ctl,b"GET",b"transaction-sentinel")
        return {"replies":replies,"value":repr(state)}


def compatibility(addr, expected_safe):
    import redis
    options=dict(host=addr[0],port=addr[1],protocol=2,socket_timeout=5,health_check_interval=1)
    c=redis.Redis(**options)
    report={"redis_py_version":redis.__version__,"transaction_raw":transaction_probe(addr)}
    if expected_safe:
        assert report["transaction_raw"]["value"]=="None"
    c.delete(b"py-transaction")
    pipe=c.pipeline() # actual default transactional client, not custom framing
    pipe.set(b"py-transaction",b"bad")
    pipe.execute_command(b"NO_SUCH_COMMAND")
    try:
        pipe.execute()
        raise AssertionError("unexpected transaction success")
    except redis.RedisError as exc:
        report["transaction_client_error"]=type(exc).__name__
    report["transaction_client_value"]=repr(c.get(b"py-transaction"))
    if expected_safe:
        assert c.get(b"py-transaction") is None
    # Pool reconnect after server close, health-check and nontransactional pipeline.
    reports=[]
    for cycle in range(3):
        pipeline=c.pipeline(transaction=False)
        for i in range(96):
            pipeline.set(f"pool:{i}",str(cycle))
            pipeline.get(f"pool:{i}")
        got=pipeline.execute()
        assert got==[v for _ in range(96) for v in (True,str(cycle).encode())]
        c.connection_pool.disconnect()
        assert c.ping()
        reports.append(len(got))
    report["pool_reconnect_ordered_results"]=sum(reports)
    # New boundary: maximum input simultaneously contains maximum key and value.
    key=bytes(range(256))*2048
    value=key[::-1]
    assert c.set(key,value) and c.get(key)==value
    assert c.getdel(key)==value and not c.exists(key)
    report["max_key_and_value_bytes"]=len(key)+len(value)
    # Semantic errors must not close normal pipelines or consume adjacent commands.
    with connection(addr) as wire:
        cmds=[(b"SET",b"keep",b"yes"),(b"INCR",b"keep"),(b"GET",b"keep"),(b"DEL",b"keep",b"other"),(b"PING",)]
        wire[0].sendall(b"".join(frame(*x) for x in cmds))
        got=[read(wire[1]) for _ in cmds]
        assert got[0]==b"+OK\r\n" and got[1].startswith(b"-ERR") and got[2]==b"yes" and got[-1]==b"+PONG\r\n"
        report["error_pipeline_replies"]=[repr(x) for x in got]
    c.close()
    return report


def boundary(addr,pid):
    base=resources(pid)
    started=time.monotonic()
    with contextlib.ExitStack() as stack:
        ctl=stack.enter_context(connection(addr))
        assert command(ctl,b"SET",b"big",b"z"*524288)==b"+OK\r\n"
        partial=[]
        slow=[]
        # 128 incomplete 512 KiB frames, 128 output-stalled pipelines, 255 idle.
        # Total exactly 512 sockets including control. This is network memory,
        # distinct from deliberately unbounded KV dataset growth.
        header=b"*3\r\n$3\r\nSET\r\n$4\r\npart\r\n$524288\r\n"
        for _ in range(128):
            s=stack.enter_context(socket.create_connection(addr,5));s.sendall(header+b"x"*524287);partial.append(s)
        for i in range(128):
            s=stack.enter_context(socket.socket());s.settimeout(5);s.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,8192);s.connect(addr)
            s.sendall(frame(b"GET",b"big")*32+frame(b"SET",f"blocked:{i}".encode(),b"bad"));slow.append(s)
        for _ in range(255):
            c=stack.enter_context(connection(addr));assert command(c,b"PING")==b"+PONG\r\n"
        time.sleep(.25)
        setup_seconds=time.monotonic()-started
        assert setup_seconds < 8, "capacity check must precede the 10 s deadlines"
        peak=resources(pid)
        socket_inodes={p.readlink().name[8:-1] for p in Path(f"/proc/{pid}/fd").iterdir()
                       if p.readlink().name.startswith("socket:[")}
        queues=[line.split()[4] for line in Path(f"/proc/{pid}/net/tcp").read_text().splitlines()[1:]
                if line.split()[9] in socket_inodes]
        socket_queues={"connections_and_listener":len(queues),"tx_bytes":sum(int(q.split(":")[0],16) for q in queues),
                       "rx_bytes":sum(int(q.split(":")[1],16) for q in queues)}
        assert command(ctl,b"PING")==b"+PONG\r\n"
        # Over-capacity connection never executes its write, even if TCP handshake succeeds.
        with socket.create_connection(addr,5) as extra:
            try:
                extra.sendall(frame(b"SET",b"over-limit",b"bad"));extra.recv(1024)
            except (ConnectionResetError,BrokenPipeError):
                pass
        assert command(ctl,b"GET",b"over-limit") is None
        for i in range(128):
            assert command(ctl,b"GET",f"blocked:{i}".encode()) is None
        # Verify only the slot-local deadline expires; idle clients are retained.
        time.sleep(10.5)
        for s in partial:
            try:
                assert s.recv(1)==b""
            except ConnectionResetError:
                pass
        assert command(ctl,b"GET",b"part") is None
        assert command(ctl,b"PING")==b"+PONG\r\n"
        post=resources(pid)
        with connection(addr) as reopened:
            assert command(reopened,b"PING")==b"+PONG\r\n"
        for i in range(128):
            assert command(ctl,b"GET",f"blocked:{i}".encode()) is None
    time.sleep(.2)
    final=resources(pid)
    return {"connections":512,"partial":128,"stalled_readers":128,"idle":255,"base":base,"peak":peak,"after_deadline":post,"after_close":final,
            "setup_seconds":setup_seconds,"kernel_queued_payload":socket_queues,
            "attempted_output_bytes":128*32*524288,"blocked_writes_unexecuted":128,"over_capacity_write_absent":True,"partial_write_absent":True}


def durable(binary,core):
    with tempfile.TemporaryDirectory(prefix="nazo77-restart-") as root:
        with server("nazo",binary,core,512,directory=root,sync=True) as (addr,p),connection(addr) as c:
            pipeline=[]
            for i in range(128):
                pipeline += [frame(b"INCR",b"ordered-counter"),frame(b"GET",b"ordered-counter")]
            c[0].sendall(b"".join(pipeline))
            for i in range(1,129):
                assert read(c[1])==i and read(c[1])==str(i).encode()
            assert transaction_probe(addr)["value"]=="None"
            assert command(c,b"SET",b"ttl",b"present",b"PX",b"1000")==b"+OK\r\n"
            p.kill();p.wait()
        time.sleep(1.1)
        with server("nazo",binary,core,512,directory=root,sync=True) as (addr,p),connection(addr) as c:
            assert command(c,b"GET",b"ordered-counter")==b"128"
            assert command(c,b"GET",b"transaction-sentinel") is None
            assert command(c,b"GET",b"ttl") is None
    return {"ordered_sync_replies":256,"confirmed_counter_after_sigkill":128,"rejected_transaction_absent":True,"ttl_recovered":True}


def failure(binary,core,preload):
    with tempfile.TemporaryDirectory(prefix="nazo77-fault-") as root:
        gate=Path(root)/"inject"
        env=os.environ|{"LD_PRELOAD":str(preload),"NAZO77_ERROR_GATE":str(gate)}
        with server("nazo",binary,core,512,directory=root,sync=True,env=env) as (addr,p),connection(addr) as ctl,connection(addr) as c:
            assert command(ctl,b"SET",b"confirmed",b"yes")==b"+OK\r\n"
            gate.touch()
            c[0].sendall(frame(b"INCR",b"failed-counter")+frame(b"SET",b"must-not-run",b"bad"))
            failed=read(c[1])
            assert failed.startswith(b"-MISCONF") and c[1].read(1)==b""
            poisoned=command(ctl,b"GET",b"confirmed")
            assert poisoned.startswith(b"-MISCONF")
            p.kill();p.wait()
        with server("nazo",binary,core,512,directory=root,sync=True) as (addr,p),connection(addr) as c:
            assert command(c,b"GET",b"confirmed")==b"yes"
            unacked=command(c,b"GET",b"failed-counter")
            assert unacked==b"1" # the injected error followed a successful real fdatasync
            assert command(c,b"GET",b"must-not-run") is None
    return {"injected":"EIO after successful fdatasync","reply":repr(failed),"subsequent_read":repr(poisoned),
            "confirmed_survives":True,"unacknowledged_recovered":repr(unacked),"later_pipeline_write_absent":True}


def churn(addr,pid):
    snapshots=[]
    sessions=ordered=0
    with connection(addr) as ctl:
        assert command(ctl,b"SET",b"churn-large",b"x"*524288)==b"+OK\r\n"
        for wave in range(32):
            with contextlib.ExitStack() as group:
                peers=[group.enter_context(connection(addr)) for _ in range(64)]
                for i,c in enumerate(peers):
                    key=f"churn:{i}".encode();value=str(wave).encode()
                    c[0].sendall(frame(b"SET",key,value)+frame(b"GET",key))
                for i,c in enumerate(peers):
                    assert read(c[1])==b"+OK\r\n" and read(c[1])==str(wave).encode()
                    ordered+=2
                    if i%3==0:
                        c[0].sendall(frame(b"GET",b"churn-large")*16)
                        c[0].setsockopt(socket.SOL_SOCKET,socket.SO_LINGER,struct.pack("ii",1,0))
                    elif i%3==1:
                        c[0].sendall(frame(b"QUIT")+frame(b"SET",b"after-quit",b"bad"))
                        assert read(c[1])==b"+OK\r\n" and c[1].read(1)==b""
                    else:
                        c[0].sendall(b"*3\r\n$3\r\nSET\r\n$7\r\nincompl\r\n$12\r\nx")
                sessions+=len(peers)
            assert command(ctl,b"PING")==b"+PONG\r\n"
            assert command(ctl,b"GET",b"after-quit") is None
            assert command(ctl,b"GET",b"incompl") is None
            if wave%4==0:snapshots.append(resources(pid))
        time.sleep(.2)
        for i in range(64):assert command(ctl,b"GET",f"churn:{i}".encode())==b"31"
    return {"sessions":sessions,"ordered_replies":ordered,"rst_large_reply":True,"quit_later_write_absent":True,
            "incomplete_write_absent":True,"samples_kib":snapshots,"final_kib":resources(pid)}


def rejected_watch(addr,pid):
    with connection(addr) as c,connection(addr) as ctl:
        c[0].sendall(frame(b"SET",b"before-watch",b"ok")+frame(b"WATCH",b"x")+frame(b"SET",b"after-watch",b"bad"))
        assert read(c[1])==b"+OK\r\n"
        assert read(c[1]).startswith(b"-ERR transactions") and c[1].read(1)==b""
        assert command(ctl,b"GET",b"before-watch")==b"ok"
        assert command(ctl,b"GET",b"after-watch") is None
    return {"watch_rejected":True,"preceding_reply_and_state_preserved":True,"subsequent_write_absent":True}


def main():
    p=argparse.ArgumentParser()
    for a in ("baseline","candidate","redis","valkey"):
        p.add_argument("--"+a,type=Path)
    p.add_argument("--core",type=int,required=True)
    p.add_argument("--output",type=Path,required=True)
    p.add_argument("--preload",type=Path)
    p.add_argument("--panel",choices=("compat","boundary","durable","fault","churn","watch"),required=True)
    args=p.parse_args()
    with open(LOCK,"a") as lock,args.output.open("x") as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        if args.panel=="compat":
            for arm in ("baseline","candidate","redis","valkey"):
                binary=getattr(args,arm)
                if binary is None:continue
                with server("nazo" if arm in ("baseline","candidate") else arm,binary,args.core,512) as (addr,proc):
                    row=compatibility(addr,arm!="baseline")
                print(json.dumps({"arm":arm,"sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),**row}),file=out,flush=True)
        elif args.panel in ("boundary","churn","watch"):
            with server("nazo",args.candidate,args.core,512) as (addr,proc):
                row={"boundary":boundary,"churn":churn,"watch":rejected_watch}[args.panel](addr,proc.pid)
            print(json.dumps(row),file=out,flush=True)
        elif args.panel=="durable":
            print(json.dumps(durable(args.candidate,args.core)),file=out,flush=True)
        else:
            print(json.dumps(failure(args.candidate,args.core,args.preload)),file=out,flush=True)


if __name__=="__main__":main()

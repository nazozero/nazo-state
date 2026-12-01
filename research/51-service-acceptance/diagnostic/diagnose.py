#!/usr/bin/env python3
"""Bounded same-request trace on an ordinary localhost GET and a separate Sync writer."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import socket
import statistics
import struct
import subprocess
import tempfile
import threading
import time

N = 96
BURSTS = 12
WIDTH = 8
EVENT = struct.Struct("<QQiiiiq")
LOCK = "/tmp/nazo-state-round5-timing.lock"


def frame(*args):
    return f"*{len(args)}\r\n".encode()+b"".join(
        f"${len(arg)}\r\n".encode()+arg+b"\r\n" for arg in args)


def tag(i, kind):
    return f"u51{kind}{i:08d}".encode()


def save(path, data):
    with path.open("x") as f:
        json.dump(data, f, indent=2)
        f.write("\n")


def sleep_until(ns):
    time.sleep(max(0, (ns-time.monotonic_ns())/1e9))


def socket_for_probe():
    s=socket.socket()
    s.bind(("127.0.0.1",0))
    s.settimeout(4)
    s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    return s


def trace_rows(path):
    data=path.read_bytes()
    used,magic=struct.unpack_from("<QQ",data)
    if magic!=0x5535314556543031 or 16+used*EVENT.size>len(data):
        raise ValueError("bad trace header or event capacity exhausted")
    return [dict(zip(("begin","end","kind","tid","fd","tag","value"),
                      EVENT.unpack_from(data,16+i*EVENT.size))) for i in range(used)]


def overlap(start,end,intervals):
    merged=0
    cursor=start
    for a,b in sorted(intervals):
        lo=max(cursor,a,start)
        hi=min(b,end)
        if lo<hi:
            merged+=hi-lo
            cursor=hi
    return merged


def summarize(main,events,port):
    maps=[e for e in events if e["kind"]==1 and e["value"]==port]
    assert len(maps)==1, "exactly one probe slot and fd binding required"
    m=maps[0]
    ready=[e for e in events if e["kind"]==2 and e["fd"]==m["fd"] and e["tag"]==m["tag"] and e["tid"]==m["tid"]]
    sync=[e for e in events if e["kind"]==5]
    detail=[]
    excluded={}
    for q in main:
        i=q["tag"]
        def omit(reason):
            excluded.setdefault(reason,[]).append(i)
        rx=[e for e in events if e["kind"]==3 and e["tag"]==i and e["fd"]==m["fd"] and e["tid"]==m["tid"]]
        tx=[e for e in events if e["kind"]==4 and e["tag"]==i and e["fd"]==m["fd"] and e["tid"]==m["tid"]]
        if len(rx)!=1 or len(tx)!=1 or rx[0]["value"]!=q["request_bytes"] or tx[0]["value"]!=q["reply_bytes"]:
            omit("one_full_tagged_server_recv_and_send_unobserved")
            continue
        read,write=rx[0],tx[0]
        wake=[e for e in ready if q["client_send_begin"]<=e["end"]<=read["begin"]]
        if len(wake)!=1:
            omit("no_unique_in_event_before_recv")
            continue
        w=wake[0]["end"]
        bounds=[q["client_send_begin"],w,read["begin"],read["end"],write["begin"],q["done"]]
        if bounds!=sorted(bounds):
            omit("cross_endpoint_order_unresolved")
            continue
        segments=("client_send_begin_to_epoll_return","epoll_return_to_recv_entry",
                  "recv_syscall","recv_return_to_send_entry","send_entry_to_client_valid_reply")
        row={"tag":i,"reactor_tid":m["tid"],"generator_or_prior_request_ns":q["client_send_begin"]-q["due"],
             "send_syscall_ns":write["end"]-write["begin"],"client_send_ns":q["client_send_end"]-q["client_send_begin"]}
        for j,label in enumerate(segments):
            a,b=bounds[j:j+2]
            row[label+"_ns"]=b-a
            for loc,same in (("reactor",True),("other_tid",False)):
                row[label+"_overlap_fdatasync_"+loc+"_ns"]=overlap(a,b,
                    [(e["begin"],e["end"]) for e in sync if (e["tid"]==m["tid"])==same and e["value"]==0])
        detail.append(row)
    return {"registered_probe_fd":m["fd"],"epoll_slot":m["tag"],"reactor_tid":m["tid"],
            "offered":len(main),"tagged_full_chains":len(detail),"excluded":excluded,
            "sync_calls_including_seed":len(sync),"failed_sync_count":sum(e["value"]!=0 for e in sync),
            "sync_calls_returned_during_probe":sum(main[0]["client_send_begin"]<=e["end"]<=main[-1]["done"] for e in sync),
            "same_request":detail}


def measured(args,shim,arm,index):
    out=args.out/f"{index}-{arm}"
    out.mkdir()
    with tempfile.TemporaryDirectory(prefix="u51diag-",dir=args.data_dir) as db, socket_for_probe() as p:
        source_port=p.getsockname()[1]
        with socket.socket() as reserve:
            reserve.bind(("127.0.0.1",0))
            port=reserve.getsockname()[1]
        address=("127.0.0.1",port)
        setup=["taskset","-c",str(args.server_core)]
        blob=out/"intervals.bin"
        if arm=="trace":
            setup+=["env",f"LD_PRELOAD={shim}",f"U51_TRACE_PATH={blob}",f"U51_PROBE_PORT={source_port}"]
        with (out/"server.log").open("xb") as log:
            proc=subprocess.Popen(setup+[str(args.candidate),f"127.0.0.1:{port}","16",db],stdin=subprocess.DEVNULL,stdout=log,stderr=log)
            try:
                limit=time.monotonic()+6
                while True:
                    try:
                        writer=socket.create_connection(address,.5)
                        break
                    except OSError:
                        if proc.poll() is not None or time.monotonic()>limit:
                            raise
                        time.sleep(.02)
                with writer,writer.makefile("rb") as ack:
                    writer.settimeout(4)
                    writer.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                    for i in range(N):
                        writer.sendall(frame(b"SET",tag(i,"p"),tag(i,"v")))
                        assert ack.readline()==b"+OK\r\n"
                    p.connect(address)
                    origin=time.monotonic_ns()+100_000_000
                    bursts=[]
                    errors=[]
                    def writes():
                        try:
                            os.sched_setaffinity(0,{args.writer_core})
                            for j in range(BURSTS):
                                wire=b"".join(frame(b"SET",b"u51-busy",tag(j*WIDTH+k,"w")) for k in range(WIDTH))
                                due=origin+(j+1)*8_000_000
                                sleep_until(due)
                                start=time.monotonic_ns()
                                writer.sendall(wire)
                                for _ in range(WIDTH):
                                    assert ack.readline()==b"+OK\r\n"
                                bursts.append([due,start,time.monotonic_ns(),WIDTH])
                        except Exception as exc:
                            errors.append(repr(exc))
                    thread=threading.Thread(target=writes)
                    thread.start()
                    main=[]
                    try:
                        for i in range(N):
                            req=frame(b"GET",tag(i,"p"))
                            expected=b"$12\r\n"+tag(i,"v")+b"\r\n"
                            due=origin+i*2_000_000
                            sleep_until(due)
                            start=time.monotonic_ns()
                            p.sendall(req)
                            sent=time.monotonic_ns()
                            buf=bytearray()
                            while len(buf)<len(expected):
                                chunk=p.recv(len(expected)-len(buf))
                                if not chunk:
                                    raise EOFError("partial GET reply")
                                buf.extend(chunk)
                            assert buf==expected
                            main.append(dict(tag=i,due=due,client_send_begin=start,client_send_end=sent,done=time.monotonic_ns(),
                                             request_bytes=len(req),reply_bytes=len(expected)))
                    finally:
                        thread.join(8)
                    assert not thread.is_alive() and not errors and len(bursts)==BURSTS, errors
                    writer.sendall(frame(b"GET",b"u51-busy"))
                    assert ack.readline()==b"$12\r\n" and ack.read(14)==tag(BURSTS*WIDTH-1,"w")+b"\r\n"
            finally:
                proc.terminate()
                try:
                    proc.wait(4)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
    save(out/"client.json",dict(probe=main,burst_intervals=bursts))
    stats={"arm":arm,"rep":index,"probe_source_port":source_port,"accepted_and_validated":len(main),
           "writer_acks":len(bursts)*WIDTH,"writer_drain_ns":bursts[-1][2]-bursts[0][1]}
    for k,origin_key in (("scheduled_to_done","due"),("send_entry_to_done","client_send_begin")):
        v=sorted(r["done"]-r[origin_key] for r in main)
        stats[k]={"median_ns":statistics.median(v),"p95_ns":v[(len(v)*95+99)//100-1],"max_ns":max(v)}
    if arm=="trace":
        rows=trace_rows(blob)
        save(out/"server-events.json",rows)
        blob.unlink()
        answer=summarize(main,rows,source_port)
        save(out/"attribution.json",answer)
        stats.update(covered=answer["tagged_full_chains"],sync_calls=answer["sync_calls_including_seed"],
                     sync_calls_during_probe=answer["sync_calls_returned_during_probe"])
        stats["coverage_ok"]=(stats["covered"]==N and stats["sync_calls_during_probe"]>0 and answer["failed_sync_count"]==0)
    return stats


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    for k in ("candidate","data-dir","out"):
        ap.add_argument("--"+k,type=Path,required=True)
    for k in ("server-core","probe-core","writer-core"):
        ap.add_argument("--"+k,type=int,required=True)
    a=ap.parse_args()
    for k in ("candidate","data_dir","out"):
        setattr(a,k,getattr(a,k).resolve())
    cpus={a.server_core,a.probe_core,a.writer_core}
    assert len(cpus)==3 and cpus<=os.sched_getaffinity(0)
    mount=subprocess.check_output(["findmnt","-n","-T",str(a.data_dir),"-o","FSTYPE,SOURCE,TARGET"],text=True).strip()
    if not mount.split() or mount.split()[0]!="ext4":
        raise SystemExit(f"need an ext4 Sync directory, observed {mount!r}")
    a.out.mkdir(parents=True,exist_ok=False)
    shim=a.out/"intervals.so"
    c=Path(__file__).with_name("intervals.c")
    subprocess.run(["cc","-O2","-Wall","-Wextra","-Werror","-shared","-fPIC",str(c),"-o",str(shim),"-ldl"],check=True)
    save(a.out/"identity.json",dict(mount=mount,clock="CLOCK_MONOTONIC",candidate=str(a.candidate),
         sha256={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in (a.candidate,shim,c,Path(__file__))},
         cap_commands_per_run=N*2+BURSTS*WIDTH+1,roles=[a.server_core,a.probe_core,a.writer_core],preload_scope="server ELF only"))
    os.sched_setaffinity(0,{a.probe_core})
    results=[]
    with open(LOCK,"a") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for i,arm in enumerate(("plain","trace","trace","plain")):
            results.append(measured(a,shim,arm,i))
    save(a.out/"summary.json",results)
    print(json.dumps(results,indent=2))
    if any(not r.get("coverage_ok",True) for r in results):
        raise SystemExit("diagnostic coverage gate failed; inspect exclusions")


if __name__=="__main__":
    main()

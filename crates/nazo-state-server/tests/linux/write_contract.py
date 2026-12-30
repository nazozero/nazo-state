#!/usr/bin/env python3
"""RESP pipeline/barrier/checkpoint/slow-peer/reopen controls for instance modes."""
import argparse
import contextlib
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import time


def frame(*args):
    return f"*{len(args)}\r\n".encode() + b"".join(f"${len(x)}\r\n".encode()+x+b"\r\n" for x in args)


def reply(stream):
    line = stream.readline()
    assert line.endswith(b"\r\n"), line
    if line[:1] == b"$":
        n = int(line[1:])
        return None if n == -1 else stream.read(n+2)[:-2]
    if line[:1] == b"*":
        return [reply(stream) for _ in range(int(line[1:]))]
    return line


@contextlib.contextmanager
def server(binary, args, env=None):
    proc = subprocess.Popen([str(binary),"127.0.0.1:0","4"]+args,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env)
    try:
        line=proc.stdout.readline().decode().strip()
        assert line, proc.stderr.read().decode()
        host,port=line.rsplit(":",1)
        yield proc,(host,int(port))
    finally:
        proc.kill()
        proc.communicate(timeout=5)


def checkpoint_lag(binary, shim):
    temp = Path(tempfile.mkdtemp(prefix="resp-checkpoint-lag-"))
    directory = temp / "state"
    args = [str(directory), "--appendfsync", "everysec", "--ack-after-write", "no"]
    env = dict(os.environ, LD_PRELOAD=str(shim), NAZO_WRITE_DIR=str(directory),
               NAZO_WRITE_PHASE="checkpoint-lag")
    with server(binary, args, env) as (proc, address), \
            socket.create_connection(address, timeout=10) as sock, \
            socket.create_connection(address, timeout=10) as writer:
        stream, other = sock.makefile("rb"), writer.makefile("rb")
        armed = directory / "armed"
        # A muted checkpoint must not overwrite the preceding SET reply.
        for mute, value in [(False, b"x"), (True, b"y")]:
            armed.touch()
            skip = frame(b"CLIENT", b"REPLY", b"SKIP") if mute else b""
            sock.sendall(frame(b"SET", b"a", b"before") + skip + frame(b"NZCHECKPOINT") + frame(b"PING"))
            deadline = time.monotonic() + 5
            events = directory / "events"
            while not events.exists():
                assert proc.poll() is None and time.monotonic() < deadline
                time.sleep(.005)
            armed.unlink()
            events.unlink()
            writer.sendall(frame(b"SET", b"tail", value * 270000) + frame(b"NZSYNC"))
            assert reply(other) == reply(other) == b"+OK\r\n"
            assert reply(stream) == b"+OK\r\n"
            if not mute:
                assert reply(stream) == b"+OK\r\n"
            assert reply(stream) == b"+PONG\r\n"
        sock.sendall(frame(b"SET", b"a", b"after") + frame(b"GET", b"a") +
                     frame(b"NZSYNC") + frame(b"NZCHECKPOINT"))
        assert reply(stream) == b"+OK\r\n" and reply(stream) == b"after"
        assert reply(stream) == reply(stream) == b"+OK\r\n"
        writer.sendall(frame(b"PING"))
        assert reply(other) == b"+PONG\r\n"
    with server(binary, args) as (_, address), socket.create_connection(address, timeout=10) as sock:
        sock.sendall(frame(b"MGET", b"a", b"tail"))
        assert reply(sock.makefile("rb")) == [b"after", b"y" * 270000]
    shutil.rmtree(temp)


def main():
    p=argparse.ArgumentParser();p.add_argument("binary",type=Path);p.add_argument("--output",type=Path,required=True);a=p.parse_args()
    checks=[]
    for mode in ["memory","default-everysec","always","no"]:
        with tempfile.TemporaryDirectory(prefix="resp-write-") as temp:
            directory=Path(temp)/"state"
            args=[] if mode=="memory" else [str(directory)]+([] if mode=="default-everysec" else ["--appendfsync",mode])
            with server(a.binary.resolve(),args) as (proc,address):
                with socket.create_connection(address,timeout=10) as sock:
                    stream=sock.makefile("rb")
                    commands=[(b"SET",b"a",b"0")]+[(b"INCR",b"a") for _ in range(64)]+[(b"NZSYNC",),(b"GET",b"a"),(b"NZCHECKPOINT",),(b"SET",b"b",b"after")]
                    sock.sendall(b"".join(frame(*x) for x in commands))
                    assert reply(stream)==b"+OK\r\n"
                    for i in range(64): assert reply(stream)==f":{i+1}\r\n".encode()
                    barrier=reply(stream)
                    assert barrier==(b"-ERR persistence is disabled\r\n" if mode=="memory" else b"+OK\r\n"),barrier
                    assert reply(stream)==b"64"
                    cp=reply(stream)
                    assert cp==barrier,cp
                    assert reply(stream)==b"+OK\r\n"
                    sock.sendall(frame(b"NZSYNC",b"extra"))
                    assert reply(stream).startswith(b"-ERR")
                    sock.sendall(frame(b"MSET",b"x",b"1",b"y",b"1")+frame(b"NZSYNC")+frame(b"MGET",b"x",b"y"))
                    assert reply(stream)==b"+OK\r\n"; assert reply(stream)==barrier
                    assert reply(stream)==[b"1",b"1"]
                    sock.sendall(frame(b"SET",b"large",b"v"*65536));assert reply(stream)==b"+OK\r\n"
                    slow=socket.create_connection(address,timeout=10)
                    slow.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,1024)
                    slow.sendall(frame(b"GET",b"large")*256)
                    sock.sendall(frame(b"PING"));assert reply(stream)==b"+PONG\r\n"
                    slow.close()
                    sock.sendall(frame(b"SET",b"last",b"ok")+frame(b"NZSYNC"));assert reply(stream)==b"+OK\r\n";assert reply(stream)==barrier
                assert proc.poll() is None
            if mode!="memory":
                # SIGKILL above deliberately skipped destructors and service shutdown.
                with server(a.binary.resolve(),args) as (_,address):
                    with socket.create_connection(address,timeout=10) as sock:
                        sock.sendall(frame(b"MGET",b"a",b"b",b"x",b"y",b"last"))
                        assert reply(sock.makefile("rb"))==[b"64",b"after",b"1",b"1",b"ok"]
            checks.append({"mode":mode,"passed":True,"pipeline_increments":64,"slow_peer_reads":256,"reopened":mode!="memory"})
    with tempfile.TemporaryDirectory(prefix="resp-write-error-") as temp:
        directory=Path(temp)/"state"
        shim=Path(temp)/"probe.so"
        source=Path(__file__).resolve().parents[4]/"tools/acceptance/write_contract_probe.c"
        subprocess.run(["cc","-Wall","-Wextra","-Werror","-shared","-fPIC",str(source),"-o",str(shim)],check=True)
        checkpoint_lag(a.binary.resolve(), shim)
        env=dict(os.environ,LD_PRELOAD=str(shim),NAZO_WRITE_DIR=str(directory),NAZO_WRITE_PHASE="sync-eio")
        # With another live connection the reactor hands grouped writes to the WAL worker.
        with server(a.binary.resolve(), [str(directory), "--appendfsync", "always"], env) as (_, address), \
                socket.create_connection(address, timeout=10) as reader, \
                socket.create_connection(address, timeout=10) as writer:
            reader.sendall(frame(b"PING"))
            stream = reader.makefile("rb")
            assert reply(stream) == b"+PONG\r\n"
            armed = directory / "armed"
            armed.touch()
            writer.sendall(frame(b"MSET", b"x", b"1", b"y", b"2") + frame(b"GET", b"x"))
            assert writer.recv(1) == b"", "failed sync leaked a grouped reply"
            reader.sendall(frame(b"GET", b"y"))
            assert reply(stream) == b"-MISCONF storage operation failed\r\n"
            armed.unlink()
        with server(a.binary.resolve(),[str(directory),"--appendfsync","no"],env) as (_,address):
            with socket.create_connection(address,timeout=10) as sock:
                stream=sock.makefile("rb")
                sock.sendall(frame(b"SET",b"a",b"published"));assert reply(stream)==b"+OK\r\n"
                sock.sendall(frame(b"GET",b"a"));assert reply(stream)==b"published"
                (directory/"armed").write_bytes(b"1")
                sock.sendall(frame(b"NZSYNC")+frame(b"SET",b"suffix",b"forbidden"))
                assert stream.read()==b"", "failed barrier leaked a reply"
            with socket.create_connection(address,timeout=10) as sock:
                sock.sendall(frame(b"GET",b"a"))
                assert reply(sock.makefile("rb"))==b"-MISCONF storage operation failed\r\n"
        with server(a.binary.resolve(),[str(directory),"--appendfsync","no"]) as (_,address):
            with socket.create_connection(address,timeout=10) as sock:
                sock.sendall(frame(b"MGET",b"a",b"suffix"))
                assert reply(sock.makefile("rb"))==[b"published",None]
        checks.append({"mode":"write-sync-fault","passed":True,"published_before_failure":True,"pipeline_suffix_suppressed":True,"other_connection_frozen":True})
    a.output.parent.mkdir(parents=True,exist_ok=True);a.output.write_text(json.dumps(checks,indent=2)+"\n")
    print(json.dumps(checks))


if __name__=="__main__":main()

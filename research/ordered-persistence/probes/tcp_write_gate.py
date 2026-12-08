import os, time, subprocess, tempfile, pathlib, socket, select, signal, json
from peer import resp, read


def probe(mode):
    root = pathlib.Path(os.environ["DB_ROOT"])
    with tempfile.TemporaryDirectory(dir=root) as name:
        d = pathlib.Path(name)
        store = d / "state"
        store.mkdir()
        audit = d / "audit"
        audit.touch()
        gate = d / "gate"

        def serve():
            argv = [os.environ["NAZO_BIN"], "127.0.0.1:0", "8", str(store), mode]
            p = subprocess.Popen(
                argv,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=dict(
                    os.environ,
                    LD_PRELOAD=os.environ["HOOK"],
                    KIVI_AUDIT=str(audit),
                    KIVI_HOLD_OP="write",
                    KIVI_HOLD_FILE=str(gate),
                ),
            )
            addr = p.stdout.readline().decode().strip()
            if not addr:
                raise RuntimeError(p.stderr.read().decode())

            def connection():
                s = socket.create_connection(
                    ("127.0.0.1", int(addr.rsplit(":", 1)[1])), 2
                )
                s.settimeout(3)
                f = s.makefile("rb")
                s.sendall(resp(["PING"]))
                assert read(f) == b"PONG"
                return s, f

            return p, connection

        p, c = serve()
        try:
            sockets = [c() for _ in range(4)]
            (write, wf), (observer, of), (bar, bf), (ck, cf) = sockets
            write.sendall(resp(["SET", "x", "old"]))
            assert read(wf) == b"OK"
            gate.touch()
            write.sendall(resp(["SET", "x", "new"]))
            for _ in range(1000):
                if "hold(" in audit.read_text():
                    break
                time.sleep(0.002)
            else:
                raise AssertionError(audit.read_text())
            observer.sendall(resp(["GET", "x"]))
            pending = not bool(select.select([observer], [], [], 0.20)[0])
            seen = None if pending else read(of).decode()
            assert (seen == "new") == (mode == "write-published"), (mode, seen)
            bar.sendall(resp(["NZSYNC"]))
            ck.sendall(resp(["NZCHECKPOINT"]))
            assert not select.select([write, bar, ck], [], [], 0.15)[0]
            gate.unlink()
            assert read(wf) == b"OK" and read(bf) == b"OK" and read(cf) == b"OK"
            if pending:
                assert read(of) == b"new"
            p.kill()
            p.wait()
            for s, f in sockets:
                f.close()
                s.close()
            p, c = serve()
            s, f = c()
            s.sendall(resp(["GET", "x"]))
            assert read(f) == b"new"
            s.close()
            f.close()
            print(
                json.dumps(
                    dict(
                        mode=mode,
                        during_write=seen,
                        write_ack_held=True,
                        sync_held=True,
                        checkpoint_held=True,
                        success_acks=3,
                        after_reopen="new",
                    )
                ),
                flush=True,
            )
        finally:
            gate.unlink(missing_ok=True)
            p.kill()
            p.wait()


for mode in ("write-group", "write-published"):
    probe(mode)

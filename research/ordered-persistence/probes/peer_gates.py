from peer import BASE, BIN, resp, read
import pathlib, os, socket, select, time, tempfile, subprocess


def probe(mode, op):
    with tempfile.TemporaryDirectory(prefix="kivi-probe-", dir=BASE) as d:
        d = pathlib.Path(d)
        gate = d / "gate"
        trace = d / "audit"
        trace.write_text("")
        log = open(d / "out", "w")

        def boot():
            p = subprocess.Popen(
                [
                    BIN,
                    "--port",
                    "19457",
                    "--threads",
                    "2",
                    "--bind",
                    "127.0.0.1",
                    "--dir",
                    str(d),
                    "--aof",
                    "--appendfsync",
                    mode,
                    "--io-model",
                    "tokio",
                    "--update-check",
                    "no",
                ],
                stdout=log,
                stderr=log,
                env=dict(
                    os.environ,
                    LD_PRELOAD=os.environ["HOOK"],
                    KIVI_AUDIT=str(trace),
                    KIVI_HOLD_FILE=str(gate),
                    KIVI_HOLD_OP=op,
                ),
            )
            for _ in range(100):
                if p.poll() is not None:
                    raise ValueError((d / "out").read_text())
                try:
                    s = socket.create_connection(("127.0.0.1", 19457), 1)
                    break
                except OSError:
                    time.sleep(0.01)
            return p, s, s.makefile("rb")

        p, w, wf = boot()
        try:
            r = socket.create_connection(("127.0.0.1", 19457), 1)
            rf = r.makefile("rb")

            def do(s, f, *args):
                s.sendall(resp(args))
                return read(f)

            assert (
                do(w, wf, "SET", "key", "before") == b"OK"
                and do(r, rf, "GET", "key") == b"before"
            )
            gate.touch()
            w.sendall(resp(["SET", "key", "after"]))
            for _ in range(100):
                if "hold(" in trace.read_text():
                    break
                time.sleep(0.002)
            else:
                raise ValueError(trace.read_text())
            r.sendall(resp(["GET", "key"]))
            read_ready = bool(select.select([r], [], [], 0.2)[0])
            seen = read(rf) if read_ready else b"(no reply)"
            ack = bool(select.select([w], [], [], 0)[0])
            gate.unlink()
            assert read(wf) == b"OK"
            p.kill()
            p.wait()
            wf.close()
            w.close()
            rf.close()
            r.close()
            p, w, wf = boot()
            restored = do(w, wf, "GET", "key")
            assert restored == b"after"
            print(
                mode,
                op,
                "read_while_held",
                seen,
                "write_ack_while_held",
                ack,
                "SIGKILL_reopen",
                restored,
            )
        finally:
            gate.unlink(missing_ok=True)
            p.kill()
            p.wait()
            log.close()


for mode, op in [("always", "fdatasync"), ("everysec", "write")]:
    probe(mode, op)

from peer import BASE, BIN, resp, read
import pathlib, os, socket, select, time, tempfile, subprocess


def probe(mode, op):
    with tempfile.TemporaryDirectory(prefix="kivi-fault-", dir=BASE) as d:
        d = pathlib.Path(d)
        gate = d / "gate"
        failure = d / "failure"
        trace = d / "audit"
        trace.write_text("")
        log = open(d / "out", "w")

        def boot():
            p = subprocess.Popen(
                [
                    BIN,
                    "--port",
                    "19461",
                    "--threads",
                    "4",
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
                    KIVI_FAIL_FILE=str(failure),
                    KIVI_FAIL_OP=op,
                ),
            )
            for _ in range(100):
                if p.poll() is not None:
                    raise ValueError((d / "out").read_text())
                try:
                    s = socket.create_connection(("127.0.0.1", 19461), 1)
                    break
                except OSError:
                    time.sleep(0.01)
            return p, s, s.makefile("rb")

        p, w, wf = boot()
        try:
            r = socket.create_connection(("127.0.0.1", 19461), 1)
            rf = r.makefile("rb")

            def do(s, f, *args):
                s.sendall(resp(args))
                return read(f)

            assert (
                do(w, wf, "SET", "x", "before") == b"OK"
                and do(r, rf, "GET", "x") == b"before"
            )
            gate.touch()
            failure.touch()
            w.sendall(resp(["SET", "x", "after"]))
            for _ in range(100):
                if "hold(" in trace.read_text():
                    break
                time.sleep(0.002)
            else:
                raise ValueError(trace.read_text())
            r.sendall(resp(["GET", "x"]))
            rr = bool(select.select([r], [], [], 0.2)[0])
            seen = read(rf) if rr else b"(no reply)"
            ack = bool(select.select([w], [], [], 0)[0])
            gate.unlink()
            reply = b"(timed out)"
            if select.select([w], [], [], 6)[0]:
                reply = wf.readline()
            time.sleep(0.05)
            exitcode = p.poll()
            p.kill() if exitcode is None else None
            p.wait()
            failure.unlink()
            wf.close()
            rf.close()
            w.close()
            r.close()
            p, w, wf = boot()
            restored = do(w, wf, "GET", "x")
            print(
                mode,
                op,
                "visible",
                seen,
                "earlyACK",
                ack,
                "reply",
                repr(reply),
                "code",
                exitcode,
                "reopen",
                restored,
                "failures",
                trace.read_text().count("fail("),
            )
        finally:
            gate.unlink(missing_ok=True)
            p.kill()
            p.wait()
            log.close()


for m, o in [("always", "fdatasync"), ("everysec", "write")]:
    probe(m, o)

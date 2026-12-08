"""KiviDB 1.2.2 acknowledged expiry ordering across kill and restart; temporary ordinary disk."""

from peer import resp, read
import os, socket, subprocess, pathlib, tempfile, select, time, hashlib, json, io

root = pathlib.Path(os.environ["DB_ROOT"])
binary = os.environ["KIVI_BIN"]


def process(d, policy):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    start = time.perf_counter()
    p = subprocess.Popen(
        [
            binary,
            "--bind",
            "127.0.0.1",
            "--port",
            str(port),
            "--threads",
            "2",
            "--dir",
            str(d),
            "--aof",
            "--appendfsync",
            policy,
            "--aof-rewrite-percentage",
            "0",
            "--io-model",
            "tokio",
            "--update-check",
            "no",
        ],
        stderr=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
    )
    for _ in range(2000):
        assert p.poll() is None, "server exit"
        try:
            s = socket.create_connection(("127.0.0.1", port), 0.5)
        except OSError:
            time.sleep(0.002)
            continue
        s.settimeout(5)
        f = s.makefile("rb")
        s.sendall(resp(["PING"]))
        try:
            if read(f) == b"PONG":
                return p, s, f, round((time.perf_counter() - start) * 1000, 2)
        except AssertionError:
            pass
        s.close()
        f.close()
        time.sleep(0.005)
    p.kill()
    p.wait()
    raise TimeoutError()


def do(s, f, *cmd):
    s.sendall(resp(cmd))
    return read(f)


def kill(p, s, f):
    p.kill()
    p.wait()
    s.close()
    f.close()


def memory(p):
    ps = pathlib.Path("/proc", str(p.pid))
    status = dict(
        (l.split(":", 1)[0], l.split(":", 1)[1])
        for l in (ps / "status").read_text().splitlines()
        if ":" in l
    )
    roll = (ps / "smaps_rollup").read_text().splitlines()
    return dict(
        hwm_kib=int(status["VmHWM"].split()[0]),
        rss_kib=int(status["VmRSS"].split()[0]),
        pss_kib=int(next(z.split()[1] for z in roll if z.startswith("Pss:"))),
    )


def contract(mode):
    with tempfile.TemporaryDirectory(dir=root) as temp:
        d = pathlib.Path(temp)
        aof = d / "appendonly.aof"
        p, s, f, _ = process(d, mode)
        vals = {
            k: hashlib.shake_256(k.encode()).digest(524288)
            for k in ("persist", "extended", "untouched", "permanent")
        }
        records = []
        try:

            def mutation(want, *cmd):
                prev = aof.stat().st_size if aof.exists() else 0
                assert do(s, f, *cmd) == want
                after = aof.stat().st_size
                records.append((cmd[1], cmd[0], prev, after))

            mutation(b"OK", "SET", "untouched", vals["untouched"], "PX", 500)
            mutation(b"OK", "SET", "persist", vals["persist"], "PX", 500)
            assert 0 < do(s, f, "PTTL", "persist") <= 500
            mutation(1, "PERSIST", "persist")
            mutation(b"OK", "SET", "extended", vals["extended"], "PX", 500)
            assert 0 < do(s, f, "PTTL", "extended") <= 500
            mutation(1, "PEXPIRE", "extended", 60000)
            mutation(b"OK", "SET", "permanent", vals["permanent"])
            mutation(1, "EXPIRE", "permanent", 1)
            assert 0 < do(s, f, "PTTL", "permanent") <= 1000
            mutation(1, "PERSIST", "permanent")
            kill(p, s, f)
            raw = aof.read_bytes()
            out = []
            for key, verb, start, end in records:
                seq = io.BytesIO(raw[start:end])
                ops = []
                while seq.tell() < end - start:
                    rec = read(seq)
                    ops.append(
                        [
                            rec[0].decode(),
                            *[len(v) if len(v) > 100 else v.decode() for v in rec[1:]],
                        ]
                    )
                out.append(dict(key=key, issued=verb, bytes=end - start, frames=ops))
            time.sleep(1.12)
            p, s, f, ready = process(d, mode)
            before = memory(p)
            ttls = {}
            for key, val in vals.items():
                value = do(s, f, "GET", key)
                ttl = do(s, f, "PTTL", key)
                ttls[key] = ttl
                if key == "untouched":
                    assert value is None and ttl == -2
                else:
                    assert value == val
                    if key == "extended":
                        assert 1000 < ttl < 60000
                    else:
                        assert ttl == -1
            print(
                json.dumps(
                    dict(
                        mode=mode,
                        kind="order",
                        aof_bytes=len(raw),
                        reopen_ms=ready,
                        ttls=ttls,
                        startup=before,
                        commands=out,
                    )
                ),
                flush=True,
            )
        finally:
            if p.poll() is None:
                kill(p, s, f)


def footprint(mode, kind, n):
    with tempfile.TemporaryDirectory(dir=root) as td:
        d = pathlib.Path(td)
        p, s, f, _ = process(d, mode)
        try:
            vals = {
                f"m-{i:03d}": hashlib.shake_256(f"row-{i}".encode()).digest(524288)
                for i in range(n)
            }
            for k, v in vals.items():
                assert do(s, f, "SET", k, v, "PX", 3000) == b"OK"
                if kind == "persisted":
                    assert do(s, f, "PERSIST", k) == 1
            if n and kind == "expired":
                assert (
                    do(s, f, "PTTL", "m-000") > 0
                    and do(s, f, "PTTL", f"m-{n-1:03d}") > 0
                )
            kill(p, s, f)
            aof = d / "appendonly.aof"
            size = aof.stat().st_size if aof.exists() else 0
            if n:
                time.sleep(3.12)
            p, s, f, ready = process(d, mode)
            startup = memory(p)
            before = time.perf_counter()
            for k, v in vals.items():
                got = do(s, f, "GET", k)
                assert got == v if kind == "persisted" else got is None
            verified = time.perf_counter() - before
            time.sleep(0.15)
            print(
                json.dumps(
                    dict(
                        mode=mode,
                        kind=kind,
                        keys=n,
                        payload_bytes=n * 524288,
                        aof_bytes=size,
                        reopen_ms=ready,
                        verify_ms=round(verified * 1000, 2),
                        startup=startup,
                        settled=memory(p),
                    )
                ),
                flush=True,
            )
        finally:
            if p.poll() is None:
                kill(p, s, f)


if __name__ == "__main__":
    for m in ["always", "everysec"]:
        contract(m)
    for kind, n in [("empty", 0), ("expired", 64), ("persisted", 64)]:
        footprint("everysec", kind, n)

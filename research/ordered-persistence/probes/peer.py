from workload import COMMANDS, case
import socket, os, subprocess, signal, time, tempfile, pathlib, json, re, struct, sys, collections

BASE = pathlib.Path(os.environ["DB_ROOT"])
BIN = os.environ.get("KIVI_BIN")


def resp(cmd):
    args = [x if isinstance(x, bytes) else str(x).encode() for x in cmd]
    return b"*%d\r\n" % len(args) + b"".join(
        b"$%d\r\n" % len(x) + x + b"\r\n" for x in args
    )


def read(f):
    line = f.readline().rstrip(b"\r\n")
    assert line, line
    if line[:1] == b"$":
        n = int(line[1:])
        if n < 0:
            return None
        v = f.read(n)
        assert f.read(2) == b"\r\n"
        return v
    if line[:1] == b"*":
        return [read(f) for i in range(int(line[1:]))]
    if line[:1] == b":":
        return int(line[1:])
    assert line[:1] == b"+", line
    return line[1:]


def run(mode):
    with tempfile.TemporaryDirectory(prefix="kivi-trace-", dir=BASE) as name:
        d = pathlib.Path(name)
        trace = str(d / "trace")
        log = d / "log"
        with log.open("w") as out:
            exe = [
                BIN,
                "--port",
                "19457",
                "--threads",
                "2",
                "--bind",
                "127.0.0.1",
                "--dir",
                name,
                "--aof",
                "--appendfsync",
                mode,
                "--io-model",
                "tokio",
                "--update-check",
                "no",
            ]
            pathlib.Path(trace).write_text("")
            p = subprocess.Popen(
                exe,
                stdout=out,
                stderr=out,
                start_new_session=True,
                env=dict(os.environ, LD_PRELOAD=os.environ["HOOK"], KIVI_AUDIT=trace),
            )
            try:
                for i in range(120):
                    if p.poll() is not None:
                        raise Exception(log.read_text())
                    try:
                        s = socket.create_connection(("127.0.0.1", 19457), 1)
                        break
                    except OSError:
                        time.sleep(0.05)
                else:
                    raise Exception(log.read_text())
                s.settimeout(10)
                f = s.makefile("rb")

                def send(seq):
                    s.sendall(b"".join(map(resp, seq)))
                    return [read(f) for _ in seq]

                def action(cmd):
                    seeds, tx, expected = case(cmd)
                    if seeds:
                        assert all(x == b"OK" for x in send(seeds))
                    aof = d / "appendonly.aof"
                    before = aof.stat().st_size if aof.exists() else 0
                    lo = time.time()
                    replies = send(tx)
                    hi = time.time()
                    raw = aof.read_bytes()[before:] if aof.exists() else b""
                    assert replies == expected, cmd
                    time.sleep(0.004)
                    trace_rows = [
                        z
                        for z in pathlib.Path(trace).read_text().splitlines()
                        if "appendonly.aof>" in z
                        and (m := re.match(r"\s*\d+\s+(\d+\.\d+)", z))
                        and lo - 0.00001 <= float(m.group(1)) <= hi + 0.00001
                    ]
                    calls = collections.Counter(
                        re.search(r" (writev?|pwrite64|fdatasync|fsync)\(", z).group(1)
                        for z in trace_rows
                        if re.search(r" (writev?|pwrite64|fdatasync|fsync)\(", z)
                    )
                    return dict(
                        mode=mode,
                        command=cmd,
                        ms=round(1000 * (hi - lo), 2),
                        records=raw.count(b"\r\n*") + (raw[:1] == b"*"),
                        bytes=len(raw),
                        raw=repr(raw[:90]),
                        calls=dict(calls),
                    )

                info = send(
                    [
                        ("CONFIG", "GET", "appendfsync"),
                        ("CONFIG", "GET", "aof-ack-after-write"),
                    ]
                )
                print("config", info)
                for cmd in COMMANDS:
                    result = action(cmd)
                    print(json.dumps(result), flush=True)
            finally:
                os.killpg(p.pid, signal.SIGKILL) if p.poll() is None else None
                p.wait()


if __name__ == "__main__":
    for mode in ["always", "everysec"]:
        run(mode)

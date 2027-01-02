"""Own disposable server processes, readiness and storage choices for service tests."""
from contextlib import contextmanager
import os
from pathlib import Path
import socket
import subprocess
import tempfile
from threading import Timer
import time


PROFILE_MODULES = ("redisbloom", "redisearch", "rejson", "redistimeseries")
# Tests that kill the server after an ACK require a written or synchronized WAL prefix.
WAL_OPTIONS = {
    "write": ("--appendfsync", "no", "--ack-after-write", "yes"),
    "sync": ("--appendfsync", "always"),
}


def announced_port(proc, log_path, timeout=15):
    # A child can hang before writing a line, including after a partial address.
    expired = False

    def expire():
        nonlocal expired
        expired = True
        proc.kill()

    timer = Timer(timeout, expire)
    timer.start()
    try:
        line = proc.stdout.readline(256)
    finally:
        timer.cancel()
        timer.join()
    if expired:
        raise TimeoutError(f"server did not announce a port within {timeout}s: {log_path.read_text()}")
    if not line.endswith(b"\n"):
        raise RuntimeError(f"incomplete server address {line!r}: {log_path.read_text()}")
    return int(line.rsplit(b":", 1)[1])


@contextmanager
def running(command, directory, port=None, *, crash=False, env=None):
    log_path = directory / "server.log"
    with log_path.open("w+b") as log:
        # Only a server announcing its bound port has a reader for stdout.
        stdout = subprocess.PIPE if port is None else log
        proc = subprocess.Popen(command, cwd=directory, stdout=stdout, stderr=log, env=env)
        try:
            if port is None:
                port = announced_port(proc, log_path)
            for _ in range(400):
                if proc.poll() is not None:
                    raise RuntimeError(log_path.read_text())
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.1):
                        break
                except OSError:
                    time.sleep(.02)
            else:
                raise RuntimeError(f"server did not start on port {port}")
            yield port
        finally:
            if proc.poll() is None:
                if crash:
                    proc.kill()
                else:
                    proc.terminate()
            try:
                proc.wait(timeout=4)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            if proc.stdout is not None:
                proc.stdout.close()


def server(binary, directory, mode=None, extra_args=(), clients=32, *, port=0):
    command = [binary, f"127.0.0.1:{port}", str(clients)]
    if mode:
        command.extend([directory / "data", *WAL_OPTIONS[mode]])
    return running([*command, *extra_args], directory)


@contextmanager
def reference(args, profile, *, debug=False):
    with tempfile.TemporaryDirectory() as tmp, socket.socket() as reservation:
        directory = Path(tmp)
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
        reservation.close()
        cmd = [args.redis_server]
        if profile == "sentinel":
            conf = directory / "sentinel.conf"
            conf.touch()
            cmd.extend([conf, "--sentinel"])
        cmd += ["--bind", "127.0.0.1", "--port", str(port), "--save", "", "--logfile", str(directory / "server.log")]
        if debug:
            cmd.extend(["--enable-debug-command", "yes"])
        if profile == "cluster":
            # The cluster bus also only listens on loopback in this isolated instance.
            with socket.socket() as bus:
                bus.bind(("127.0.0.1", 0))
                bus_port = bus.getsockname()[1]
            cmd += ["--cluster-enabled", "yes", "--cluster-port", str(bus_port),
                    "--cluster-bus-port-protected-mode", "no"]
        if profile == "distribution":
            for name in PROFILE_MODULES:
                cmd.extend(["--loadmodule", args.modules / f"{name}.so"])
        # SORT ALPHA uses the reference process's collation. Pin byte ordering.
        with running(cmd, directory, port, env=dict(os.environ, LC_ALL="C")) as ready:
            yield ready


def settle_reference_index(connection, request, reply):
    """Wait for Redis's documented asynchronous initial/rebuild scan.

    FT.CREATE and FT.SYNUPDATE acknowledge before that scan finishes. Compare
    later data observations after FT.INFO says indexing=0, without changing
    either reply or imposing a delay on ordinary writes.
    """
    if str(request[0]).upper() not in ("FT.CREATE", "FT.SYNUPDATE") or reply != ["+", "OK"]:
        return None
    started = time.monotonic()
    last = None
    while time.monotonic() - started < 30:
        last = connection.request("FT.INFO", request[1])
        if last[0] == "%":
            fields = last[1]
        elif last[0] == "*":
            fields = list(zip(last[1][::2], last[1][1::2], strict=True))
        else:
            raise AssertionError(("FT.INFO after acknowledged index update", last))
        indexing = next((value for key, value in fields
                         if key in (["$", b"indexing".hex()], ["+", "indexing"])), None)
        if indexing == [":", "0"]:
            return {"condition": "reference FT.INFO indexing == 0",
                    "index": str(request[1]), "wait_seconds": time.monotonic() - started}
        time.sleep(.01)
    raise TimeoutError(("reference index scan did not complete", request[1], last))

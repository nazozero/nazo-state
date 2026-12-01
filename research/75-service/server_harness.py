"""Start a bounded research service or fixed Redis/Valkey on loopback."""
import contextlib
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def frame(*args):
    return f"*{len(args)}\r\n".encode() + b"".join(
        b"$" + str(len(a)).encode() + b"\r\n" + a + b"\r\n" for a in args
    )


@contextlib.contextmanager
def server(arm, binary, core, limit=128, directory=None, sync=False, env=None, log_path=None):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    addr = ("127.0.0.1", port)
    with tempfile.TemporaryDirectory(prefix="nazo75-service-") as tmp, (open(log_path, "w+b") if log_path else tempfile.TemporaryFile()) as log:
        root = Path(directory) if directory is not None else Path(tmp)
        if arm == "nazo":
            command = [binary, f"127.0.0.1:{port}", str(limit)]
            if sync:
                command.append(root)
        else:
            command = [
                binary, "--bind", addr[0], "--port", str(port), "--protected-mode", "yes",
                "--save", "", "--appendonly", "yes" if sync else "no", "--appendfsync", "always" if sync else "everysec",
                "--dir", root, "--maxmemory", "0", "--maxmemory-policy", "noeviction",
                "--io-threads", "1", "--daemonize", "no", "--maxclients", str(limit),
                "--client-output-buffer-limit", "normal 1mb 0 0",
                "--client-query-buffer-limit", "1048576", "--auto-aof-rewrite-percentage", "0",
            ]
        with subprocess.Popen(["taskset", "-c", str(core), *command], stdout=log, stderr=log, env=env) as process:
            try:
                deadline = time.monotonic() + 7
                while True:
                    try:
                        with socket.create_connection(addr, 0.25) as conn, conn.makefile("rb") as inp:
                            conn.sendall(frame(b"PING"))
                            if inp.readline() != b"+PONG\r\n":
                                raise OSError("startup PING")
                        break
                    except OSError:
                        if time.monotonic() > deadline or process.poll() is not None:
                            log.seek(0)
                            raise RuntimeError((arm, log.read().decode(errors="replace")[-3000:]))
                        time.sleep(0.01)
                yield addr, process
            finally:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(timeout=8)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()

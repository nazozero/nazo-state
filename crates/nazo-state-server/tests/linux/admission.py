#!/usr/bin/env python3
"""Run the historical Linux accept/epoll failure controls against a built server."""
import argparse
import contextlib
import errno
import os
from pathlib import Path
import selectors
import socket
import subprocess
import tempfile
import time


def frame(*args):
    return f"*{len(args)}\r\n".encode() + b"".join(
        f"${len(arg)}\r\n".encode() + arg + b"\r\n" for arg in args
    )


def request(sock, args, expected):
    sock.sendall(frame(*args))
    with sock.makefile("rb") as stream:
        assert stream.readline() == expected


@contextlib.contextmanager
def running(binary, env, *, cpu=None):
    command = [binary, "127.0.0.1:0", "2"]
    if cpu is not None:
        command = ["taskset", "-c", str(cpu), *command]
    with subprocess.Popen(command, stdout=subprocess.PIPE, env=env) as process:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(process.stdout, selectors.EVENT_READ)
                assert selector.select(5), "service startup timed out"
            host, port = process.stdout.readline().decode().strip().rsplit(":", 1)
            yield process, (host, int(port))
        finally:
            if process.poll() is None:
                process.kill()
            process.wait(timeout=5)


def check(binary, preload, operation, error, count=1, fatal=False):
    with tempfile.TemporaryDirectory() as tmp:
        arm = Path(tmp) / "arm"
        hits = Path(tmp) / "hits"
        env = dict(os.environ, LD_PRELOAD=str(preload), NAZO_TEST_ARM=str(arm), NAZO_TEST_HITS=str(hits))
        with running(binary, env) as (process, address), socket.create_connection(address, 3) as existing:
            request(existing, (b"PING",), b"+PONG\r\n")
            with socket.socket() as new:
                new.settimeout(3)
                if operation == "mod":
                    new.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1024)
                    new.connect(address)
                    request(new, (b"PING",), b"+PONG\r\n")
                    request(existing, (b"SET", b"large", b"x" * 524288), b"+OK\r\n")
                pending = arm.with_name("pending")
                pending.write_text(f"{operation} {error} {count}")
                pending.replace(arm)
                if operation == "mod":
                    new.sendall(frame(b"GET", b"large") * 32)
                else:
                    new.connect(address)
                until = time.monotonic() + 5
                while arm.exists() and process.poll() is None:
                    assert time.monotonic() < until, (operation, error, "fault did not fire")
                    if not fatal:
                        request(existing, (b"PING",), b"+PONG\r\n")
                    time.sleep(.005)
                if fatal:
                    assert process.wait(3) != 0
                else:
                    request(existing, (b"PING",), b"+PONG\r\n")
            if not fatal:
                # The listener can still be in its 50 ms admission backoff.
                until = time.monotonic() + 3
                while True:
                    try:
                        with socket.create_connection(address, 1) as replacement:
                            request(replacement, (b"PING",), b"+PONG\r\n")
                        break
                    except (OSError, AssertionError):
                        if time.monotonic() >= until:
                            raise
                        time.sleep(.025)
            assert hits.read_text().splitlines() == [f"{operation} {error}"] * count


def check_subscription_wake(binary, preload):
    with tempfile.TemporaryDirectory() as tmp:
        arm = Path(tmp) / "arm"
        hits = Path(tmp) / "hits"
        env = dict(os.environ, LD_PRELOAD=str(preload), NAZO_TEST_ARM=str(arm), NAZO_TEST_HITS=str(hits))
        # Admission now creates the wake socket on the first connection. Arm
        # before accepting it and keep both clients on the same reactor.
        arm.write_text(f"wake-add {errno.ENOSPC} 4")
        cpu = min(os.sched_getaffinity(0))
        with running(binary, env, cpu=cpu) as (_, address), socket.create_connection(address, 3) as sub, socket.create_connection(address, 3) as pub:
            sub.sendall(frame(b"SUBSCRIBE", b"chan"))
            with sub.makefile("rb") as reader:
                ack = b"*3\r\n$9\r\nsubscribe\r\n$4\r\nchan\r\n:1\r\n"
                assert reader.read(len(ack)) == ack
                until = time.monotonic() + 3
                while not hits.exists():
                    assert time.monotonic() < until, "wake descriptor registration fault did not fire"
                    time.sleep(.005)
                request(pub, (b"PUBLISH", b"chan", b"first"), b":1\r\n")
                push = frame(b"message", b"chan", b"first")
                assert reader.read(len(push)) == push
                while arm.exists():
                    assert time.monotonic() < until, "registration retry stalled"
                    request(pub, (b"PING",), b"+PONG\r\n")
                    time.sleep(.01)
                request(pub, (b"PUBLISH", b"chan", b"again"), b":1\r\n")
                push = frame(b"message", b"chan", b"again")
                assert reader.read(len(push)) == push
                assert hits.read_text().splitlines() == [f"wake-add {errno.ENOSPC}"] * 4


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    binary = parser.parse_args().binary.resolve(strict=True)
    cases = [("accept", code) for code in (
        errno.ECONNABORTED, errno.ENETDOWN, errno.EPROTO, errno.ENOPROTOOPT,
        errno.EHOSTDOWN, errno.ENONET, errno.EHOSTUNREACH, errno.EOPNOTSUPP, errno.ENETUNREACH,
        errno.EMFILE, errno.ENFILE, errno.ENOBUFS, errno.ENOMEM,
        errno.ETIMEDOUT, errno.ECONNRESET, errno.EPERM, errno.ENOSR, errno.ESOCKTNOSUPPORT,
        errno.EPROTONOSUPPORT,
    )]
    cases.extend([("add", errno.ENOSPC), ("add", errno.ENOMEM), ("add", errno.ENOSPC, 4),
                  ("add", errno.ENOMEM, 4), ("mod", errno.ENOMEM),
                  ("accept", errno.EBADF, 1, True), ("add", errno.EINVAL, 1, True)])
    with tempfile.TemporaryDirectory() as tmp:
        preload = Path(tmp) / "admission.so"
        source = Path(__file__).with_name("admission_probe.c")
        subprocess.run(["cc", "-shared", "-fPIC", "-O2", source, "-ldl", "-o", preload], check=True)
        for case in cases:
            check(binary, preload, *case)
        check_subscription_wake(binary, preload)
    print(f"passed {len(cases) + 1} Linux admission controls")


if __name__ == "__main__":
    main()

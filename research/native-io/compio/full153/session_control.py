"""Qualification of broker notifications racing with partial reads and backpressured pushes."""
from pathlib import Path
import socket
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
import run


CHANNEL = b"c\0q"


def subscribe(s):
    s.sendall(run.frame(b"SELECT", b"173") + run.frame(b"SUBSCRIBE", CHANNEL))
    run.expect(s, b"+OK\r\n*3\r\n$9\r\nsubscribe\r\n$3\r\n" + CHANNEL + b"\r\n:1\r\n")


def checks(binary, name):
    with run.launch(binary, name, limit=4) as (port, _), run.connect(port) as publisher:
        with run.connect(port) as sub:
            subscribe(sub)
            un = run.frame(b"UNSUBSCRIBE", CHANNEL)
            # Keep the decoder incomplete while the broker is the only source of a response.
            sub.sendall(run.frame(b"PING") + un[:-2])
            run.expect(sub, b"*2\r\n$4\r\npong\r\n$0\r\n\r\n")
            publisher.sendall(run.frame(b"PUBLISH", CHANNEL, b"\xff\x00"))
            run.expect(publisher, b":1\r\n")
            run.expect(sub, b"*3\r\n$7\r\nmessage\r\n$3\r\n" + CHANNEL + b"\r\n$2\r\n\xff\x00\r\n")
            sub.sendall(un[-2:] + run.frame(b"PING"))
            sub.shutdown(socket.SHUT_WR)
            run.expect(sub, b"*3\r\n$11\r\nunsubscribe\r\n$3\r\n" + CHANNEL + b"\r\n:0\r\n+PONG\r\n")
            assert sub.recv(1) == b""
        with socket.socket() as slow, run.connect(port) as observer, publisher.makefile("rb") as replies:
            slow.settimeout(8)
            slow.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
            slow.connect(("127.0.0.1", port))
            subscribe(slow)
            # Drive the production 64 MiB subscription inbox to its real byte cap.
            payload = run.frame(b"PUBLISH", CHANNEL, b"x" * (1024 * 1024))
            accepted = 0
            for i in range(100):
                publisher.sendall(payload)
                line = replies.readline(8)
                if line == b":0\r\n":
                    break
                assert line == b":1\r\n", line
                accepted += 1
                if i % 8 == 0:
                    observer.sendall(run.frame(b"PING"))
                    run.expect(observer, b"+PONG\r\n")
            else:
                raise AssertionError("slow subscriber exceeded its documented inbox budget")
            assert accepted > 0
            observer.sendall(run.frame(b"PING"))
            run.expect(observer, b"+PONG\r\n")
            publisher.sendall(run.frame(b"PUBLISH", CHANNEL, b"after overflow"))
            assert replies.readline(8) == b":0\r\n"
    run.record(version=name, partial_frame_push_fin=True, slow_inbox_overflow=True,
               independent_peer_progress=True, accepted_before_overflow=accepted)


if __name__ == "__main__":
    checks(Path(sys.argv[1]).resolve(), sys.argv[2])

"""Binary-safe RESP observations. Preserve distinct nulls, errors and aggregate types."""
from contextlib import contextmanager
from contextvars import ContextVar
from copy import deepcopy
import socket


_observations = ContextVar("redis_compat_observations", default=None)


@contextmanager
def recording():
    """Capture actual requests without changing a scenario's comparison rules.

    A connection retains the recorder when created, including requests later
    made by a blocking-read thread. Replies are copied before a scenario maps
    nondeterministic IDs or validates elapsed times.
    """
    rows = []
    token = _observations.set(rows)
    try:
        yield rows
    finally:
        _observations.reset(token)


UNORDERED_CASES = (
    'collection sort unordered set output',
    'set member expiry unordered output',
    'administration unordered names',
)


def successful_reply(reply):
    """Coverage requires a completed command, excluding simple and blob errors."""
    return (reply is not None and reply[0] not in ("-", "!", "transport-error", "mode-unavailable")
            and reply != ["+", "QUEUED"])


def compare(case, expected, actual):
    from hybrid_cases import compare as compare_hybrid
    hybrid = compare_hybrid(case, expected, actual)
    if hybrid is not None:
        return hybrid
    if case in UNORDERED_CASES:
        # SORT BY a constant preserves the set's unspecified iteration order.
        # Keep both raw replies in the evidence and compare the complete multiset.
        equal = (expected[0] == actual[0] and expected[0] in ('*', '~') and isinstance(expected[1], list)
                 and isinstance(actual[1], list)
                 and sorted(expected[1], key=repr) == sorted(actual[1], key=repr))
        return equal, "unordered multiset"
    return expected == actual, "exact RESP type and value"


def frame(args, request_hex=None):
    """Encode a RESP command, optionally capturing the exact argument bytes sent."""
    body = [b"*%d\r\n" % len(args)]
    for arg in args:
        value = arg if isinstance(arg, bytes) else str(arg).encode()
        body.extend((b"$%d\r\n" % len(value), value, b"\r\n"))
        if request_hex is not None:
            request_hex.append(value.hex())
    return b"".join(body)


class Connection:
    def __init__(self, port, protocol=2):
        self.observations = _observations.get()
        self.port = port
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=4)
        self.reader = self.sock.makefile("rb")
        if protocol == 3:
            tag, _ = self.request("HELLO", "3")
            if tag != "%":
                self.close()
                raise ValueError("HELLO 3 did not return a map")

    def close(self):
        self.reader.close()
        self.sock.close()

    def request(self, *args):
        request_hex = [] if self.observations is not None else None
        self.sock.sendall(frame(args, request_hex))
        try:
            reply = self.read()
        except (OSError, EOFError, ValueError) as error:
            if self.observations is not None:
                self.observations.append({"port": self.port, "request_hex": request_hex,
                                          "transport_error": type(error).__name__})
            raise
        if self.observations is not None:
            self.observations.append({"port": self.port, "request_hex": request_hex,
                                      "response": deepcopy(reply)})
        return reply

    def read(self):
        line = self.reader.readline()
        if not line.endswith(b"\r\n"):
            raise EOFError("truncated RESP line")
        tag, data = chr(line[0]), line[1:-2]
        if tag in "$!=":
            n = int(data)
            if n == -1:
                return [tag, None]
            if n < 0:
                raise ValueError("invalid bulk length")
            bulk = self.reader.read(n)
            if len(bulk) != n or self.reader.read(2) != b"\r\n":
                raise EOFError("truncated RESP bulk")
            return [tag, bulk.hex()]
        if tag in "*~>%|":
            n = int(data)
            if n == -1:
                return [tag, None]
            if n < 0:
                raise ValueError("invalid aggregate length")
            if tag in "%|":
                return [tag, sorted([[self.read(), self.read()] for _ in range(n)], key=repr)]
            values = [self.read() for _ in range(n)]
            return [tag, sorted(values, key=repr) if tag == "~" else values]
        if tag not in "+-:,(_#":
            raise ValueError(f"unexpected RESP marker {tag!r}")
        return [tag, data.decode("utf8", errors="surrogateescape")]

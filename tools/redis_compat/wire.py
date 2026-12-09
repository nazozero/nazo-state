"""Binary-safe RESP observations. Preserve distinct nulls, errors and aggregate types."""
import socket


class Connection:
    def __init__(self, port, protocol=2):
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
        args = [v if isinstance(v, bytes) else str(v).encode() for v in args]
        body = [b"*%d\r\n" % len(args)]
        for arg in args:
            body.extend((b"$%d\r\n" % len(arg), arg, b"\r\n"))
        self.sock.sendall(b"".join(body))
        return self.read()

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
        return [tag, data.decode("utf8", errors="backslashreplace")]

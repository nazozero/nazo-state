"""Exercise output handling for the disposable reference servers."""
from pathlib import Path
import sys
import tempfile
import unittest

from servers import running
from topology import free_port


class ServerOutput(unittest.TestCase):
    def test_known_port_startup_can_write_more_than_a_pipe(self):
        port = free_port()
        child = """
import socket, sys
sys.stdout.buffer.write(b"x" * (2 << 20))
sys.stdout.flush()
with socket.create_server(("127.0.0.1", int(sys.argv[1]))) as listener:
    listener.accept()[0].close()
"""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with running([sys.executable, "-c", child, str(port)], root, port):
                self.assertEqual((root / "server.log").stat().st_size, 2 << 20)


if __name__ == "__main__":
    unittest.main()

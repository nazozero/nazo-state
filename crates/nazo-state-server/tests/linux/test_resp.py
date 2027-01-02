"""Offline checks for the raw socket fixtures."""
from io import BytesIO
import subprocess
import sys
import unittest

from resp import address, frame, reply


class RespTests(unittest.TestCase):
    def test_nested_binary_replies_preserve_null_and_empty(self):
        self.assertEqual(reply(BytesIO(frame(b"\r\n\0", b""))), [b"\r\n\0", b""])
        self.assertEqual(reply(BytesIO(b"*4\r\n$-1\r\n*-1\r\n*0\r\n$0\r\n\r\n")), [None, None, [], b""])

    def test_invalid_lengths_and_truncated_payloads_fail(self):
        for value in (b"", b"+OK\n", b"$5\r\nabc\r\n", b"$1\r\naXY", b"*1\r\n", b"$-2\r\n", b"*-3\r\n"):
            with self.subTest(value=value), self.assertRaises((EOFError, ValueError)):
                reply(BytesIO(value))

    def test_startup_timeout_includes_a_partial_address(self):
        code = "import time; print('127.0.0.1:', end='', flush=True); time.sleep(10)"
        with subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE) as process:
            try:
                with self.assertRaises(TimeoutError):
                    address(process, timeout=.15)
            finally:
                process.kill()

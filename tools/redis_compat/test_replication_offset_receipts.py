"""Keep the original ACK failure and successful observation contract."""
from contextlib import contextmanager, redirect_stdout
import io
import json
from pathlib import Path
import socket
import tempfile
import threading
import unittest
from unittest.mock import patch

import replication_offsets as offsets


class OffsetReceipts(unittest.TestCase):
    def test_snapshot_keepalives_do_not_advance_replication_offset(self):
        for keepalives in (b'', b'\n', b'\n\r\n\n'):
            with self.subTest(keepalives=keepalives), socket.socket() as listener:
                listener.bind(('127.0.0.1', 0))
                listener.listen(1)
                listener.settimeout(4)
                failures, peers = [], []
                stream = offsets.frame(('PING',))

                def primary():
                    try:
                        with listener.accept()[0] as peer:
                            peers.append(peer)
                            peer.settimeout(4)
                            with peer.makefile('rb') as reader:
                                incoming = offsets.Connection.__new__(offsets.Connection)
                                incoming.reader = reader
                                for _ in range(2):
                                    request = incoming.read()
                                    self.assertEqual(request[1][0], ['$', b'REPLCONF'.hex()])
                                    peer.sendall(b'+OK\r\n')
                                self.assertEqual(incoming.read()[1][0], ['$', b'PSYNC'.hex()])
                                peer.sendall(b'\n+FULLRESYNC ' + b'a' * 40 + b' 41\r\n'
                                             + keepalives + b'$5\r\nREDIS' + stream)
                                ack = incoming.read()
                                self.assertEqual(ack[1], [['$', word.hex()]
                                                         for word in (b'REPLCONF', b'ACK', b'41')])
                    except BaseException as error:
                        failures.append(error)

                worker = threading.Thread(target=primary)
                worker.start()
                replica = None
                try:
                    replica = offsets.Replica(listener.getsockname()[1])
                    self.assertEqual(replica.offset, 41)
                    self.assertEqual(replica.consume(41 + len(stream)), [[b'PING']])
                    self.assertEqual(replica.frames, [[b'PING'.hex()]])
                finally:
                    if replica is not None:
                        replica.close()
                    worker.join(timeout=4)
                    if worker.is_alive():
                        for peer in peers:
                            try:
                                peer.shutdown(socket.SHUT_RDWR)
                            except OSError:
                                pass
                        worker.join(timeout=4)
                self.assertFalse(worker.is_alive())
                self.assertFalse(failures)

    def test_real_resp_handshake_failure_flushes_scope_stage_and_original_traceback(self):
        with tempfile.TemporaryDirectory() as directory, socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            listener.listen(1)
            listener.settimeout(4)
            requests = []
            failures = []

            def wrong_protocol():
                try:
                    with listener.accept()[0] as peer:
                        peer.settimeout(4)
                        requests.append(peer.recv(1024))
                        peer.sendall(b'+not-a-RESP3-map\r\n')
                except BaseException as error:
                    failures.append(error)

            worker = threading.Thread(target=wrong_protocol)
            worker.start()
            path = Path(directory) / 'events.jsonl'
            scope = dict(mode='sync-group', protocol=3)
            try:
                with path.open('w') as events:
                    with self.assertRaisesRegex(ValueError, 'HELLO 3 did not return a map') as raised:
                        offsets.observed_exercise(listener.getsockname()[1], 3, False, scope, events)
                    # Observe the flushed artifact while its writer is still open.
                    records = [json.loads(line) for line in path.read_text().splitlines()]
            finally:
                worker.join(timeout=4)
            self.assertFalse(worker.is_alive())
            self.assertFalse(failures)
            self.assertIn(b'HELLO', requests[0])
            failure = records[-1]
            self.assertEqual(failure['scope'], scope)
            self.assertEqual(failure['implementation'], 'candidate')
            self.assertEqual(failure['stage'], 'control connection')
            self.assertEqual(failure['event'], 'exception')
            self.assertEqual(failure['exception_type'], type(raised.exception).__name__)
            self.assertEqual(failure['message'], str(raised.exception))
            self.assertIn('wire.py', failure['traceback'])
            self.assertIn('ValueError: HELLO 3 did not return a map', failure['traceback'])
            self.assertNotIn('complete', [record['event'] for record in records])

    def test_failure_reporting_cannot_replace_the_original_exception(self):
        original = RuntimeError('original ACK failure')

        class Unavailable(io.StringIO):
            def write(self, text):
                if '"event": "exception"' in text:
                    raise OSError('artifact destination unavailable')
                return super().write(text)

        def fail(port, protocol, reference, stage):
            stage('warmup acknowledgement')
            raise original

        with patch.object(offsets, 'exercise', side_effect=fail):
            with self.assertRaises(RuntimeError) as raised:
                offsets.observed_exercise(0, 2, True, dict(mode='memory', protocol=2), Unavailable())
        self.assertIs(raised.exception, original)

    def test_success_keeps_the_original_json_shape_order_and_exit_status(self):
        calls = []
        observations = [('acknowledged prefix', [':', '1'])]
        frames = [['50494e47']]

        @contextmanager
        def reference(args, profile):
            self.assertEqual(profile, 'bare')
            yield 101

        @contextmanager
        def server(binary, directory, mode):
            calls.append(('mode', mode))
            yield 202

        def exercise(port, protocol, configure_reference, stage):
            calls.append(('exercise', port, protocol, configure_reference))
            stage('verified fixture')
            return observations, frames

        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / 'observations.jsonl'
            events = Path(directory) / 'events.jsonl'
            argv = ['replication_offsets.py', '--redis-server', 'reference', '--nazo-server', 'candidate',
                    '--output', str(output), '--events', str(events)]
            stdout = io.StringIO()
            with patch('sys.argv', argv), patch.object(offsets, 'reference', reference), \
                    patch.object(offsets, 'server', server), patch.object(offsets, 'exercise', exercise), \
                    redirect_stdout(stdout):
                with self.assertRaises(SystemExit) as raised:
                    offsets.main()
            self.assertEqual(raised.exception.code, 0)
            expected = []
            for mode in ('memory', 'sync-group'):
                for protocol in (2, 3):
                    expected.append(json.dumps(dict(scope=dict(mode=mode, protocol=protocol),
                                                    reference=observations, candidate=observations,
                                                    reference_stream=frames, candidate_stream=frames)) + '\n')
            self.assertEqual(output.read_text(), ''.join(expected))
            self.assertEqual(json.loads(stdout.getvalue()), dict(checks=4, differences=0))
            self.assertEqual(calls, [
                ('mode', None), ('exercise', 101, 2, True), ('exercise', 202, 2, False),
                ('exercise', 101, 3, True), ('exercise', 202, 3, False),
                ('mode', 'sync-group'), ('exercise', 101, 2, True), ('exercise', 202, 2, False),
                ('exercise', 101, 3, True), ('exercise', 202, 3, False),
            ])
            records = [json.loads(line) for line in events.read_text().splitlines()]
            self.assertEqual(sum(row['event'] == 'complete' for row in records), 8)
            self.assertFalse(any(row['event'] == 'exception' for row in records))


if __name__ == '__main__':
    unittest.main()

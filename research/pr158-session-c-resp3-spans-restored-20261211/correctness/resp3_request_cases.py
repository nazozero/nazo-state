#!/usr/bin/env python3
"""Finite owned-loopback RESP2/RESP3 request, atomicity and ACK/reopen fixture.

This is a newly reconstructed correctness preparation, not a benchmark. The
inherited framing Wire helper remains unchanged. No existing service is used.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import hashlib
import json
import math
import os
from pathlib import Path
import signal
import sys
import traceback
from types import SimpleNamespace

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent/'runtime'))
import request_shapes
import framing_wire_cases as inherited

SHAPES = request_shapes.SHAPES
MODES, PROTOCOLS = ('memory', 'write', 'sync'), (2, 3)
EXPECTED_CASES, EXPECTED_POSITIVE, EXPECTED_NEGATIVE = 72, 60, 12
EXPECTED_COMMANDS, EXPECTED_EXCHANGES, EXPECTED_REOPENS = 386, 204, 4
ERRORS = {
    'attribute': b'-ERR Protocol error: expected multibulk command\r\n',
    'combo': b'-ERR Protocol error: expected multibulk command\r\n',
    'streamed': b'-ERR Protocol error: invalid frame length\r\n',
    'chunked': b'-ERR Protocol error: invalid frame length\r\n',
}


def plan():
    return dict(schema='session-c-resp3-request-correctness-restored-v1',
                preparation='newly reconstructed; old unpublished oracle byte identity not claimed',
                modes=list(MODES), protocols=list(PROTOCOLS), request_shapes=list(SHAPES),
                expected_cases=EXPECTED_CASES, positive_cases=EXPECTED_POSITIVE,
                negative_protocol_cases=EXPECTED_NEGATIVE, expected_commands=EXPECTED_COMMANDS,
                expected_exchanges=EXPECTED_EXCHANGES, durable_reopens=EXPECTED_REOPENS,
                command_count_scope='attempted/sent commands, including a rejected request and its unexecuted pipeline successor',
                legal_negotiation='RESP2 ordinary succeeds; four extended forms reject and close; RESP3 all five forms succeed',
                fragment_scope='multiple explicit client writes; TCP receive segmentation is not presumed',
                durability='after fully checked replies, close client and SIGKILL the owned server; reopen exact Write/Sync store',
                transport_limit='EOF is the frozen expected closure. RST or other transport failures are retained without retry and require raw-evidence review.',
                performance_claim=False)


def command(shape, *args):
    return request_shapes.encode(tuple(arg if isinstance(arg, bytes) else str(arg).encode('ascii') for arg in args), shape)


def state(mode, protocol, shape):
    prefix = f'restored/{mode}/resp{protocol}/{shape}/'.encode() + b'\x00\xff\r\n'
    keys = [prefix + name for name in (b'binary', b'empty', b'missing')]
    initial = bytes((index*31+17) % 256 for index in range(32))
    changed = bytes((index*47+29) % 256 for index in range(32))
    return keys, initial, changed


def guards(mode, shape):
    prefix = f'restored/{mode}/resp2/reject/{shape}/'.encode()
    return prefix + b'protected', prefix + b'must-stay-missing'


class Report(inherited.Report):
    def __init__(self, root, binary, budget):
        super().__init__(root, binary, budget)
        self.data.update(plan=plan(), script_sha256=inherited.digest(Path(__file__)),
                         inherited_wire_sha256=inherited.digest(Path(inherited.__file__)),
                         request_encoder_sha256=inherited.digest(HERE.parent/'runtime/request_shapes.py'),
                         durable_reopens=0, attempted_commands_including_rejected=True)

    def save(self):
        self.data['counts'] = {status: sum(row['status'] == status for row in self.data['cases'])
                               for status in ('passed', 'failed', 'running')}
        self.data['counts']['expected'] = EXPECTED_CASES
        self.data['expectation_counts'] = {kind: sum(row['expectation'] == kind for row in self.data['cases'])
                                          for kind in ('positive', 'negative_protocol')}
        temporary = self.root/'report.json.tmp'
        temporary.write_text(json.dumps(self.data, indent=2, ensure_ascii=False)+'\n')
        temporary.replace(self.root/'report.json')

    @contextmanager
    def case(self, name, expectation='positive'):
        self.budget.remaining()
        row = dict(name=name, expectation=expectation, status='running',
                   started_at=inherited.now(), assertions=0)
        self.data['cases'].append(row)
        self.current = row
        self.save()
        try:
            yield
        except BaseException as error:
            row.update(status='failed', error_type=type(error).__name__, error=str(error),
                       traceback=traceback.format_exc())
            raise
        else:
            row['status'] = 'passed'
        finally:
            row['finished_at'] = inherited.now()
            self.event('case_end', status=row['status'])
            self.save()
            self.current = None


class OwnedServer(inherited.Server):
    def __init__(self, binary, mode, root, report, store=None):
        self.root, self.report = root, report
        self.process = self.stdout = self.stderr = self.port = None
        self.command = [str(binary), '127.0.0.1:0', '2']
        self.store = store or root/'store'
        if mode != 'memory':
            if store is None:
                self.store.mkdir()
            elif not self.store.is_dir():
                raise ValueError('reopen store does not exist')
            self.command += [str(self.store), mode]
        report.owners.append(self)

    def kill_after_ack(self):
        self.report.budget.remaining()
        self.report.check('only the owned running server is killed after observed ACKs',
                          self.process is not None and self.process.poll() is None)
        pid = self.process.pid
        self.report.event('ack_boundary_before_owned_sigkill', pid=pid, store=str(self.store))
        self.process.kill()
        code = self.process.wait(timeout=self.report.budget.remaining(3.0))
        self.report.check('owned SIGKILL completed before reopen', code == -signal.SIGKILL, returncode=code)
        self.report.event('owned_sigkill_after_ack', pid=pid, returncode=code)


class ExtendedWire(inherited.Wire):
    def __init__(self, server, report, name='primary'):
        root = server.root/name
        root.mkdir()
        super().__init__(SimpleNamespace(root=root, port=server.port), report)

    def fragment_exchange(self, label, request, wanted, command_count=1):
        tx_offset, rx_offset = self.tx.tell(), self.rx.tell()
        self.tx.write(request)
        self.tx.flush()
        pieces = [request[start:start+11] for start in range(0, len(request), 11)]
        self.report.event('fragmented_send_attempt', bytes=len(request), commands=command_count,
                          pieces=[len(piece) for piece in pieces])
        for piece in pieces:
            self.sock.settimeout(self.report.budget.remaining())
            self.sock.sendall(piece)
        self.report.data['commands'] += command_count
        expected_offset = self.expected.tell()
        self.expected.write(wanted)
        self.expected.flush()
        actual = self.exact(len(wanted))
        self.receipt(label=label, tx_offset=tx_offset, tx_bytes=len(request), rx_offset=rx_offset,
                     rx_bytes=len(actual), expected_offset=expected_offset, expected_bytes=len(wanted),
                     fixed_expected=True, equal=actual == wanted, client_write_sizes=[len(piece) for piece in pieces],
                     expected_sha256=hashlib.sha256(wanted).hexdigest(), actual_sha256=hashlib.sha256(actual).hexdigest())
        self.report.check(label, actual == wanted, bytes=len(actual))

    def require_eof(self, label):
        self.sock.settimeout(self.report.budget.remaining())
        remainder = self.sock.recv(1)
        if remainder:
            self.rx.write(remainder)
            self.rx.flush()
        self.report.event('protocol_close_observation', received_hex=remainder.hex(), eof=remainder == b'')
        self.report.check(label, remainder == b'')


def verify_positive_state(wire, mode, protocol, shape):
    keys, _, changed = state(mode, protocol, shape)
    wire.exchange('final values and a following PING remain exact',
                  command(shape, 'MGET', *keys) + command(shape, 'PING'),
                  inherited.array_reply([changed, b'', None], protocol) + b'+PONG\r\n', 2)


def verify_rejected_state(wire, mode, shape):
    key, tail = guards(mode, shape)
    wire.exchange('rejected request and queued successor have no mutations',
                  command('ordinary', 'MGET', key, tail) + command('ordinary', 'PING'),
                  inherited.array_reply([b'protected', None], 2) + b'+PONG\r\n', 2)


def cell(binary, mode, protocol, root, report):
    root.mkdir()
    prefix = f'{mode}-resp{protocol}'
    server = OwnedServer(binary, mode, root, report)
    wire = reopened = reopened_wire = None
    shapes = ('ordinary',) if protocol == 2 else SHAPES
    try:
        for shape in shapes:
            keys, initial, changed = state(mode, protocol, shape)
            with report.case(f'{prefix}/{shape}/normal'):
                if wire is None:
                    server.start()
                    wire = ExtendedWire(server, report)
                    wire.hello(protocol)
                wire.exchange('binary and empty values are acknowledged',
                              command(shape, 'SET', keys[0], initial) + command(shape, 'SET', keys[1], b''),
                              b'+OK\r\n'*2, 2)
                indexes = [index % 3 for index in range(512)]
                values = [initial, b'', None]
                wire.exchange('wide ordered MGET and subsequent PING',
                              command(shape, 'MGET', *(keys[index] for index in indexes)) + command(shape, 'PING'),
                              inherited.array_reply([values[index] for index in indexes], protocol) + b'+PONG\r\n', 2)
            with report.case(f'{prefix}/{shape}/fragmented_pipeline'):
                wire.fragment_exchange('fragmented client writes preserve changing SET/MGET/PING order',
                    command(shape, 'SET', keys[0], changed) + command(shape, 'MGET', *keys) + command(shape, 'PING'),
                    b'+OK\r\n' + inherited.array_reply([changed, b'', None], protocol) + b'+PONG\r\n', 3)
            with report.case(f'{prefix}/{shape}/syntax_error_atomicity'):
                wire.exchange('incompatible NX/XX has no mutation and the next pipelined GET succeeds',
                    command(shape, 'SET', keys[0], b'must-not-apply', 'NX', 'XX') + command(shape, 'GET', keys[0]),
                    b'-ERR syntax error\r\n' + inherited.bulk(changed), 2)
                verify_positive_state(wire, mode, protocol, shape)
        if protocol == 2:
            for shape in SHAPES[1:]:
                with report.case(f'{prefix}/{shape}/protocol_rejection', expectation='negative_protocol'):
                    key, tail = guards(mode, shape)
                    wire.exchange('initialize a protected value before the rejected connection',
                                  command('ordinary', 'SET', key, b'protected'), b'+OK\r\n')
                    rejected = ExtendedWire(server, report, name='rejected-'+shape)
                    try:
                        rejected.hello(2)
                        rejected.exchange('RESP2 rejects the RESP3 request before either queued write executes',
                            command(shape, 'SET', key, b'must-not-apply') + command('ordinary', 'SET', tail, b'must-stay-missing'),
                            ERRORS[shape], 2)
                        rejected.require_eof('protocol rejection closes without a successor response')
                    finally:
                        rejected.close()
                    verify_rejected_state(wire, mode, shape)
        with report.case(prefix+'/final_state'):
            for shape in shapes:
                verify_positive_state(wire, mode, protocol, shape)
            if protocol == 2:
                for shape in SHAPES[1:]:
                    verify_rejected_state(wire, mode, shape)
            if mode == 'memory':
                wire.finish()
            else:
                wire.close()
                wire = None
                server.kill_after_ack()
                server.close()
                reopened_root = root/'reopened'
                reopened_root.mkdir()
                reopened = OwnedServer(binary, mode, reopened_root, report, store=server.store)
                reopened.start()
                reopened_wire = ExtendedWire(reopened, report)
                reopened_wire.hello(protocol)
                for shape in shapes:
                    verify_positive_state(reopened_wire, mode, protocol, shape)
                if protocol == 2:
                    for shape in SHAPES[1:]:
                        verify_rejected_state(reopened_wire, mode, shape)
                reopened_wire.finish()
                report.data['durable_reopens'] += 1
    finally:
        if wire is not None:
            wire.close()
        if reopened_wire is not None:
            reopened_wire.close()
        if reopened is not None:
            reopened.close()
        server.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--timeout-seconds', type=float, default=180.0)
    parser.add_argument('--plan-only', action='store_true')
    args = parser.parse_args()
    if args.plan_only:
        print(json.dumps(plan(), indent=2))
        return 0
    if args.binary is None or args.output is None:
        parser.error('--binary and --output are required for execution')
    binary, output = args.binary.resolve(), args.output.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error('--binary must be an existing executable')
    if not math.isfinite(args.timeout_seconds) or args.timeout_seconds <= 0:
        parser.error('--timeout-seconds must be finite and positive')
    output.mkdir(parents=True, exist_ok=False)
    budget = inherited.Budget(args.timeout_seconds)
    report = Report(output, binary, budget)
    report.data['timeout_seconds'] = args.timeout_seconds
    report.save()

    def interrupted(number, _frame):
        budget.interrupted = f'received {signal.Signals(number).name}'

    handlers = {number: signal.signal(number, interrupted) for number in (signal.SIGTERM, signal.SIGINT)}
    try:
        for mode in MODES:
            for protocol in PROTOCOLS:
                cell(binary, mode, protocol, output/f'{mode}-resp{protocol}', report)
        report.check('all 72 declared cases executed', len(report.data['cases']) == EXPECTED_CASES)
        report.check('60 positive and 12 protocol-negative cases executed',
                     report.data['expectation_counts'] == dict(positive=EXPECTED_POSITIVE, negative_protocol=EXPECTED_NEGATIVE))
        report.check('all attempted commands accounted', report.data['commands'] == EXPECTED_COMMANDS)
        report.check('all exchanges accounted', report.data['exchanges'] == EXPECTED_EXCHANGES)
        report.check('all four durable reopens completed', report.data['durable_reopens'] == EXPECTED_REOPENS)
        report.data['complete'] = True
    except BaseException as error:
        report.data['aborted'] = dict(at=inherited.now(), error_type=type(error).__name__, reason=str(error),
                                      traceback=traceback.format_exc(), automatic_product_regression_attribution=False)
        report.event('suite_stopped', error_type=type(error).__name__, reason=str(error))
    finally:
        for owner in report.owners:
            try:
                owner.close()
            except Exception as error:
                report.data.setdefault('cleanup_errors', []).append(repr(error))
        report.data['finished_at'] = inherited.now()
        report.save()
        report.events.close()
        for number, handler in handlers.items():
            signal.signal(number, handler)
    print(json.dumps(dict(report=str(output/'report.json'), complete=report.data['complete'],
                          counts=report.data['counts'], commands=report.data['commands'],
                          exchanges=report.data['exchanges'], durable_reopens=report.data['durable_reopens'])))
    return int(not report.data['complete'] or report.data['counts']['failed'] != 0 or bool(report.data.get('cleanup_errors')))


if __name__ == '__main__':
    raise SystemExit(main())

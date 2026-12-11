#!/usr/bin/env python3
"""Synthetic grammar counterexamples only. These are not actual perf observations."""
import json
from pathlib import Path
import signal
import struct
import sys
from perf_parse import (callchain_quality, control_ack_complete, parse_data_header,
                        parse_samples, record_stop_contract)


def main():
    first = '   1234/1234    20.100000000:    2000000 cpu-clock:u:\n'
    second = '   1234/1235    20.200000000:    3000000 cpu-clock:u:\n'
    expected = dict(samples=2, samples_by_tid={1234: 1, 1235: 1}, reported_period_sum=5000000,
                    first_sample_monotonic_ns=20100000000, last_sample_monotonic_ns=20200000000,
                    all_samples_target_pid=True, all_samples_in_control_envelope=True)
    actual = parse_samples('# requested fields pid,tid,time,event,period\n' + first + second,
                           1234, 20000000000, 20300000000)
    if actual != expected:
        raise AssertionError('valid multi-TID sample fixture differs')
    negatives = {
        'empty': '# no samples\n',
        'different-process': first.replace('1234/1234', '4321/4321'),
        'different-event': first.replace('cpu-clock:u', 'cycles:u'),
        'kernel-event': first.replace('cpu-clock:u', 'cpu-clock:k'),
        'no-user-filter': first.replace('cpu-clock:u', 'cpu-clock'),
        'zero-period': first.replace('2000000', '0'),
        'zero-tid': first.replace('/1234', '/0'),
        'wrong-nanosecond-width': first.replace('100000000', '100000'),
        'before-enable-envelope': first.replace('20.100000000', '19.999999999'),
        'after-disable-envelope': first.replace('20.100000000', '20.300000001'),
        'unexpected-row': first + 'unparsed diagnostic output\n',
    }
    rejected = []
    for name, text in negatives.items():
        try:
            parse_samples(text, 1234, 20000000000, 20300000000)
        except ValueError:
            rejected.append(name)
        else:
            raise AssertionError('negative sample fixture accepted: ' + name)
    stack = '1234/1234 20.100000000: cpu-clock:u:\n        7f123456 native::read (/x/server)\n' \
            '            /source/src/byte_memory/mod.rs:42\n' \
            '        7f123999 command::dispatch (/x/server)\n            /source/crates/server/src/lib.rs:82\n'
    quality = callchain_quality(stack)
    if not quality['complete']:
        raise AssertionError('valid synthetic source stack rejected')
    for name, text in [('lost', stack + 'PERF_RECORD_LOST 3\n'),
                       ('unresolved', '        7f123456 [unknown]\n'),
                       ('leaf-only', '1234/1234 20.100000000: cpu-clock:u:\n'
                                     '        7f123456 native::read (/x/server)\n'
                                     '            /source/src/byte_memory/mod.rs:42\n'),
                       ('no-frame', '/source/src/byte_memory/mod.rs:42\n')]:
        if callchain_quality(text)['complete']:
            raise AssertionError('incomplete stack fixture accepted: ' + name)
        rejected.append(name)
    ack = b'ack\n\0'
    for length in range(len(ack)):
        if control_ack_complete(ack[:length]):
            raise AssertionError('incomplete perf ACK accepted, including a missing trailing NUL')
    for mask in range(16):
        chunks, start = [], 0
        for boundary in range(1, len(ack)):
            if mask & (1 << (boundary - 1)):
                chunks.append(ack[start:boundary])
                start = boundary
        chunks.append(ack[start:])
        buffer = bytearray()
        for chunk in chunks:
            buffer.extend(chunk)
            if control_ack_complete(buffer) != (len(buffer) == len(ack)):
                raise AssertionError('fragmented perf ACK completion differs')
    bad_ack = [b'\0ack\n', b'ack\r\n\0', b'nack\n\0', b'ACK\n\0',
               b'ack\n\0x', b'ack\n\0ack\n\0']
    for value in bad_ack:
        try:
            control_ack_complete(value)
        except ValueError:
            pass
        else:
            raise AssertionError('invalid/extra perf ACK bytes accepted: ' + value.hex())
    controls = [dict(command=name, ack=dict(monotonic_ns=index + 1), received_hex='61636b0a00')
                for index, name in enumerate(['ping', 'enable', 'disable'])]
    for code, expected_stop in [(0, 'exit-zero'), (-signal.SIGINT, 'requested-SIGINT-reraised')]:
        if record_stop_contract(code, ['SIGINT'], controls) != expected_stop:
            raise AssertionError('known single-SIGINT completion was misclassified')
    bad_stops = [(str(code), code, ['SIGINT'], controls)
                 for code in [1, 130, -signal.SIGTERM, -signal.SIGKILL, -signal.SIGSEGV]]
    bad_stops += [(str(sent), -signal.SIGINT, sent, controls)
                  for sent in [[], ['SIGTERM'], ['SIGINT', 'SIGTERM'], ['SIGINT', 'SIGKILL']]]
    bad_stops += [('missing-disable', -signal.SIGINT, ['SIGINT'], controls[:2]),
                  ('reordered-controls', -signal.SIGINT, ['SIGINT'], controls[::-1]),
                  ('extra-control', -signal.SIGINT, ['SIGINT'], controls + controls[:1]),
                  ('missing-ack', -signal.SIGINT, ['SIGINT'],
                   controls[:2] + [dict(controls[2], ack=None)]),
                  ('incomplete-ack', -signal.SIGINT, ['SIGINT'],
                   controls[:2] + [dict(controls[2], received_hex='61636b0a')])]
    stop_rejected = []
    for name, code, sent, handshake in bad_stops:
        try:
            record_stop_contract(code, sent, handshake)
        except ValueError:
            stop_rejected.append(name)
        else:
            raise AssertionError('invalid perf exit/ownership/handshake accepted: ' + name)
    fields = [104, 160, 112, 160, 272, 4096, 0, 0, 0, 0, 0, 0]
    header = b'PERFILE2' + struct.pack('<12Q', *fields)
    header_result = parse_data_header(header, 4368)
    swapped = parse_data_header(b'2ELIFREP' + struct.pack('>12Q', *fields), 4368)
    if (header_result['data'] != dict(offset=272, bytes=4096) or
            swapped['data'] != header_result['data']):
        raise AssertionError('documented perf header byte order or section differs')
    bad_headers = [('truncated-header', header[:-1], 4368),
                   ('unknown-magic', b'UNKNOWN!' + header[8:], 4368),
                   ('truncated-data-file', header, 4367)]
    for name, index, value in [('unfinished-zero-data-size', 5, 0),
                               ('wrong-header-size', 0, 72),
                               ('attrs-outside-file', 2, 4368),
                               ('data-overlaps-header', 4, 0),
                               ('attributes-overlap-data', 3, 161)]:
        changed = fields.copy()
        changed[index] = value
        bad_headers.append((name, b'PERFILE2' + struct.pack('<12Q', *changed), 4368))
    header_rejected = []
    for name, data, size in bad_headers:
        try:
            parse_data_header(data, size)
        except ValueError:
            header_rejected.append(name)
        else:
            raise AssertionError('unfinished or out-of-bounds perf header accepted: ' + name)
    result = dict(complete=True, scope='Synthetic parser/stop-contract fixtures; no perf/product execution',
                  valid_sample_contract=actual, negative_cases_rejected=rejected, valid_stack=quality,
                  control_ack=dict(expected_hex=ack.hex(), all_fragment_partitions=16,
                                   incomplete_prefixes_rejected_as_complete=5,
                                   invalid_frames_rejected=[value.hex() for value in bad_ack]),
                  stop_contract=dict(accepted_codes=[0, -signal.SIGINT], rejected=stop_rejected),
                  data_header=dict(valid=header_result, swapped=swapped, rejected=header_rejected))
    Path(sys.argv[1]).write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()

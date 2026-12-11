"""Strict parser for the explicitly requested perf script sample-index columns."""
from collections import Counter
import re
import signal
import struct


def parse_samples(text, target_pid, enabled_sent_ns, disabled_ack_ns):
    counts = Counter()
    periods = 0
    timestamps = []
    pattern = re.compile(r'^\s*(\d+)/(\d+)\s+(\d+)\.(\d{9}):\s+(\d+)\s+cpu-clock:u:\s*$')
    for line in text.splitlines():
        if not line.strip() or line.lstrip().startswith('#'):
            continue
        match = pattern.fullmatch(line)
        if match is None:
            raise ValueError('unexpected perf sample-index format/event')
        pid, tid, seconds, nanos, period = map(int, match.groups())
        when = seconds * 1_000_000_000 + nanos
        if pid != target_pid or tid <= 0:
            raise ValueError('sample process/TID differs from the target')
        if period <= 0:
            raise ValueError('nonpositive sampling period')
        if not enabled_sent_ns <= when <= disabled_ack_ns:
            raise ValueError('sample timestamp outside acknowledged monotonic control envelope')
        counts[tid] += 1
        periods += period
        timestamps.append(when)
    if not timestamps:
        raise ValueError('perf produced no target samples')
    return dict(samples=len(timestamps), samples_by_tid=dict(counts), reported_period_sum=periods,
                first_sample_monotonic_ns=min(timestamps), last_sample_monotonic_ns=max(timestamps),
                all_samples_target_pid=True, all_samples_in_control_envelope=True)


def callchain_quality(text):
    lines = text.splitlines()
    source_lines = re.findall(r'(?:src|crates)/[^\s]*\.rs:\d+', text)
    lost = [line for line in lines if 'PERF_RECORD_LOST' in line]
    frames = [line for line in lines if re.match(r'^\s+[0-9a-fA-F]{6,}\s+', line)]
    depths = [sum(bool(re.match(r'^\s+[0-9a-fA-F]{6,}\s+', line)) for line in block.splitlines())
              for block in re.split(r'\n\s*\n', text) if 'cpu-clock:u:' in block]
    return dict(source_line_occurrences=len(source_lines), callchain_frame_lines=len(frames),
                maximum_observed_frames=max(depths, default=0),
                samples_with_multiple_frames=sum(depth >= 2 for depth in depths),
                lost_records=lost, complete=bool(source_lines and max(depths, default=0) >= 2 and not lost))


def control_ack_complete(data):
    # evlist__ctlfd_ack writes sizeof("ack\n"), including the C string terminator.
    frame = b'ack\n\0'
    if not frame.startswith(data):
        raise ValueError('unexpected perf ACK frame')
    return data == frame


def record_stop_contract(code, signals, controls):
    # perf 7.0.14 record__sig_exit restores and raises the recorded signal at exit.
    if code not in (0, -signal.SIGINT) or signals != ['SIGINT']:
        raise ValueError('perf did not finalize under the single requested SIGINT')
    if ([row.get('command') for row in controls] != ['ping', 'enable', 'disable'] or
            any(row.get('ack') is None or row.get('received_hex') != '61636b0a00'
                for row in controls)):
        raise ValueError('incomplete perf control handshake')
    return 'exit-zero' if code == 0 else 'requested-SIGINT-reraised'


def parse_data_header(header, file_size):
    # The fixed perf_file_header in tools/perf/util/header.h is 104 bytes.
    # Data size starts at zero and is updated by record__finish_output.
    if len(header) != 104 or header[:8] not in (b'PERFILE2', b'2ELIFREP'):
        raise ValueError('unrecognized or truncated perf 7 file header')
    order = '<' if header[:8] == b'PERFILE2' else '>'
    fields = struct.unpack(order + '12Q', header[8:])
    size, attr_size, attrs_offset, attrs_size, data_offset, data_size = fields[:6]
    if size != 104 or data_size == 0:
        raise ValueError('perf data header was not finalized')
    for offset, length in ((attrs_offset, attrs_size), (data_offset, data_size)):
        if offset < size or offset + length > file_size:
            raise ValueError('perf file section exceeds the actual file')
    if max(attrs_offset, data_offset) < min(attrs_offset + attrs_size, data_offset + data_size):
        raise ValueError('perf attributes and data sections overlap')
    return dict(header_bytes=size, file_bytes=file_size, byte_order=order, attr_size=attr_size,
                attrs=dict(offset=attrs_offset, bytes=attrs_size),
                data=dict(offset=data_offset, bytes=data_size), finalized_nonempty_data=True)

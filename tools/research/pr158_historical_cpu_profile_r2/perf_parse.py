"""Strict parser for the explicitly requested perf script sample-index columns."""
from collections import Counter
import re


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

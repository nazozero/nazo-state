"""Compare management protocol and verify real counters, not fabricated defaults."""
from server_cases import help_shape
import argparse
from contextlib import closing
import json
from pathlib import Path
import tempfile

from matrix import reference, running
from sentinel import fields, value
from wire import Connection, recording


def protocol(port, version):
    cases = [
        ('SLOWLOG',), ('SLOWLOG', 'HELP'), ('SLOWLOG', 'bad'),
        ('SLOWLOG', 'GET', '-2'), ('SLOWLOG', 'GET', 'bad'),
        ('SLOWLOG', 'LEN'), ('SLOWLOG', 'RESET'), ('SLOWLOG', 'GET', 0),
        ('SLOWLOG', 'LEN', 'extra'), ('LATENCY',), ('LATENCY', 'HELP'),
        ('LATENCY', 'HISTORY', 'absent'), ('LATENCY', 'LATEST'),
        ('LATENCY', 'GRAPH', 'absent'), ('LATENCY', 'RESET', 'absent'),
        ('LATENCY', 'HISTOGRAM', 'absent'), ('LATENCY', 'bad'),
        ('HOTKEYS',), ('HOTKEYS', 'HELP'), ('HOTKEYS', 'GET'),
        ('HOTKEYS', 'STOP'), ('HOTKEYS', 'RESET'), ('HOTKEYS', 'bad'),
        ('HOTKEYS', 'GET', 1), ('HOTKEYS', 'START'),
        ('HOTKEYS', 'START', 'METRICS', 0),
        ('HOTKEYS', 'START', 'METRICS', 3, 'CPU', 'NET', 'BAD'),
        ('HOTKEYS', 'START', 'METRICS', 2, 'CPU'),
        ('HOTKEYS', 'START', 'METRICS', 1, 'BAD'),
        ('HOTKEYS', 'START', 'METRICS', 2, 'CPU', 'CPU'),
        ('HOTKEYS', 'START', 'METRICS', 1, 'NET', 'COUNT', 0),
        ('HOTKEYS', 'START', 'METRICS', 1, 'NET', 'DURATION', -1),
        ('HOTKEYS', 'START', 'METRICS', 1, 'NET', 'SAMPLE', 0),
        ('HOTKEYS', 'START', 'METRICS', 1, 'NET', 'SLOTS', 1, 0),
        ('HOTKEYS', 'START', 'METRICS', 1, 'NET'),
        ('HOTKEYS', 'START', 'METRICS', 1, 'NET'),
        ('HOTKEYS', 'RESET'), ('HOTKEYS', 'STOP'), ('HOTKEYS', 'RESET'),
        ('CONFIG', 'RESETSTAT', 'extra'),
        ('CONFIG', 'GET', 'slowlog-log-slower-than', 'slowlog-max-len',
         'latency-monitor-threshold', 'latency-tracking', 'latency-tracking-info-percentiles'),
        ('CONFIG', 'SET', 'slowlog-log-slower-than', -2),
        ('CONFIG', 'SET', 'slowlog-max-len', -1),
        ('CONFIG', 'SET', 'latency-tracking', 'bad'),
        ('CONFIG', 'SET', 'latency-monitor-threshold', -1),
        ('CONFIG', 'SET', 'latency-tracking-info-percentiles', '10 50 100'),
        ('CONFIG', 'GET', 'latency-tracking-info-percentiles'),
        ('CONFIG', 'SET', 'latency-tracking-info-percentiles', ''),
        ('CONFIG', 'GET', 'latency-tracking-info-percentiles'),
        ('CONFIG', 'SET', 'latency-tracking-info-percentiles', '101'),
        ('CONFIG', 'SET', 'latency-tracking-info-percentiles', 'nan'),
    ]
    with closing(Connection(port, version)) as c:
        return [(a, c.request(*a)) for a in cases]


def decode_map(reply):
    raw = value(reply)
    return raw if isinstance(raw, dict) else dict(zip(raw[::2], raw[1::2]))


def observations(port, version):
    with closing(Connection(port, version)) as c:
        assert c.request('CONFIG', 'SET', 'latency-tracking', 'yes',
                         'slowlog-log-slower-than', -1)[0] == '+'
        assert c.request('CONFIG', 'RESETSTAT') == ['+', 'OK']
        assert c.request('SET', 'metric', 'value') == ['+', 'OK']
        for _ in range(7):
            assert c.request('GET', 'metric') == ['$', b'value'.hex()]
        # One send holds a genuine buffered batch; a batch duration cannot be
        # counted as one command or divided to manufacture per-command samples.
        c.sock.sendall(b'*2\r\n$3\r\nGET\r\n$6\r\nmetric\r\n' * 16)
        for _ in range(16):
            assert c.read() == ['$', b'value'.hex()]
        histogram = decode_map(c.request('LATENCY', 'HISTOGRAM', 'get', 'set'))
        get = histogram['get']
        get = get if isinstance(get, dict) else dict(zip(get[::2], get[1::2]))
        assert get['calls'] == 23, get
        buckets = get['histogram_usec']
        buckets = buckets if isinstance(buckets, dict) else dict(zip(buckets[::2], buckets[1::2]))
        assert max(buckets.values()) == 23
        reply = c.request('INFO', 'COMMANDSTATS')
        text = bytes.fromhex(reply[1]).decode() if reply[0] == '=' else value(reply)
        if text.startswith('txt:'):
            text = text[4:]
        assert 'cmdstat_get:calls=23,' in text, text
        assert c.request('CONFIG', 'SET', 'slowlog-log-slower-than', 0,
                         'slowlog-max-len', 8)[0] == '+'
        assert c.request('CLIENT', 'SETNAME', 'observed-client') == ['+', 'OK']
        assert c.request('SLOWLOG', 'RESET') == ['+', 'OK']
        assert c.request('SET', 'slow', 'x' * 200) == ['+', 'OK']
        rows = value(c.request('SLOWLOG', 'GET', -1))
        row = next(r for r in rows if str(r[3][0]).lower() == 'set')
        assert len(row) == 8 and row[2] >= 0 and row[5] == 'observed-client' and row[6] == 3, row
        assert row[3][2] == 'x' * 128 + '... (72 more bytes)', row
        assert len({r[0] for r in rows}) == len(rows)
        assert c.request('CONFIG', 'SET', 'slowlog-log-slower-than', -1) == ['+', 'OK']
        assert c.request('HOTKEYS', 'START', 'METRICS', 1, 'NET', 'COUNT', 2) == ['+', 'OK']
        for i in range(20):
            c.request('GET', 'hot' if i < 16 else 'cold')
        assert c.request('HOTKEYS', 'STOP') == ['+', 'OK']
        hot = value(c.request('HOTKEYS', 'GET'))[0]
        hot = hot if isinstance(hot, dict) else dict(zip(hot[::2], hot[1::2]))
        assert hot['tracking-active'] == 0 and hot['sample-ratio'] == 1
        net = dict(zip(hot['by-net-bytes'][::2], hot['by-net-bytes'][1::2]))
        assert net['hot'] > net['cold'] > 0, hot
        assert hot['net-bytes-all-commands-all-slots'] == hot['total-net-bytes'], hot
        assert c.request('HOTKEYS', 'RESET') == ['+', 'OK']
        assert value(c.request('HOTKEYS', 'GET')) is None
        result = {'get_calls': 23, 'slow_entries': len(rows), 'slow_shape': len(row), 'hot': hot}
        result['rejections'] = rejections(c)
        result['cpu'] = slow_cpu(c)
        return result


def info_text(c, section):
    reply = c.request('INFO', section)
    text = bytes.fromhex(reply[1]).decode()
    return text[4:] if text.startswith('txt:') else text


def rejections(c):
    c.request('CONFIG', 'RESETSTAT')
    c.request('SET')
    c.request('GET', 'missing-diagnostic-key')
    c.request('SET', 'diagnostic-counter', 'bad')
    c.request('INCR', 'diagnostic-counter')
    c.request('NO_SUCH_DIAGNOSTIC_COMMAND')
    c.request('CONFIG', 'SET', 'maxmemory', 1)
    c.request('SET', 'diagnostic-oom', 'value')
    stats = dict(line.split(':', 1) for line in info_text(c, 'COMMANDSTATS').splitlines()
                 if line.startswith('cmdstat_'))
    set_stats = dict(part.split('=', 1) for part in stats['cmdstat_set'].split(','))
    incr_stats = dict(part.split('=', 1) for part in stats['cmdstat_incr'].split(','))
    assert [int(set_stats[key]) for key in ('calls', 'rejected_calls', 'failed_calls')] == [1, 2, 0], stats
    assert [int(incr_stats[key]) for key in ('calls', 'rejected_calls', 'failed_calls')] == [1, 0, 1], stats
    errors = info_text(c, 'ERRORSTATS')
    assert 'errorstat_ERR:count=3\r\n' in errors and 'errorstat_OOM:count=1\r\n' in errors, errors
    c.request('CONFIG', 'SET', 'maxmemory', 0)
    return {'set': set_stats, 'incr': incr_stats, 'errors': errors}


def slow_cpu(c):
    c.request('CONFIG', 'SET', 'slowlog-log-slower-than', 0,
              'slowlog-max-len', 16, 'off-cpu-tracking', 'yes')
    # Grow a native sort until it crosses the off-CPU tracking threshold.
    key = 'diagnostic-sort'
    c.request('DEL', key)
    rounds = 0
    for batches in (20, 40, 80, 160, 320, 640):
        for _ in range(batches):
            assert c.request('RPUSH', key, *range(500, 0, -1))[0] == ':'
            rounds += 500
        c.request('SLOWLOG', 'RESET')
        assert c.request('SORT', key, 'STORE', key + ':sorted') == [':', str(rounds)]
        rows = value(c.request('SLOWLOG', 'GET', -1))
        row = next(row for row in rows if str(row[3][0]).lower() == 'sort')
        if row[2] >= 20_000:
            assert 0 < row[7] <= row[2], row
            break
    else:
        raise AssertionError('No command crossed the CPU measurement threshold')
    c.request('CONFIG', 'SET', 'off-cpu-tracking', 'no')
    c.request('SORT', key, 'STORE', key + ':sorted')
    disabled = next(row for row in value(c.request('SLOWLOG', 'GET', -1))
                    if str(row[3][0]).lower() == 'sort')
    assert disabled[7] == 0, disabled
    c.request('CONFIG', 'SET', 'slowlog-log-slower-than', -1, 'off-cpu-tracking', 'yes')
    return {'wall_us': row[2], 'cpu_us': row[7], 'rounds': rounds}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    differences = checks = 0
    with args.output.open('w') as out:
        for version in (2, 3):
            with reference(args, 'base') as port:
                expected = protocol(port, version)
                with recording() as raw:
                    reference_result = observations(port, version)
                out.write(json.dumps({'mode':'reference', 'resp':version, 'result':reference_result, 'raw':raw})+'\n');out.flush()
            with tempfile.TemporaryDirectory() as tmp:
                with running([args.candidate, '127.0.0.1:0', '32'], Path(tmp)) as port:
                    actual = protocol(port, version)
                    with recording() as raw:
                        try:
                            candidate_result = observations(port, version)
                        except BaseException as e:
                            out.write(json.dumps({'mode':'candidate', 'resp':version, 'failure':repr(e), 'raw':raw})+'\n');out.flush();raise
                    out.write(json.dumps({'mode':'candidate', 'resp':version, 'result':candidate_result, 'raw':raw})+'\n');out.flush()
            for (command,left),(other,right) in zip(expected,actual,strict=True):
                assert command==other
                if command[:2]==('CONFIG','GET'):
                    equal=decode_map(left)==decode_map(right)
                else:
                    equal=help_shape(command, left) == help_shape(command, right)
                out.write(json.dumps({'resp':version, 'command':command, 'reference':left,'candidate':right,'equal':equal})+'\n')
                checks+=1;differences+=not equal
    print(json.dumps({'checks':checks,'differences':differences}),flush=True)
    assert differences==0


if __name__=='__main__':
    main()

"""Memory admission/access/eviction contracts against disposable Redis 8.12.

Allocation sizes and native encodings are measured, never normalized to Redis's
internal layout. Fixed protocol replies and the resulting data are compared.
"""
from server_cases import help_shape
import argparse
from contextlib import closing
import json
from pathlib import Path
import tempfile
import time

from servers import reference, running
from sentinel import value
from wire import Connection, recording


def info(c):
    raw = c.request('INFO', 'MEMORY')
    text = bytes.fromhex(raw[1]).decode()
    if text.startswith('txt:'):
        text = text[4:]
    return dict(line.split(':', 1) for line in text.splitlines() if ':' in line)


def reset(c):
    assert c.request('CONFIG', 'SET', 'maxmemory', 0,
                     'maxmemory-policy', 'noeviction')[0] == '+'
    assert c.request('FLUSHALL') == ['+', 'OK']


def protocol(port, version):
    with closing(Connection(port, version)) as c:
        reset(c)
        c.request('SET', 'key', 'value')
        cases = [
            ('OBJECT',), ('OBJECT', 'HELP'), ('OBJECT', 'bad'),
            ('OBJECT', 'IDLETIME'), ('OBJECT', 'FREQ', 'missing'),
            ('OBJECT', 'FREQ', 'key'), ('OBJECT', 'REFCOUNT', 'missing'),
            ('MEMORY',), ('MEMORY', 'HELP'), ('MEMORY', 'bad'),
            ('MEMORY', 'USAGE'), ('MEMORY', 'USAGE', 'absent'),
            ('MEMORY', 'USAGE', 'key', 'BAD'),
            ('MEMORY', 'USAGE', 'key', 'SAMPLES'),
            ('MEMORY', 'USAGE', 'key', 'SAMPLES', -1),
            ('MEMORY', 'USAGE', 'key', 'SAMPLES', 'bad'),
            ('MEMORY', 'PURGE'), ('MEMORY', 'PURGE', 'bad'),
            ('CONFIG', 'SET', 'maxmemory', -1),
            ('CONFIG', 'SET', 'maxmemory-policy', 'bad'),
            ('CONFIG', 'SET', 'maxmemory-samples', 0),
            ('CONFIG', 'SET', 'maxmemory-samples', 65),
            ('CONFIG', 'SET', 'maxmemory-eviction-tenacity', 101),
            ('CONFIG', 'SET', 'lfu-log-factor', -1),
            ('CONFIG', 'SET', 'lfu-decay-time', 2147483648),
            ('CONFIG', 'SET', 'replica-ignore-maxmemory', 'bad'),
            ('CONFIG', 'SET', 'replica-ignore-maxmemory', 'yes',
             'slave-ignore-maxmemory', 'no'),
            ('CONFIG', 'SET', 'maxmemory-policy', 'ALLKEYS-LRM'),
            ('CONFIG', 'GET', 'maxmemory-policy'),
            ('CONFIG', 'SET', 'maxmemory-policy', 'allkeys-lfu'),
            ('OBJECT', 'IDLETIME', 'key'),
        ]
        result = [(args, c.request(*args)) for args in cases]
        reset(c)
        return result


def admission(port, version):
    with closing(Connection(port, version)) as c, closing(Connection(port, version)) as other:
        reset(c)
        answers = []
        def ask(*args):
            reply = c.request(*args)
            answers.append((args, reply))
            return reply
        ask('SET', 'existing', 'value')
        ask('CONFIG', 'SET', 'maxmemory', 1)
        ask('GET', 'existing')
        ask('SET', 'rejected', 'value')
        ask('DEL', 'existing')
        ask('MULTI')
        ask('SET', 'queued-oom', 'value')
        ask('EXEC')
        ask('MULTI')
        ask('GET', 'queued-oom')
        ask('EXEC')
        ask('CONFIG', 'SET', 'maxmemory', 0)
        ask('MULTI')
        ask('SET', 'late-oom', 'value')
        assert other.request('CONFIG', 'SET', 'maxmemory', 1) == ['+', 'OK']
        ask('EXEC')
        ask('CONFIG', 'SET', 'maxmemory', 0)
        ask('GET', 'late-oom')
        ask('MULTI')
        ask('SET', 'inside', 'value')
        ask('MEMORY', 'USAGE', 'inside')
        ask('OBJECT', 'IDLETIME', 'inside')
        ask('MEMORY', 'PURGE')
        reply = ask('EXEC')
        assert reply[0] == '*' and len(reply[1]) == 4, reply
        assert reply[1][0] == ['+', 'OK'] and reply[1][1][0] == ':', reply
        assert value(reply[1][2]) == 0 and reply[1][3] == ['+', 'OK'], reply
        # The exact allocation differs; retain the native raw count separately.
        answers[-1] = (('EXEC-with-memory',), [reply[1][0], reply[1][1][0], reply[1][2], reply[1][3]])
        ask('MEMORY', 'PURGE')
        return answers


def access(port, version):
    with closing(Connection(port, version)) as c:
        reset(c)
        assert c.request('SET', 'idle', 'value') == ['+', 'OK']
        time.sleep(1.2)
        assert value(c.request('OBJECT', 'IDLETIME', 'idle')) >= 1
        assert c.request('CLIENT', 'NO-TOUCH', 'ON') == ['+', 'OK']
        c.request('GET', 'idle')
        assert value(c.request('OBJECT', 'IDLETIME', 'idle')) >= 1
        c.request('CLIENT', 'NO-TOUCH', 'OFF')
        c.request('GET', 'idle')
        assert value(c.request('OBJECT', 'IDLETIME', 'idle')) <= 1
        c.request('CONFIG', 'SET', 'maxmemory-policy', 'allkeys-lfu',
                  'lfu-log-factor', 0, 'lfu-decay-time', 0)
        c.request('SET', 'frequency', 'value')
        before = value(c.request('OBJECT', 'FREQ', 'frequency'))
        for _ in range(8):
            c.request('GET', 'frequency')
        after = value(c.request('OBJECT', 'FREQ', 'frequency'))
        assert after == min(255, before + 8), (before, after)
        c.request('CLIENT', 'NO-TOUCH', 'ON')
        c.request('GET', 'frequency')
        assert value(c.request('OBJECT', 'FREQ', 'frequency')) == after
        c.request('CLIENT', 'NO-TOUCH', 'OFF')
        c.request('CONFIG', 'SET', 'maxmemory-policy', 'allkeys-lrm')
        c.request('SET', 'modified', 'value')
        time.sleep(1.2)
        c.request('GET', 'modified')
        assert value(c.request('OBJECT', 'IDLETIME', 'modified')) >= 1
        c.request('SET', 'modified', 'next')
        assert value(c.request('OBJECT', 'IDLETIME', 'modified')) <= 1
        assert c.request('MEMORY', 'USAGE', 'modified')[0] == ':'
        assert c.request('OBJECT', 'ENCODING', 'modified')[0] == '$'
        assert c.request('OBJECT', 'REFCOUNT', 'modified')[0] == ':'


def eviction(port, version):
    results = []
    with closing(Connection(port, version)) as c:
        for policy in ('allkeys-lru', 'allkeys-lfu', 'allkeys-lrm', 'allkeys-random',
                       'volatile-lru', 'volatile-lfu', 'volatile-lrm', 'volatile-random', 'volatile-ttl'):
            reset(c)
            c.request('CONFIG', 'SET', 'maxmemory-policy', policy, 'maxmemory-samples', 64,
                      'maxmemory-eviction-tenacity', 100)
            for i in range(48):
                assert c.request('SET', f'evict:{i}', 'v' * 4096, 'PX', 60000)[0] == '+'
            assert value(c.request('BLESS', 'SET', 'evict:0', 'NO-EVICT')) == 1
            used = int(info(c)['used_memory'])
            assert c.request('CONFIG', 'SET', 'maxmemory', used - 32768)[0] == '+'
            c.request('PING')
            # Disable further cycles before inspecting which complete keys survived.
            assert c.request('CONFIG', 'SET', 'maxmemory', 0)[0] == '+'
            protected = c.request('EXISTS', 'evict:0')
            count = value(c.request('DBSIZE'))
            assert value(protected) == 1 and 0 < count < 48, (policy, count, protected)
            results.append({'policy': policy, 'keys_remaining': count, 'budget': used - 32768,
                            'memory_after': int(info(c)['used_memory'])})
        reset(c)
        c.request('CONFIG', 'SET', 'maxmemory-policy', 'volatile-lru', 'maxmemory', 1)
        rejected = c.request('SET', 'no-eligible-key', 'value')
        assert rejected[0] == '-' and rejected[1].startswith('OOM'), rejected
        reset(c)
    return results


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--server', required=True)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    rows = []
    def checked(run, port, version, label):
        with recording() as raw:
            try:
                return run(port, version)
            except BaseException as error:
                rows.append({'case': run.__name__, 'protocol': version, 'server': label,
                             'error': repr(error), 'raw': raw, 'passed': False})
                args.output.write_text(''.join(json.dumps(row, ensure_ascii=False) + '\n' for row in rows))
                raise
    for version in (2, 3):
        with tempfile.TemporaryDirectory() as tmp, reference(args, 'core') as redis_port:
            with running([args.server, '127.0.0.1:0', '64'], Path(tmp)) as nazo_port:
                for label, run in [('protocol', protocol), ('admission', admission)]:
                    expected = checked(run, redis_port, version, 'reference')
                    actual = checked(run, nazo_port, version, 'nazo')
                    for (case, ref), (case2, got) in zip(expected, actual, strict=True):
                        assert case == case2
                        rows.append({'case': label, 'protocol': version, 'args': case,
                                     'reference': ref, 'actual': got, 'same': help_shape(case, ref) == help_shape(case, got)})
                for label, port in [('reference', redis_port), ('nazo', nazo_port)]:
                    with recording() as raw:
                        checked(access, port, version, label)
                        result = checked(eviction, port, version, label)
                    rows.append({'case': 'access-eviction', 'protocol': version, 'server': label,
                                 'result': result, 'raw': raw, 'passed': True})
    args.output.write_text(''.join(json.dumps(row, ensure_ascii=False) + '\n' for row in rows))
    print(json.dumps({'comparisons': sum('same' in r for r in rows),
                      'differences': sum(r.get('same') is False for r in rows),
                      'flows': sum(r.get('passed', False) for r in rows)}))
    return any(r.get('same') is False for r in rows)


if __name__ == '__main__':
    raise SystemExit(main())

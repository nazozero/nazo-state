#!/usr/bin/env python3
"""Frozen full-call/startup cost control for retained default Lua products."""
import hashlib
import json
import os
import pathlib
import random
import signal
import socket
import statistics as st
import subprocess as sp
import sys
import time

P = pathlib.Path
EXPECTED = {
    'parent': 'e7113e8e0fff408132b3a7f42cb4c810bd3e5b3b',
    'thread_only': '7abb5f7499ace1f050c42f455a6a92843bacb7c7',
    'candidate': 'f7818ce4bdb453eb0a7aa0576880b8e099680a49',
}
ROUNDS, REPEATS, WARM_CALLS = 6, 8, 64
digest = lambda p: hashlib.sha256(P(p).read_bytes()).hexdigest()
cpu = lambda pid: time.clock_gettime_ns((-pid-1)*8+2)
now = time.perf_counter_ns


def plan():
    rng = random.Random(15820261214)
    rows = []
    for r in range(ROUNDS):
        if r % 2 == 0:
            phases = {i: rng.sample(['aa', 'ab'], 2) for i in range(REPEATS)}
            arms = {(i, p): rng.sample(['parent', 'self'] if p == 'aa' else list(EXPECTED),
                                       2 if p == 'aa' else 3)
                    for i in range(REPEATS) for p in ['aa', 'ab']}
        for i in rng.sample(list(range(REPEATS)), REPEATS):
            for p in phases[i] if r % 2 == 0 else phases[i][::-1]:
                for a in arms[i, p] if r % 2 == 0 else arms[i, p][::-1]:
                    rows.append({'round': r, 'repeat': i, 'phase': p, 'arm': a,
                                 'role': 'parent' if a == 'self' else a})
    return rows


def response(stream):
    head = stream.readline()
    assert head.endswith(b'\r\n'), head
    if head[:1] in (b'+', b'-'):
        return head
    if head[:1] == b':':
        return int(head[1:-2])
    if head[:1] == b'$':
        count = int(head[1:-2])
        if count == -1:
            return None
        value = stream.read(count+2)
        assert len(value) == count+2 and value[-2:] == b'\r\n'
        return value[:-2]
    raise AssertionError(head)


def wire(*args):
    args = [str(x).encode() for x in args]
    return b'*'+str(len(args)).encode()+b'\r\n'+b''.join(
        b'$'+str(len(x)).encode()+b'\r\n'+x+b'\r\n' for x in args)


def call(sock, stream, request):
    start = now()
    sock.sendall(request)
    result = response(stream)
    return result, now()-start


def expire(*_):
    raise TimeoutError('owned Lua first-use process exceeded 55 seconds')


def run_one(root, out, row, index):
    process = None
    row = dict(row, index=index, complete=False)
    try:
        with (out/f'{index:03d}-{row["arm"]}.log').open('w') as errors:
            begin = now()
            process = sp.Popen(['taskset', '-c', '0,1', str(root/row['role']/'server'),
                                '127.0.0.1:0', '128'], stdout=sp.PIPE, stderr=errors, text=True)
            address = process.stdout.readline().strip()
            assert address.startswith('127.0.0.1:'), address
            with socket.create_connection(('127.0.0.1', int(address.split(':')[1])), timeout=10) as sock:
                sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                with sock.makefile('rb') as stream:
                    assert call(sock, stream, wire('PING'))[0] == b'+PONG\r\n'
                    row['ready_wall_ns'] = now()-begin
                    row['ready_server_cpu_ns'] = cpu(process.pid)
                    request = wire('EVAL', 'return 13', 0)
                    before = cpu(process.pid)
                    result, row['first_eval_wall_ns'] = call(sock, stream, request)
                    row['first_eval_cpu_ns'] = cpu(process.pid)-before
                    row['through_first_wall_ns'] = now()-begin
                    row['through_first_cpu_ns'] = cpu(process.pid)
                    assert result == 13
                    result, row['second_eval_wall_ns'] = call(sock, stream, request)
                    assert result == 13
                    samples = []
                    before = cpu(process.pid)
                    for _ in range(WARM_CALLS):
                        result, elapsed = call(sock, stream, request)
                        assert result == 13
                        samples.append(elapsed)
                    row['warm_eval_wall_ns'] = samples
                    row['warm_eval_mean_wall_ns'] = st.mean(samples)
                    row['warm_eval_mean_cpu_ns'] = (cpu(process.pid)-before)/WARM_CALLS
                    result, row['first_mutation_wall_ns'] = call(sock, stream, wire(
                        'EVAL', "redis.call('SET','first-lua','ready');return redis.call('GET','first-lua')", 0))
                    assert result == b'ready'
                    assert call(sock, stream, wire('GET', 'first-lua'))[0] == b'ready'
                    threads = []
                    for task in P(f'/proc/{process.pid}/task').iterdir():
                        status = dict(x.split(':', 1) for x in (task/'status').read_text().splitlines() if ':' in x)
                        if status['Name'].strip() == 'nazo-lua':
                            threads.append(status['Cpus_allowed_list'].strip())
                    assert threads == ['0-1'], threads
                    sock.sendall(wire('SHUTDOWN', 'NOSAVE'))
                    assert stream.read() == b''
            assert process.wait(timeout=10) == 0
            row['complete'] = True
    except BaseException as error:
        row['error'] = repr(error)
    finally:
        if process is not None and process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except sp.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
    return row


def report(out, rows):
    metrics = ['ready_wall_ns', 'ready_server_cpu_ns', 'first_eval_wall_ns', 'first_eval_cpu_ns',
               'through_first_wall_ns', 'through_first_cpu_ns', 'second_eval_wall_ns',
               'warm_eval_mean_wall_ns', 'warm_eval_mean_cpu_ns', 'first_mutation_wall_ns']
    result = []
    for phase, arm, base in [('aa', 'self', 'parent'), ('ab', 'thread_only', 'parent'),
                              ('ab', 'candidate', 'parent'), ('ab', 'candidate', 'thread_only')]:
        for metric in metrics:
            values = lambda a: [st.median(x[metric] for x in rows if x['round'] == r and
                                         x['phase'] == phase and x['arm'] == a) for r in range(ROUNDS)]
            a, b = values(arm), values(base)
            ratios = [x/y for x, y in zip(a, b)]
            result.append({'phase': phase, 'arm': arm, 'base': base, 'metric': metric,
                           'arm_round_medians': a, 'base_round_medians': b, 'six_ratios': ratios,
                           'paired_ratio_median': st.median(ratios),
                           'paired_delta_ns_median': st.median(x-y for x, y in zip(a, b)),
                           'adverse_rounds': sum(x > 1 for x in ratios)})
    summary = {'complete_processes': len(rows), 'comparisons': result,
               'raw_sha256': digest(out/'rows.jsonl'),
               'scope': 'Six balanced rounds, eight fresh processes per arm per round. Complete loopback calls; no inferred P99 from sparse first calls. Warm64 full calls recorded. Startup begins before taskset/Popen and is ready after first PING; through-first includes all startup and first EVAL. Server CPU includes taskset/startup. Not a replacement for steady-state TCP/API panels; no cross-host pooling or AA subtraction.'}
    (out/'summary.json').write_text(json.dumps(summary, indent=2, sort_keys=True)+'\n')
    lines = ['# Retained Lua product first-use control', '', summary['scope'], '',
             '| Comparison | Metric | Paired change | Paired delta ns | Adverse rounds |',
             '|---|---|---:|---:|---:|']
    for x in result:
        lines.append(f"| {x['phase']} {x['arm']}/{x['base']} | {x['metric']} | {100*(x['paired_ratio_median']-1):+.2f}% | {x['paired_delta_ns_median']:+.1f} | {x['adverse_rounds']}/6 |")
    (out/'SUMMARY.md').write_text('\n'.join(lines)+'\n')


def main():
    root, out = map(lambda x: P(x).resolve(), sys.argv[1:])
    assert not os.environ.get('LD_PRELOAD')
    assert {0, 1, 2, 3} <= os.sched_getaffinity(0)
    os.sched_setaffinity(0, {2, 3})
    out.mkdir(exist_ok=False)
    builds = {}
    for role, source in EXPECTED.items():
        m = json.loads((root/role/'manifest.json').read_text())
        assert m['complete'] and m['source']['commit'] == source
        assert 'rustc 1.100.0 ' in m['rustc']
        assert digest(root/role/'server') == m['binaries']['server']['sha256']
        builds[role] = {'source': m['source'], 'server': m['binaries']['server']}
    expected = plan()
    assert len(expected) == 240
    frozen = {'controller_sha256': digest(__file__), 'rows': expected, 'builds': builds,
              'host': list(os.uname()), 'cpuinfo': P('/proc/cpuinfo').read_text(),
              'server_cpus': [0, 1], 'client_cpus': [2, 3]}
    (out/'plan.json').write_text(json.dumps(frozen, indent=2, sort_keys=True)+'\n')
    signal.signal(signal.SIGALRM, expire)
    rows = []
    with (out/'rows.jsonl').open('x') as evidence:
        for i, row in enumerate(expected):
            signal.alarm(55)
            result = run_one(root, out, row, i)
            signal.alarm(0)
            evidence.write(json.dumps(result, separators=(',', ':'))+'\n')
            evidence.flush()
            assert result['complete'], result
            rows.append(result)
    report(out, rows)


if __name__ == '__main__':
    main()

"""Measure loopback RESP2 cache traffic through repeated expiry waves; Python 3.12+, Linux."""
import argparse
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
from queue import SimpleQueue
import random
import socket
import subprocess
import tempfile
import threading
import time

mono = time.monotonic_ns
cpuclock = time.process_time_ns
S = 1_000_000_000
PAYLOAD = b'v' * 64


def command(*parts):
    fields = [x if isinstance(x, bytes) else str(x).encode() for x in parts]
    return b'*%d\r\n' % len(fields) + b''.join(b'$%d\r\n%s\r\n' % (len(f), f) for f in fields)


class Client:
    def __init__(self, port):
        self.sock = socket.create_connection(('127.0.0.1', port), timeout=5)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.fp = self.sock.makefile('rb')

    def close(self):
        self.fp.close()
        self.sock.close()

    def read(self):
        line = self.fp.readline()
        assert line.endswith(b'\r\n'), line
        kind, data = line[:1], line[1:-2]
        if kind == b'$':
            n = int(data)
            if n == -1:
                return None
            val = self.fp.read(n + 2)
            assert len(val) == n + 2 and val[-2:] == b'\r\n'
            return val[:-2]
        if kind == b'*':
            return [self.read() for _ in range(int(data))]
        if kind == b'+':
            return data
        if kind == b':':
            return int(data)
        raise ValueError(line)

    def run(self, *parts):
        self.sock.sendall(command(*parts))
        return self.read()

    def pipe(self, requests, check):
        for start in range(0, len(requests), 256):
            batch = requests[start:start + 256]
            self.sock.sendall(b''.join(batch))
            for idx in range(len(batch)):
                assert check(start + idx, self.read())


def mem(pid):
    result = {}
    for line in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines():
        fields = line.split()
        if fields[0] in ('Rss:', 'Pss:'):
            result[fields[0][:-1] + '_KiB'] = int(fields[1])
    return result


def server_ticks(pid):
    f = Path(f'/proc/{pid}/stat').read_text().rsplit(')', 1)[1].split()
    return int(f[11]) + int(f[12])


def stats(c):
    r = c.run('INFO', 'stats')
    return {k.decode(): int(v) for ln in r.split(b'\r\n') if b':' in ln
            for k, v in [ln.split(b':', 1)] if k in
            (b'expired_keys', b'expire_cycle_cpu_milliseconds', b'expired_time_cap_reached_count')}


def qs(v):
    if not v:
        return {}
    srt = sorted(v)
    return {k: srt[math.ceil(p*len(v)) - 1] for k, p in
            (('p95', .95), ('p99', .99), ('p999', .999), ('max', 1.0))
            if k != 'p999' or len(v) >= 100_000}


def phases(rows, lo, hi):
    rs = rows[lo:hi]
    return {
        'count': len(rs),
        'producer_late_ns': qs([e[1] - e[0] for e in rs]),
        'fifo_dispatch_ns': qs([e[2] - e[1] for e in rs]),
        'rtt_ns': qs([e[3] - e[2] for e in rs]),
        'scheduled_completion_ns': qs([e[3] - e[0] for e in rs]),
    }


def run_wave(port, pid, profile, rate, seconds, group, seed):
    ctl = Client(port)
    api = Client(port)
    assert ctl.run('FLUSHALL', 'SYNC') == b'OK'
    assert ctl.run('PING') == b'PONG'
    rng = random.Random(seed)
    n = rate * seconds
    assert seconds % 3 == 0
    width = seconds // 3
    keys = [[f'c{w}:{i}'.encode() for i in range(group)] for w in range(3)]
    hot = [f'hot:{i}'.encode() for i in range(128)]
    hvalue = [PAYLOAD] * len(hot)
    for pool in [hot, *keys]:
        ctl.pipe([command('SET', k, PAYLOAD) for k in pool], lambda idx, v: v == b'OK')
    plan = []
    for i in range(n):
        w = min(2, i // (width * rate))
        roll = rng.randrange(100)
        if roll < 20:
            j = rng.randrange(group)
            plan.append(('cold', w, j, None, command('GET', keys[w][j])))
        else:
            j = rng.randrange(8) if rng.randrange(100) < 90 else rng.randrange(len(hot))
            if roll < 35:
                val = i.to_bytes(8, 'big') + PAYLOAD[8:]
                plan.append(('put', w, j, val, command('SET', hot[j], val)))
            else:
                plan.append(('hit', w, j, None, command('GET', hot[j])))
    epoch_ms = time.time_ns() // 1_000_000 + 3000
    prev_real = time.time_ns()
    epoch = mono() + epoch_ms * 1_000_000 - prev_real
    def expiry(w, j):
        center = epoch_ms + (w * width + width // 2) * 1000
        return center + ((j * 1000 // group) - 500 if profile == 'spread' else 0)
    if profile != 'noexpiry':
        for w in range(3):
            ctl.pipe([command('PEXPIREAT', k, expiry(w, j)) for j, k in enumerate(keys[w])],
                     lambda idx, v: v == 1)
    assert mono() < epoch - S // 3, 'setup encroached on measured interval'
    q = SimpleQueue()
    rows, mem_series, errors = [], [], []
    counts = Counter()
    stop = threading.Event()
    baseline = stats(ctl)
    def sample():
        while not stop.is_set():
            mem_series.append((mono()-epoch, mem(os.getpid()), mem(pid)))
            stop.wait(.25)
    def consume():
        try:
            for idx in range(n):
                enq = q.get()
                tag, w, j, val, cmd = plan[idx]
                lower = time.time_ns() // 1_000_000
                start = mono()
                api.sock.sendall(cmd)
                got = api.read()
                end = mono()
                upper = time.time_ns() // 1_000_000
                if tag == 'cold':
                    due_ms = expiry(w, j)
                    if profile == 'noexpiry' or upper < due_ms:
                        assert got == PAYLOAD, (idx, got, lower, upper, due_ms)
                        counts['proved_live'] += 1
                    elif lower > due_ms:
                        assert got is None, (idx, got, lower, upper, due_ms)
                        counts['proved_expired'] += 1
                    else:
                        assert got in (PAYLOAD, None)
                        counts['deadline_straddles'] += 1
                elif tag == 'put':
                    assert got == b'OK'
                    hvalue[j] = val
                else:
                    assert got == hvalue[j]
                rows.append((epoch + idx * S // rate, enq, start, end))
        except BaseException as err:
            errors.append(repr(err))
    wt = threading.Thread(target=consume)
    wt.start()
    waiter = max(0, (epoch - mono()) / S - .003)
    time.sleep(waiter)
    # All setup traffic and warm PING are drained before CPU snapshots.
    srv0 = server_ticks(pid)
    cli0 = cpuclock()
    snap = mono()
    mt = threading.Thread(target=sample)
    mt.start()
    for idx in range(n):
        due = epoch + idx * S // rate
        left = due - mono()
        if left > 0:
            time.sleep(left / S)
        # Admission timestamp immediately precedes put; includes put and worker scheduling in FIFO time.
        q.put(mono())
    wt.join()
    end = mono()
    srv1 = server_ticks(pid)
    cli1 = cpuclock()
    stop.set()
    mt.join()
    assert not errors and len(rows) == n, errors
    sm = os.sysconf('SC_CLK_TCK')
    deadline = epoch + seconds * S
    after_stats = stats(ctl)
    resident_before_oracle = ctl.run('DBSIZE')
    for w in range(3):
        expect = PAYLOAD if profile == 'noexpiry' else None
        ctl.pipe([command('GET', k) for k in keys[w]], lambda idx, v: v == expect)
    ctl.pipe([command('GET', k) for k in hot], lambda idx, v: v == hvalue[idx])
    assert ctl.run('DBSIZE') == len(hot) + (3 * group if profile == 'noexpiry' else 0)
    ctl.close()
    api.close()
    whole = phases(rows, 0, n)
    seconds_rows = []
    for sec in range(seconds):
        item = phases(rows, sec * rate, (sec + 1) * rate)
        boundary = epoch + (sec + 1) * S
        import bisect
        # Completion order is FIFO and sorted. Count rows completed by each fixed wall boundary.
        item['debt_at_end'] = (sec + 1) * rate - bisect.bisect_right(rows, boundary, key=lambda row:row[3])
        item['second'] = sec
        seconds_rows.append(item)
    # Exact first local threshold crossing per episode plus the longest episode on each phase.
    by_stage = Counter()
    examples = {}
    prev_end = epoch
    active = False
    for idx,(due,enq,start,fin) in enumerate(rows):
        if fin - due <= 50_000:
            active = False
        elif not active:
            ordered = [('previous_completion',prev_end), ('producer',enq), ('fifo_dispatch',start), ('rtt',fin)]
            stage = next(name for name,t in ordered if t - due > 50_000)
            by_stage[stage] += 1
            total = fin - due
            if stage not in examples or total > examples[stage]['scheduled_ns']:
                examples[stage] = {'i':idx,'scheduled_ns':total,'relative_ns':[prev_end-epoch,due-epoch,enq-epoch,start-epoch,fin-epoch]}
            active = True
        prev_end = fin
    return {'profile':profile, 'seed':seed, 'rate':rate, 'seconds':seconds, 'group_per_wave':group,
            'waves':3, 'target_epoch_unix_ms':epoch_ms,'start_mono_ns':epoch, 'first_due_minus_cpu_snapshot_ns':epoch - snap,
            'actual_last_completion_from_epoch_ns': rows[-1][3]-epoch, 'controller_drained_from_epoch_ns':end-epoch,
            'completed_by_cutoff':sum(e[3] <= deadline for e in rows),'cpu_process_client_ns':cli1-cli0,
            'cpu_process_server_ticks':srv1-srv0,'ticks_per_second':sm,'both_cpu_ns_per_op':((cli1-cli0)+(srv1-srv0)*S/sm)/n,
            'resources_time_from_epoch_ns_client_server':mem_series, 'rtt_semantics':'one complete RESP2 send/read reply, includes server, loopback and caller scheduling',
            'overall':whole,'windows':seconds_rows,'threshold50us_local_onset':dict(by_stage),'examples':examples,
            'expiry_read_oracle':dict(counts),'fully_checked_end_keys':len(hot) + 3 * group,
            'resident_dbsize_before_full_oracle': resident_before_oracle,
            'server_counter_delta_before_oracle':{k:after_stats[k]-v for k,v in baseline.items()},
            'request_shape':'20% expiry group GET; 15% hot SET and 65% hot GET; 90% of hot-key traffic in 8 of 128 keys',
            'ttl_profile':'same absolute deadline within each cohort or spread across 1000ms; 3 disjoint cohorts'}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('binary',type=Path)
    ap.add_argument('out',type=Path)
    ap.add_argument('--sequence',default='sync,spread')
    ap.add_argument('--rate',type=int,default=8000)
    ap.add_argument('--seconds',type=int,default=15)
    ap.add_argument('--group',type=int,default=8192)
    ap.add_argument('--seed',type=int,default=51051)
    ap.add_argument('--client-cpu',type=int,default=7)
    ap.add_argument('--server-cpu',type=int,default=8)
    args = ap.parse_args()
    for profile in args.sequence.split(','):
        assert profile in ('sync','spread','noexpiry')
    os.sched_setaffinity(0, {args.client_cpu})
    binary = str(args.binary.resolve())
    args.out.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='u51-resp-') as d, socket.socket() as probe:
        probe.bind(('127.0.0.1',0))
        port = probe.getsockname()[1]
        probe.close()
        argv = ['taskset', '-c', str(args.server_cpu), binary, '--port', str(port), '--bind','127.0.0.1',
                '--dir', d, '--save','','--appendonly','no', '--daemonize','no']
        with open(Path(d)/'server.log','w+') as log:
            p = subprocess.Popen(argv, stdout=log, stderr=log)
            try:
                for i in range(200):
                    if p.poll() is not None:
                        log.seek(0)
                        raise RuntimeError(log.read())
                    try:
                        c = Client(port)
                        if c.run('PING') == b'PONG':
                            # Verify that the private loopback endpoint is actually our child.
                            assert b'process_id:'+str(p.pid).encode()+b'\r\n' in c.run('INFO','server')
                            c.close()
                            break
                    except OSError:
                        time.sleep(.03)
                else:
                    raise RuntimeError('server startup timed out')
                receipt = {'binary_sha256':hashlib.file_digest(open(binary,'rb'),'sha256').hexdigest(),
                           'version':subprocess.check_output([binary,'--version'],text=True).strip(),
                           'arguments':argv,'client_cpu':args.client_cpu,'server_cpu':args.server_cpu,
                           'cpu_affinity':sorted(os.sched_getaffinity(0)),'python':os.sys.version}
                for ix, profile in enumerate(args.sequence.split(',')):
                    row = run_wave(port,p.pid,profile,args.rate,args.seconds,args.group,args.seed)
                    row['receipt'] = receipt
                    dest = args.out / f'{ix}-{profile}.json'
                    dest.write_text(json.dumps(row,separators=(',',':'))+'\n')
                    print(dest, 'RTT', row['overall']['rtt_ns'], 'scheduled', row['overall']['scheduled_completion_ns'], flush=True)
            finally:
                p.terminate()
                p.wait(timeout=10)

if __name__ == '__main__':
    main()

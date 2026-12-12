"""H 18ac31ce window protocol; CPU masks and outer-process deadline are explicit.

The frozen Rust client still owns preseed, four warm cycles, measured RESP
validation and the final full-key check. Its source is copied byte for byte.
This child intentionally keeps H's blocking ready/elapsed reads: screen.py
bounds the entire process group, including a stranded client Barrier.
"""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import time

panel = [('get', 16, 16, 64, 120), ('set', 16, 16, 64, 80),
         ('mget', 16, 16, 64, 45), ('mix', 16, 16, 64, 100),
         ('get', 64, 16, 4096, 10), ('get', 1, 1, 64, 6),
         ('ping', 16, 16, 64, 120), ('miss', 16, 16, 64, 120)]


def snap(pid):
    return time.clock_gettime_ns((-pid - 1) * 8 + 2)


def memory(pid):
    return {s.split(':')[0]: int(s.split()[1])
            for s in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
            if s.startswith(('Rss:', 'Pss:', 'Pss_Anon:', 'Pss_File:'))}


def sched(cpus):
    names = {f'cpu{cpu}' for cpu in cpus}
    result = {s.split()[0]: int(s.split()[8])
              for s in Path('/proc/stat').read_text().splitlines()
              if s.split()[0] in names}
    if set(result) != names:
        raise RuntimeError('a planned CPU disappeared from /proc/stat')
    return result


def placement(pid, expected):
    if set(os.sched_getaffinity(pid)) != set(expected):
        raise RuntimeError('the role leader no longer has its complete frozen CPU mask')
    masks = [set(os.sched_getaffinity(int(task.name)))
             for task in Path(f'/proc/{pid}/task').iterdir()]
    if not masks or any(not mask or not mask <= set(expected) for mask in masks):
        raise RuntimeError('actual thread placement escaped its frozen role mask')
    return {'threads_checked': len(masks), 'union': sorted(set().union(*masks))}


def run(request):
    arm, r, index = request['arm'], request['round'], request['cell']
    op, p, n, size, blocks = panel[index]
    count = blocks * (2560 // p) * request['scale']
    work = n * p * count
    server_cpus, client_cpus = request['server_cpus'], request['client_cpus']
    phase_path = Path(request['phase_file'])
    os.sched_setaffinity(0, request['controller_cpus'] or client_cpus)
    if set(os.sched_getaffinity(0)) != set(request['controller_cpus'] or client_cpus):
        raise RuntimeError('window coordinator placement was silently reduced')

    def phase(name, **extra):
        pending = phase_path.with_suffix('.writing')
        pending.write_text(json.dumps({'phase': name, 'monotonic_ns': time.monotonic_ns(), **extra}) + '\n')
        pending.replace(phase_path)

    phase('server_start')
    server = sp.Popen([request['server'], '127.0.0.1:0', '128'],
                      stdout=sp.PIPE, text=True,
                      preexec_fn=lambda: os.sched_setaffinity(0, server_cpus))
    try:
        phase('server_address', server_pid=server.pid)
        address = server.stdout.readline().strip()
        if not address.startswith('127.0.0.1:'):
            raise RuntimeError('server did not announce a loopback address: ' + repr(address[:160]))
        client = sp.Popen([request['client'], address, op, str(p), str(n), str(count), str(size)],
                          stdin=sp.PIPE, stdout=sp.PIPE, text=True,
                          preexec_fn=lambda: os.sched_setaffinity(0, client_cpus))
        try:
            phase('preseed_and_warmup', server_pid=server.pid, client_pid=client.pid)
            if client.stdout.readline().strip() != 'ready':
                raise RuntimeError('client did not complete preseed and warmup')
            actual_placement = {'server': placement(server.pid, server_cpus),
                                'client': placement(client.pid, client_cpus)}
            for process, binary in [(server, request['server']), (client, request['client'])]:
                if not os.path.samefile(f'/proc/{process.pid}/exe', binary):
                    raise RuntimeError('executed file differs from its frozen ELF')
            before = memory(server.pid)
            phase('measurement', server_pid=server.pid, client_pid=client.pid)
            steal_before = sched(server_cpus + client_cpus)
            client_cpu = snap(client.pid)
            server_cpu = snap(server.pid)
            client.stdin.write('go\n')
            client.stdin.flush()
            elapsed = int(client.stdout.readline())
            server_cpu = snap(server.pid) - server_cpu
            client_cpu = snap(client.pid) - client_cpu
            steal_after = sched(server_cpus + client_cpus)
            end = memory(server.pid)
            phase('final_key_check', elapsed_ns=elapsed, server_cpu_ns=server_cpu,
                  client_cpu_ns=client_cpu)
            line = client.communicate('check\n', timeout=20)[0]
            if client.returncode != 0 or server.poll() is not None:
                raise RuntimeError('client validation failed or server exited')
            quantiles = list(map(int, line.split()))
            if len(quantiles) != 4 or elapsed <= 0 or min(server_cpu, client_cpu, end['Pss']) <= 0:
                raise RuntimeError('invalid timing/counter response')
            if quantiles != sorted(quantiles) or min(quantiles) <= 0:
                raise RuntimeError('invalid pipeline-batch quantiles')
            steal = {cpu: steal_after[cpu] - value for cpu, value in steal_before.items()}
            if min(steal.values()) < 0:
                raise RuntimeError('steal counter moved backwards')
            record = dict(arm=arm, r=r, cell=index, op=op, p=p, n=n, size=size,
                          count_per_client=count, batch_samples=n * count, work=work,
                          ns=elapsed, server_cpu_ns=server_cpu, client_cpu_ns=client_cpu,
                          qps=1e9 * work / elapsed, cpu=server_cpu / work,
                          cli=client_cpu / work, total_cpu=(server_cpu + client_cpu) / work,
                          cores=server_cpu / elapsed, client_cores=client_cpu / elapsed,
                          client_headroom_pct=100 * (1 - client_cpu / elapsed / len(client_cpus)),
                          p50=quantiles[0], p95=quantiles[1], p99=quantiles[2], p999=quantiles[3],
                          pss=end['Pss'], rss=end['Rss'], anon=end.get('Pss_Anon'),
                          file=end.get('Pss_File'), warm_pss=before['Pss'],
                          memory_before=before, memory_after=end, placement=actual_placement,
                          steal_before=steal_before, steal_after=steal_after,
                          server_steal_ticks=sum(steal[f'cpu{cpu}'] for cpu in server_cpus),
                          client_steal_ticks=sum(steal[f'cpu{cpu}'] for cpu in client_cpus),
                          server_pid=server.pid, client_pid=client.pid)
            phase('cleanup')
        finally:
            if client.poll() is None:
                client.kill()
            client.wait()
    finally:
        if server.poll() is None:
            server.terminate()
        server.wait(timeout=5)
    phase('finished')
    print(json.dumps(record, sort_keys=True), flush=True)


if __name__ == '__main__':
    run(json.loads(Path(sys.argv[1]).read_text()))

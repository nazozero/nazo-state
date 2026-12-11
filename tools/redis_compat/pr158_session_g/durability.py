"""Short, untimed acknowledged-state controls; separate from performance cells."""
import argparse
import contextlib
import fcntl
import importlib.util
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('g_runner', HERE / 'run.py')
g = importlib.util.module_from_spec(spec)
spec.loader.exec_module(g)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--manifest', required=True, type=Path)
    p.add_argument('--output', required=True, type=Path)
    p.add_argument('--storage', required=True, type=Path)
    p.add_argument('--server-cpus', required=True, type=g.base.cpu_set)
    p.add_argument('--client-cpus', required=True, type=g.base.cpu_set)
    p.add_argument('--surfaces', nargs='+', choices=['native', 'commands', 'tcp'], default=['native', 'commands', 'tcp'])
    p.add_argument('--modes', nargs='+', choices=['write', 'sync'], default=['write', 'sync'])
    p.add_argument('--budget-seconds', type=int, default=30)
    p.add_argument('--lock', type=Path, help='omit only when the parent already owns the agreed lock')
    a = p.parse_args()
    if a.budget_seconds <= 0:
        p.error('budget must be positive')
    manifest = json.loads(a.manifest.read_text())
    if not manifest.get('complete') or manifest.get('driver_source_sha256') != g.base.digest(HERE / 'driver.rs'):
        p.error('completed manifest must describe this exact driver source')
    a.output = a.output.resolve(); a.output.mkdir(parents=True, exist_ok=False)
    a.storage = a.storage.resolve(); a.storage.mkdir(parents=True, exist_ok=True)
    lease = a.lock.open('a') if a.lock else None
    if lease:
        os.set_inheritable(lease.fileno(), False)
        fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
    report = dict(not_performance=True, manifest=manifest, cases=[],
                  control_source_sha256=g.base.digest(Path(__file__)),
                  started_at_utc=time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
                  power_loss_proof=False)
    def save():
        (a.output / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    deadline = time.monotonic() + a.budget_seconds
    def timed_out(_signal, _frame):
        raise TimeoutError('declared correctness window exhausted')
    previous_handler = signal.signal(signal.SIGALRM, timed_out)
    signal.alarm(a.budget_seconds)
    try:
        for surface in a.surfaces:
            tcp = surface == 'tcp'
            driver = g.verify_binary(manifest, 'wire-driver' if tcp else
                'native-driver' if surface == 'native' else 'commands-driver')
            server = g.verify_binary(manifest, 'server') if tcp else None
            cores = a.client_cpus if tcp else a.server_cpus
            for mode in a.modes:
                receipt = a.output / f'{surface}-{mode}'; receipt.mkdir()
                case = dict(surface=surface, mode=mode, not_performance=True, invocations=[])
                report['cases'].append(case); save()
                with tempfile.TemporaryDirectory(prefix='g-ack-control-', dir=a.storage) as tmp:
                    directory = Path(tmp)
                    try:
                        for phase in ('setup', 'verify'):
                            snapshot = receipt / f'{phase}.snapshot'
                            env = dict(os.environ, SNAPSHOT_PATH=str(snapshot))
                            context = (g.base.server(server, mode, a.server_cpus, directory, 1)
                                if tcp else contextlib.nullcontext((None, None, mode)))
                            with context as (port, _, _):
                                command = [str(driver), 'tcp' if tcp else mode,
                                    str(port) if tcp else str(directory), 'durability-' + phase, '0']
                                invocation = dict(phase=phase, command=command)
                                case['invocations'].append(invocation); save()
                                result = subprocess.run(command, env=env, capture_output=True, text=True,
                                    timeout=max(0.1, deadline - time.monotonic()), close_fds=True,
                                    preexec_fn=lambda: os.sched_setaffinity(0, cores))
                                invocation.update(exit_code=result.returncode, stdout=result.stdout, stderr=result.stderr)
                                save()
                                if result.returncode:
                                    raise RuntimeError(f'{surface}/{mode}/{phase}: driver failed')
                                row = json.loads(result.stdout)
                                if not row.get('durability_control') or not row.get('not_performance'):
                                    raise ValueError('wrong control reply')
                                invocation['result'] = row
                            if (directory / 'server.log').exists():
                                shutil.copy2(directory / 'server.log', receipt / f'{phase}.server.log')
                            if not (directory / 'state.wal').exists():
                                raise ValueError('ordinary native WAL is absent')
                            invocation['snapshot_sha256'] = g.base.digest(snapshot)
                            invocation['snapshot_bytes'] = snapshot.stat().st_size
                            save()
                        before, after = (item['result'] for item in case['invocations'])
                        for key in ('series_samples_verified', 'topk_count_verified', 'kv_tail_verified',
                                    'visible_checksum', 'snapshot_checksum', 'snapshot_format'):
                            if before[key] != after[key]:
                                raise ValueError(f'reopened {key} differs')
                        if (receipt / 'setup.snapshot').read_bytes() != (receipt / 'verify.snapshot').read_bytes():
                            raise ValueError('reopened sketch snapshot bytes differ')
                        case.update(passed=True, snapshot_bytes_exact=True,
                            rng_encoding_verified=surface == 'native',
                            reopen_kind='server SIGKILL then reopen' if tcp else 'normal driver exit then reopen')
                        save()
                    except BaseException:
                        shutil.copytree(directory, receipt / 'failed-state', dirs_exist_ok=True)
                        raise
        report['passed'] = True
    except BaseException as error:
        report.update(passed=False, error_type=type(error).__name__, error=str(error))
        raise
    finally:
        signal.alarm(0); signal.signal(signal.SIGALRM, previous_handler)
        report['finished_at_utc'] = time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()); save()
        if lease:
            fcntl.flock(lease, fcntl.LOCK_UN); lease.close()
    print(json.dumps(dict(passed=True, not_performance=True, cases=len(report['cases']))))


if __name__ == '__main__':
    main()

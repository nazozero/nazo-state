"""TCP launcher with an explicit connection budget; no timing-loop changes."""
import contextlib
import json
import os
from pathlib import Path
import selectors
import shutil
import socket
import subprocess
import time


def save(path, value):
    pending = path.with_name(path.name + '.pending')
    pending.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
    pending.replace(path)


@contextlib.contextmanager
def server(binary, mode, cores, directory, clients, evidence):
    # The CLI positional argument is MAXCLIENTS, not an I/O worker count.
    # One spare slot covers the original connect/close readiness probe until
    # its server-side EOF has retired. All measured clients remain concurrent.
    limit = max(clients + 1, len(cores))
    effective = mode if mode == 'memory' or clients == 1 else mode + '-group'
    command = [str(binary), '127.0.0.1:0', str(limit)]
    if mode != 'memory':
        command += [str(directory), effective]
    evidence = Path(evidence)
    stdout_path = evidence.with_suffix('.stdout.log')
    stderr_path = evidence.with_suffix('.stderr.log')
    record = dict(schema='pr158-explicit-connection-launch-r2', command=command,
                  connection_limit=limit, measured_clients=clients,
                  readiness_probe_headroom=1, service_affinity=list(cores),
                  requested_mode=mode, effective_mode=effective,
                  started_unix=time.time(), spawn_attempted=False, pid=None,
                  startup_ready=False, body_returned=False, failure=None,
                  stdout_path=str(stdout_path), stderr_path=str(stderr_path),
                  cleanup=dict(waited=False, kill_requested=False), complete=False)
    child = None
    with (directory / 'server.log').open('w') as log, stdout_path.open('wb') as stdout:
        try:
            record['spawn_attempted'] = True
            save(evidence, record)
            child = subprocess.Popen(command, cwd=directory, stdout=subprocess.PIPE,
                                     stderr=log,
                                     preexec_fn=lambda: os.sched_setaffinity(0, cores))
            record['pid'] = child.pid
            try:
                record['observed_leader_affinity'] = sorted(os.sched_getaffinity(child.pid))
            except ProcessLookupError:
                record['observed_leader_affinity'] = None
            save(evidence, record)
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                if not selector.select(90):
                    raise TimeoutError('server startup')
            line = child.stdout.readline()
            stdout.write(line)
            stdout.flush()
            record['first_stdout_line'] = line.decode('utf-8', errors='replace')
            record['startup_exit_code'] = child.poll()
            if record['startup_exit_code'] is not None:
                raise RuntimeError('server exited during startup: ' +
                                   str(record['startup_exit_code']))
            port = int(line.decode('utf-8').strip().rsplit(':', 1)[1])
            with socket.create_connection(('127.0.0.1', port), timeout=5):
                pass
            record['port'] = port
            record['startup_ready'] = True
            record['readiness_kind'] = 'original TCP connect/close; no Lua call'
            record['ready_unix'] = time.time()
            save(evidence, record)
            yield port, child.pid, effective
            record['body_returned'] = True
        except BaseException as error:
            record['failure'] = dict(type=type(error).__name__, message=str(error))
            raise
        finally:
            try:
                if child is not None:
                    before = child.poll()
                    record['exit_code_before_server_cleanup'] = before
                    record['cleanup']['observed_unix'] = time.time()
                    if before is None:
                        record['cleanup']['kill_requested'] = True
                        child.kill()
                    child.wait()
                    record['cleanup']['waited'] = True
                    record['exit_code_after_wait'] = child.returncode
                    # Preserve all buffered stdout without waiting on an
                    # inherited pipe after the owned server has been reaped.
                    os.set_blocking(child.stdout.fileno(), False)
                    record['stdout_eof_after_wait'] = False
                    while True:
                        chunk = child.stdout.read(65536)
                        if chunk is None:
                            break
                        if not chunk:
                            record['stdout_eof_after_wait'] = True
                            break
                        stdout.write(chunk)
                    child.stdout.close()
                    if record['body_returned'] and before is not None:
                        record['failure'] = dict(type='RuntimeError',
                            message='server exited before planned harness cleanup: ' + str(before))
            finally:
                log.flush()
                stdout.flush()
                shutil.copy2(directory / 'server.log', stderr_path)
                record['ended_unix'] = time.time()
                record['complete'] = (record['body_returned']
                                      and record['cleanup']['waited']
                                      and record['failure'] is None)
                save(evidence, record)
            if record['body_returned'] and record['failure'] is not None:
                raise RuntimeError(record['failure']['message'])

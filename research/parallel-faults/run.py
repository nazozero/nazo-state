#!/usr/bin/env python3
"""Real synchronous I/O with deterministic delayed-return/errno schedules."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import selectors
import subprocess
import time

HERE = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--binary', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--modes', default='reverse,error-race,write-short,write-eintr,write-zero,write-eio,sync-eio')
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    binary = args.binary.resolve()
    library = out / 'interpose.so'
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        command = ['cc', '-std=c11', '-O2', '-shared', '-fPIC', '-Wall', '-Wextra', '-Werror',
                   str(HERE / 'interpose.c'), '-o', str(library)]
        subprocess.run(command, check=True)
        identity = dict(binary=str(binary), binary_sha256=digest(binary),
                        controller_sha256=digest(HERE / 'interpose.c'),
                        runner_sha256=digest(Path(__file__)), library_sha256=digest(library),
                        coordination_lock=str(args.lock),
                        compile_command=command, power_loss_test=False,
                        error_scope='synthetic errno after real fsync, or synthetic partial write/error')
        (out / 'identity.json').write_text(json.dumps(identity, indent=2))
        results = []
        for mode in args.modes.split(','):
            folder = out / mode
            folder.mkdir()
            env = dict(os.environ, LD_PRELOAD=str(library), NAZO_PARALLEL_FAULT_ROOT=str(folder),
                       NAZO_PARALLEL_FAULT_MODE=mode)
            cmd = [str(binary), '--ignored', '--exact', 'parallel_fault_actor', '--nocapture', '--test-threads=1']
            receipt = dict(mode=mode, argv=cmd, start_utc_ns=time.time_ns())
            lines = []
            released = False
            child = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                     bufsize=0)
            selector = selectors.DefaultSelector()
            selector.register(child.stdout, selectors.EVENT_READ)
            deadline = time.monotonic() + 45
            pending = ''
            try:
                while selector.get_map():
                    if time.monotonic() > deadline:
                        raise TimeoutError(f'{mode} actor did not finish')
                    for key, _ in selector.select(timeout=0.25):
                        chunk = os.read(key.fileobj.fileno(), 65536)
                        if not chunk:
                            selector.unregister(key.fileobj)
                            if pending:
                                lines.append(pending)
                                pending = ''
                            break
                        pending += chunk.decode(errors='replace')
                        while '\n' in pending:
                            line, pending = pending.split('\n', 1)
                            lines.append(line + '\n')
                            if 'B_ACK_WHILE_A_HELD' in line:
                                assert not released
                                assert (folder / 'first-sync-held').exists()
                                receipt['independent_ack_observed_ns'] = time.time_ns()
                                (folder / 'release-first').touch()
                                receipt['first_sync_released_ns'] = time.time_ns()
                                released = True
                receipt['returncode'] = child.wait(timeout=5)
                receipt['passed'] = receipt['returncode'] == 0
                if mode in ('reverse', 'error-race'):
                    receipt['passed'] &= released
                if mode == 'error-race':
                    receipt['passed'] &= (folder / 'delayed-eio-hit').exists()
                if mode.startswith('write-') or mode == 'sync-eio':
                    receipt['passed'] &= (folder / (mode + '-hit')).exists()
                if not receipt['passed']:
                    raise AssertionError(f'{mode} failed; see retained stdout and receipt')
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait()
                receipt['end_utc_ns'] = time.time_ns()
                receipt.setdefault('returncode', child.returncode)
                (folder / 'stdout.txt').write_text(''.join(lines))
                (folder / 'receipt.json').write_text(json.dumps(receipt, indent=2))
                selector.close()
            results.append(receipt)
            print(json.dumps(receipt), flush=True)
        (out / 'results.json').write_text(json.dumps(results, indent=2))


if __name__ == '__main__':
    main()

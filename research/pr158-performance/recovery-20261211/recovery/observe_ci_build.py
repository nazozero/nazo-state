"""Observe the unchanged CI builder without wrapping or modifying rustc."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import resource
import shutil
import subprocess
import time

ROOT = Path('/workspace/scratch/9b095fa4a08b')
BUILDER = ROOT / 'nazo-state/tools/redis_compat/pr158_performance/build.py'
TARGET = ROOT / 'release-target'

def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], text=True).strip()

def descendants(parent):
    rows = {}
    for entry in Path('/proc').iterdir():
        if not entry.name.isdigit():
            continue
        try:
            fields = (entry / 'stat').read_text().rsplit(')', 1)[1].split()
            rows[int(entry.name)] = int(fields[1])
        except (OSError, ValueError, IndexError):
            continue
    result = {parent}
    while True:
        found = {pid for pid, ppid in rows.items() if ppid in result}
        if found <= result:
            return sorted(result)
        result |= found

def process(pid):
    p = Path('/proc') / str(pid)
    try:
        argv = [value.decode(errors='replace') for value in (p / 'cmdline').read_bytes().split(b'\0') if value]
        status = {}
        for row in (p / 'status').read_text().splitlines():
            key, _, value = row.partition(':')
            if key in ('Name', 'State', 'VmRSS', 'VmHWM', 'Threads'):
                status[key] = value.strip()
        return {'pid': pid, 'argv': argv, 'status': status}
    except OSError:
        return None

def memory():
    return {row.split(':')[0]: row.split(':', 1)[1].strip()
            for row in Path('/proc/meminfo').read_text().splitlines()
            if row.startswith(('MemTotal:', 'MemAvailable:', 'SwapFree:'))}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--label', required=True)
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--head', required=True)
    parser.add_argument('--embedded-commands', action='store_true')
    parser.add_argument('--native-only', action='store_true')
    args = parser.parse_args()
    assert args.label.replace('-', '').replace('_', '').isalnum()
    assert not (args.embedded_commands and args.native_only)
    repo = args.repo.resolve()
    assert git(repo, 'rev-parse', 'HEAD') == args.head
    assert not git(repo, 'status', '--porcelain')
    assert digest(BUILDER) == '21816fbe1904027e83638501e376e941291fa3e62acb310d796f9e7b94d6921b'
    assert digest(BUILDER.parent / 'driver.rs') == '3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6'
    validation = ROOT / 'validation'
    validation.mkdir(exist_ok=True)
    out = validation / (args.label + '-ci')
    receipt = validation / (args.label + '-build-observation.json')
    argv_path = validation / (args.label + '-rustc-argv.json')
    resource_path = validation / (args.label + '-build-resources.jsonl')
    assert not out.exists() and not receipt.exists() and not argv_path.exists() and not resource_path.exists()
    command = ['python3', str(BUILDER), '--repo', str(repo), '--output', str(out),
               '--target-dir', str(TARGET), '--profile', 'ci-release', '--jobs', '1']
    if args.embedded_commands:
        command += ['--embedded-commands']
    if args.native_only:
        command += ['--native-only']
    env = os.environ.copy()
    env['CARGO_TARGET_DIR'] = str(TARGET)
    clean = ['cargo', 'clean', '--release', '--offline', '--locked', '-p', 'nazo-linux-io']
    with (validation / (args.label + '-nio-clean.log')).open('x') as log:
        result = subprocess.run(clean, cwd=repo, env=env, stdout=log, stderr=log)
    assert result.returncode == 0
    observation = {'head': args.head, 'tree': git(repo, 'rev-parse', 'HEAD^{tree}'),
                   'repo': str(repo), 'command': command, 'nio_clean_command': clean,
                   'builder_sha256': digest(BUILDER), 'observer_sha256': digest(__file__),
                   'start_unix': time.time(), 'disk_before_free': shutil.disk_usage(ROOT).free,
                   'memory_before': memory(), 'status': 'started', 'complete': False,
                   'compiler_wrapper': None, 'timing_loads_permitted': False}
    receipt.write_text(json.dumps(observation, indent=2) + '\n')
    started = time.monotonic()
    seen = {}
    next_resource = 0
    with (validation / (args.label + '-build.log')).open('x') as log, resource_path.open('x') as resources:
        child = subprocess.Popen(command, cwd=repo, env=env, stdout=log, stderr=log)
        observation['builder_pid'] = child.pid
        receipt.write_text(json.dumps(observation, indent=2) + '\n')
        print(json.dumps({'phase': 'started', 'head': args.head, 'pid': child.pid, 'out': str(out)}), flush=True)
        while child.poll() is None:
            active = [row for pid in descendants(child.pid) if (row := process(pid)) is not None]
            for row in active:
                argv = row['argv']
                if argv and Path(argv[0]).name == 'rustc':
                    key = str(row['pid']) + ':' + str(hash(tuple(argv)))
                    if key not in seen:
                        seen[key] = {'first_seen_seconds': time.monotonic() - started, **row}
                        argv_path.write_text(json.dumps(list(seen.values()), indent=2) + '\n')
            elapsed = time.monotonic() - started
            if elapsed >= next_resource:
                snapshot = {'elapsed_seconds': elapsed, 'disk_free': shutil.disk_usage(ROOT).free,
                            'memory': memory(), 'processes': [{'pid': row['pid'], 'program': row['argv'][0] if row['argv'] else '',
                                                            'status': row['status']} for row in active]}
                resources.write(json.dumps(snapshot) + '\n')
                resources.flush()
                next_resource = elapsed + 15
            time.sleep(0.25)
        code = child.wait()
    observation.update(exit_code=code, seconds=time.monotonic() - started,
                       max_child_rss_kib=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
                       disk_after_free=shutil.disk_usage(ROOT).free, memory_after=memory(),
                       complete=(code == 0 and (out / 'manifest.json').is_file()),
                       status='build_completed' if code == 0 else 'failed',
                       observed_rustc_processes=len(seen))
    if (out / 'manifest.json').exists():
        observation['manifest_sha256'] = digest(out / 'manifest.json')
    observation['source_still_clean'] = not git(repo, 'status', '--porcelain')
    observation['source_still_exact'] = git(repo, 'rev-parse', 'HEAD') == args.head
    receipt.write_text(json.dumps(observation, indent=2) + '\n')
    print(json.dumps(observation, indent=2), flush=True)
    raise SystemExit(code)

if __name__ == '__main__':
    main()

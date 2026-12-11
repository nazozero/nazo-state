#!/usr/bin/env python3
"""Serial historical CPU diagnostics from original normal CGU1 artifact ELFs."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import sys
import time
import traceback

from artifact import download, extract, sha
from owned import require, run_owned, save
from topology import topology

HERE = Path(__file__).resolve().parent


def file_identity(path):
    path = Path(path).resolve()
    info = path.stat()
    return dict(path=str(path), bytes=info.st_size, sha256=sha(path),
                device=info.st_dev, inode=info.st_ino, mtime_ns=info.st_mtime_ns)


def verify_sources():
    pins = json.loads((HERE / 'source-pins.json').read_text())
    for name, expected in pins['files'].items():
        path = HERE / name
        require(path.stat().st_size == expected['bytes'] and sha(path) == expected['sha256'],
                'frozen diagnostic helper identity changed: ' + name)
    return pins


def perf_binary():
    candidates = {}
    for path in Path('/usr/lib/linux-tools').glob('*/perf'):
        try:
            real = path.resolve(strict=True)
            with real.open('rb') as stream:
                is_elf = stream.read(4) == b'\x7fELF'
            if is_elf and os.access(real, os.X_OK):
                candidates[str(path)] = real
        except FileNotFoundError:
            continue
    require(candidates, 'no concrete linux-tools perf ELF installed')
    matching = '/usr/lib/linux-tools/' + platform.release() + '/perf'
    if matching in candidates:
        selected, reason = candidates[matching], 'installed uname release match'
    else:
        key = max(candidates, key=lambda name: tuple(int(x) for x in re.findall(r'\d+', name)))
        selected, reason = candidates[key], 'newest installed concrete tools ELF; no uname wrapper substitution'
    return selected, dict(selected=file_identity(selected), reason=reason,
                          candidate_paths={name: str(path) for name, path in candidates.items()},
                          retry_or_fallback=False,
                          note='Tool version may differ from the runner kernel. Real event/ACK/report capability '
                               'must succeed; no alternate tool/event/privilege fallback is allowed.')


def host_evidence(output, topology_info, perf_info):
    paths = ['/proc/cpuinfo', '/proc/meminfo', '/proc/version', '/proc/uptime', '/proc/self/cgroup',
             '/proc/sys/kernel/perf_event_paranoid', '/proc/sys/kernel/perf_event_max_sample_rate',
             '/proc/sys/kernel/perf_event_mlock_kb', '/proc/sys/kernel/yama/ptrace_scope',
             '/sys/devices/system/clocksource/clocksource0/current_clocksource', '/etc/os-release']
    files = {}
    for name in paths:
        path = Path(name)
        files[name] = path.read_text() if path.exists() else None
    clocks = {name: vars(time.get_clock_info(name)) for name in ('monotonic', 'perf_counter', 'process_time')}
    value = dict(uid=os.getuid(), gid=os.getgid(), uname=list(os.uname()), machine=platform.machine(),
                 Python=sys.version, executable=file_identity(sys.executable), clock_info=clocks,
                 monotonic_ns=time.monotonic_ns(), realtime_ns=time.time_ns(), files=files,
                 topology=topology_info, perf=perf_info,
                 physical_host_exclusivity_proven=False, environment_dumped=False)
    save(output / 'host.json', value)
    require(os.getuid() != 0, 'product and profiler must run as the ordinary user')
    require(files['/proc/sys/kernel/perf_event_paranoid'].strip() == '1', 'expected prospective paranoid=1 setup')
    require(clocks['monotonic']['implementation'] == 'clock_gettime(CLOCK_MONOTONIC)',
            'control timestamps need the same explicit monotonic clock as perf')


def compress_perf(stage):
    compressed = []
    for source in stage.rglob('perf.data'):
        raw_bytes, raw_sha = source.stat().st_size, sha(source)
        destination = source.with_name('perf.data.gz')
        with source.open('rb') as raw, destination.open('xb') as target:
            with gzip.GzipFile(filename='', mode='wb', fileobj=target, compresslevel=1, mtime=0) as encoded:
                shutil.copyfileobj(raw, encoded, length=1024 * 1024)
        digest, count = hashlib.sha256(), 0
        with gzip.open(destination, 'rb') as decoded:
            while data := decoded.read(1024 * 1024):
                digest.update(data)
                count += len(data)
        require(count == raw_bytes and digest.hexdigest() == raw_sha, 'perf data gzip roundtrip failed')
        compressed.append(dict(path=str(source.relative_to(stage)), bytes=raw_bytes, sha256=raw_sha,
                               gzip_path=str(destination.relative_to(stage)),
                               gzip_bytes=destination.stat().st_size, gzip_sha256=sha(destination),
                               roundtrip_verified=True))
        source.unlink()
    save(stage / 'perf-retention.json', dict(complete=True, files=compressed,
         scope='Compression begins only after the worker is reaped and the entire owned group is absent.'))


def publish_stage(private, public, stage):
    require(stage.get('runner', {}).get('quiescent'), 'refusing to archive unknown live writers')
    compress_perf(private)
    shutil.copytree(private, public)
    files = {}
    for path in sorted(public.rglob('*')):
        require(not path.is_symlink(), 'unexpected retained symlink')
        if path.is_file():
            files[str(path.relative_to(public))] = dict(bytes=path.stat().st_size, sha256=sha(path))
    save(public / 'inventory.json', dict(complete=True, files=files, quiescent_before_hash=True))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--private', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    args.private = args.private.resolve()
    args.output = args.output.resolve()
    args.private.mkdir(exist_ok=False)
    args.output.mkdir(exist_ok=True)
    (args.output / 'stages').mkdir(exist_ok=False)
    execution = dict(schema='pr158-historical-cpu-profile-ci-r4', complete=False, diagnostic_only=True,
                     stages=[], source_pins=None, failure=None, product_rebuilt=False,
                     accepted_performance_claim=False, started_unix=time.time())
    checkpoint = lambda: save(args.output / 'execution.json', execution)
    checkpoint()

    def stage_run(name, request, command_kind='cell', seconds=240):
        private = args.private / name
        private.mkdir()
        request_path = private / 'request.json'
        save(request_path, request)
        stage = dict(name=name, complete=False, archived=False, request=request)
        execution['stages'].append(stage)
        checkpoint()
        if command_kind == 'parser':
            command = [sys.executable, str(HERE / 'parser-fixtures.py'), str(private / 'parser-fixtures.json')]
        else:
            command = [sys.executable, str(HERE / 'cell.py'), '--request', str(request_path),
                       '--output', str(private / 'work')]
        try:
            run_owned(command, HERE, private, checkpoint, stage, time.monotonic() + seconds)
            stage['complete'] = True
        finally:
            if stage.get('runner', {}).get('quiescent'):
                publish_stage(private, args.output / 'stages' / name, stage)
                stage['archived'] = True
            else:
                stage['retention'] = 'Unproven process-group cleanup. Private raw left in place, not hashed or uploaded.'
            checkpoint()

    try:
        execution['source_pins'] = verify_sources()
        pins = json.loads((HERE / 'artifact-pins.json').read_text())
        plan = json.loads((HERE / 'plan.json').read_text())
        shutil.copyfile(HERE / 'artifact-pins.json', args.output / 'artifact-pins.json')
        shutil.copyfile(HERE / 'plan.json', args.output / 'plan.json')
        shutil.copyfile(HERE / 'README.md', args.output / 'README.md')
        artifact = args.private / 'original-artifact.zip'
        try:
            download(pins, artifact, args.output / 'download.json')
        finally:
            os.environ.pop('GITHUB_TOKEN', None)
            os.environ.pop('GH_TOKEN', None)
        manifests, imported = extract(pins, artifact, args.private / 'imported', args.output / 'import')
        execution['import'] = imported
        topology_info = topology()
        perf, perf_info = perf_binary()
        host_evidence(args.output, topology_info, perf_info)
        tools = {}
        for name in ('readelf', 'addr2line', 'ldd'):
            path = shutil.which(name)
            require(path is not None, 'missing required diagnostic tool: ' + name)
            tools[name] = str(Path(path).resolve())
        save(args.output / 'tools.json', {key: file_identity(path) for key, path in tools.items()})
        schedule = []
        for block in plan['blocks']:
            for case in plan['cases']:
                for role in block['roles']:
                    schedule.append(dict(index=len(schedule), block=block['id'], role=role, case=case))
        require(len(schedule) == plan['total_cells'] == 24, 'profile schedule differs')
        save(args.output / 'schedule-before-measurement.json', dict(schedule=schedule, topology=topology_info,
              complete=True, generated_before_any_product=True))
        stage_run('00-parser-fixtures', {}, command_kind='parser', seconds=30)
        stage_run('01-preflight', dict(kind='preflight', perf=str(perf), **tools,
                  **{'import': imported}), seconds=120)
        for item in schedule:
            name = f"{item['index'] + 2:02d}-b{item['block']}-{item['role']}-{item['case']['id']}"
            request = dict(kind='measurement', perf=str(perf), topology=topology_info,
                           manifest=manifests[item['role']], **{'import': imported}, **item)
            stage_run(name, request, seconds=plan['max_cell_wall_seconds'])
        require(len(execution['stages']) == 26 and all(s['complete'] and s['archived'] for s in execution['stages']),
                'not every planned diagnostic stage completed')
        execution['complete'] = True
    except BaseException as error:
        execution['failure'] = dict(type=type(error).__name__, message=str(error), traceback=traceback.format_exc())
    finally:
        os.environ.pop('GITHUB_TOKEN', None)
        os.environ.pop('GH_TOKEN', None)
        execution['ended_unix'] = time.time()
        execution['planned_profile_cells'] = 24
        execution['attempted_profile_cells'] = sum(s['request'].get('kind') == 'measurement' for s in execution['stages'])
        checkpoint()
    if not execution['complete']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()

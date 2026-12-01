#!/usr/bin/env python3
"""Prepare equal-ACK images and measure open/checkpoint in fresh child processes.

Without --execute this only prints the plan. Memory-observed open passes are
separate from primary timing passes; no result is a hot-operation throughput.
"""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import re
import selectors
import shutil
import statistics
import subprocess
import threading
import time

HERE = Path(__file__).resolve().parent


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(directory):
    files = []
    for path in sorted(directory.rglob('*')):
        if path.is_file():
            stat = path.stat()
            files.append(dict(path=str(path.relative_to(directory)), bytes=stat.st_size,
                              allocated_bytes=stat.st_blocks * 512))
    return dict(files=files, file_count=len(files),
                directory_count=1 + sum(p.is_dir() for p in directory.rglob('*')),
                bytes=sum(p['bytes'] for p in files),
                allocated_bytes=sum(p['allocated_bytes'] for p in files))


def warm(directory):
    # No global cache eviction, and no claim of physical cold-disk latency.
    for path in sorted(directory.rglob('*')):
        if path.is_file():
            with path.open('rb') as source:
                while source.read(1024 * 1024):
                    pass


def process_memory(pid):
    values = dict(monotonic_ns=time.monotonic_ns())
    for filename, allowed in [('smaps_rollup', {'Rss', 'Pss', 'Pss_Anon', 'Pss_File'}),
                              ('status', {'VmHWM', 'VmRSS'})]:
        for line in Path(f'/proc/{pid}/{filename}').read_text().splitlines():
            if ':' in line:
                key, tail = line.split(':', 1)
                if key in allowed:
                    values[key + '_kib'] = int(tail.split()[0])
    if 'Pss_kib' not in values or 'VmHWM_kib' not in values:
        raise RuntimeError('Linux smaps_rollup Pss and status VmHWM are required')
    return values


class Sampler:
    def __init__(self, pid, interval):
        self.pid, self.interval = pid, interval
        self.rows, self.error = [], None
        self.stop = threading.Event()
        self.thread = threading.Thread(target=self.loop)

    def sample(self):
        self.rows.append(process_memory(self.pid))

    def loop(self):
        try:
            while not self.stop.wait(self.interval):
                self.sample()
        except BaseException as error:
            self.error = error

    def begin(self):
        self.sample()
        self.thread.start()

    def finish(self):
        self.stop.set()
        self.thread.join()
        if self.error:
            raise self.error
        self.sample()
        gaps = [b['monotonic_ns'] - a['monotonic_ns'] for a, b in zip(self.rows, self.rows[1:])]
        return dict(sample_count=len(self.rows), requested_interval_ms=self.interval * 1000,
                    maximum_sample_gap_ns=max(gaps, default=0),
                    rss_before_kib=self.rows[0]['Rss_kib'],
                    pss_before_kib=self.rows[0]['Pss_kib'],
                    rss_kernel_hwm_before_kib=self.rows[0]['VmHWM_kib'],
                    rss_kernel_hwm_after_kib=self.rows[-1]['VmHWM_kib'],
                    rss_peak_sampled_kib=max(x['Rss_kib'] for x in self.rows),
                    pss_peak_sampled_kib=max(x['Pss_kib'] for x in self.rows),
                    rss_resident_after_open_kib=self.rows[-1]['Rss_kib'],
                    pss_resident_after_open_kib=self.rows[-1]['Pss_kib'],
                    pss_peak_is_sampled_lower_bound=True,
                    rss_hwm_includes_process_startup=True)


def validate_build(path, engine):
    receipt = json.loads(path.read_text())
    if not receipt['rustc'].startswith('rustc 1.100.0 '):
        raise RuntimeError(f'{path}: exact Rust 1.100.0 required')
    if engine not in receipt['engines']:
        raise RuntimeError(f'{path}: engine {engine} was not compiled')
    binary = Path(receipt['binary'])
    if sha(binary) != receipt['binary_sha256']:
        raise RuntimeError(f'{path}: binary hash changed')
    source = Path(receipt['source'])
    for relative, digest in receipt['source_files'].items():
        if sha(source / relative) != digest:
            raise RuntimeError(f'{path}: source changed since build: {relative}')
    return receipt


def command(binary, engine, phase, directory, case, args):
    return [str(binary), '--engine', engine, '--phase', phase,
            '--directory', str(directory), '--image', case['image'],
            '--acknowledged', str(case['acknowledged']), '--payload', str(case['payload']),
            '--keys', str(args.keys), '--callers', str(args.callers),
            '--shards', str(args.shards), '--seed', str(args.seed)]


def receive(child, expected, timeout):
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        if not selector.select(timeout):
            raise TimeoutError(f'probe did not emit {expected}')
        line = child.stdout.readline()
    if not line:
        raise RuntimeError(f'probe exited before {expected}; inspect retained stderr')
    event = json.loads(line)
    if event.get('event') != expected:
        raise RuntimeError(f'expected {expected}, got {event}')
    return event


def measured(command_line, directory, output, memory, args):
    output.mkdir()
    before = inventory(directory)
    if args.cache == 'warm':
        warm(directory)
    preexec = (lambda: os.sched_setaffinity(0, args.cpu_set)) if args.cpu_set else None
    receipt = dict(argv=command_line, start_utc_ns=time.time_ns(), files_before=before,
                   cache_policy=args.cache, memory_observation=memory,
                   primary_timing=not memory, process_is_fresh=True)
    sampler = None
    with (output / 'stderr.txt').open('w') as errors:
        child = subprocess.Popen(command_line, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=errors, text=True, bufsize=1, preexec_fn=preexec)
        try:
            receipt['ready'] = receive(child, 'ready', args.timeout)
            if memory:
                sampler = Sampler(child.pid, args.sample_ms / 1000)
                sampler.begin()
            child.stdin.write('GO\n')
            child.stdin.flush()
            receipt['done'] = receive(child, 'done', args.timeout)
            if sampler:
                receipt['memory'] = sampler.finish()
                (output / 'memory_samples.jsonl').write_text(
                    ''.join(json.dumps(row) + '\n' for row in sampler.rows))
                sampler = None
            child.stdin.write('VERIFY\n')
            child.stdin.flush()
            receipt['verified'] = receive(child, 'verified', args.timeout)
            receipt['returncode'] = child.wait(timeout=args.timeout)
            if receipt['returncode'] != 0:
                raise RuntimeError('probe returned failure after verification')
            receipt['files_after'] = inventory(directory)
            if receipt['ready']['phase'] == 'open' and receipt['files_after'] != before:
                raise RuntimeError('normal open unexpectedly changed prepared file sizes/names')
            receipt['passed'] = True
        finally:
            if sampler:
                sampler.stop.set()
                # begin() may fail on the initial /proc read before start().
                # Preserve that error rather than joining an unstarted thread.
                if sampler.thread.ident is not None:
                    sampler.thread.join()
            if child.poll() is None:
                child.kill()
                child.wait()
            receipt['end_utc_ns'] = time.time_ns()
            receipt.setdefault('returncode', child.returncode)
            receipt.setdefault('passed', False)
            (output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
    return receipt


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--variant', nargs=3, action='append', metavar=('LABEL', 'BUILD_JSON', 'ENGINE'), required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--acknowledged', default='4096,32768')
    ap.add_argument('--payloads', default='64,4096')
    ap.add_argument('--images', default='wal,snapshot')
    ap.add_argument('--keys', type=int, default=1024)
    ap.add_argument('--callers', type=int, default=4)
    ap.add_argument('--shards', type=int, default=256)
    ap.add_argument('--seed', type=int, default=49)
    ap.add_argument('--rounds', type=int, default=3)
    ap.add_argument('--sample-ms', type=float, default=1.0)
    ap.add_argument('--cache', choices=['warm', 'uncontrolled'], default='warm')
    ap.add_argument('--cpus', default='')
    ap.add_argument('--timeout', type=float, default=120)
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    ap.add_argument('--execute', action='store_true')
    args = ap.parse_args()
    labels = [v[0] for v in args.variant]
    if len(set(labels)) != len(labels) or any(not re.fullmatch(r'[A-Za-z0-9_-]+', x) for x in labels):
        raise ValueError('variant labels must be distinct simple names')
    args.cpu_set = {int(x) for x in args.cpus.split(',') if x} or None
    if args.callers < 1 or args.keys < 1 or args.rounds < 1 or args.sample_ms <= 0 or args.timeout <= 0:
        raise ValueError('counts, interval and timeout must be positive')
    if args.shards < 1 or args.shards > 65536 or args.shards & (args.shards - 1):
        raise ValueError('shards must be a power of two no greater than 65536')
    if any(v[2] not in ('serial', 'parallel') for v in args.variant):
        raise ValueError('each variant engine must be serial or parallel')
    cases = [dict(payload=int(p), acknowledged=int(n), image=image)
             for p in args.payloads.split(',') for n in args.acknowledged.split(',')
             for image in args.images.split(',')]
    if (any(c['payload'] not in (64, 4096) or c['image'] not in ('wal', 'snapshot')
            or c['acknowledged'] < args.keys or c['acknowledged'] % args.callers for c in cases)
            or args.keys % args.callers):
        raise ValueError('each case requires equal integral per-caller work, 64/4096 B and wal/snapshot')
    if len({(c['payload'], c['acknowledged'], c['image']) for c in cases}) != len(cases):
        raise ValueError('duplicate cases would reuse an output directory')
    plan = dict(variants=args.variant, cases=cases, keys=args.keys, callers=args.callers,
                shards=args.shards, rounds=args.rounds, cache_policy=args.cache,
                passes=['open/time', 'open/memory', 'checkpoint/time'],
                measurement_process_count=len(args.variant) * len(cases) * args.rounds * 3,
                preparation_process_count=len(args.variant) * len(cases),
                cold_refers_to_lifecycle_not_disk_cache=True,
                timing_and_memory_passes_separate=True, executed=args.execute)
    print(json.dumps(plan, indent=2), flush=True)
    if not args.execute:
        return
    if platform.system() != 'Linux':
        raise RuntimeError('memory observation requires Linux /proc')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        (out / 'plan.json').write_text(json.dumps(plan, indent=2) + '\n')
        environment = dict(platform=platform.platform(), runner_sha256=sha(Path(__file__)),
                           process_affinity=sorted(os.sched_getaffinity(0)),
                           requested_child_affinity=sorted(args.cpu_set) if args.cpu_set else None,
                           filesystem=subprocess.check_output(['stat', '-f', '-c', '%T', str(out)], text=True).strip())
        (out / 'environment.json').write_text(json.dumps(environment, indent=2) + '\n')
        variants = []
        for label, build_name, engine in args.variant:
            build_path = Path(build_name).resolve()
            build = validate_build(build_path, engine)
            variants.append(dict(label=label, build_path=build_path, build=build, engine=engine))
            (out / f'{label}-build.json').write_text(json.dumps(build, indent=2) + '\n')
        observations = []
        for case in cases:
            name = f'p{case["payload"]}-n{case["acknowledged"]}-{case["image"]}'
            folder = out / name
            folder.mkdir()
            templates, oracles = {}, {}
            for variant in variants:
                label = variant['label']
                template = folder / f'{label}-prepared'
                cmd = command(variant['build']['binary'], variant['engine'], 'prepare', template, case, args)
                preexec = (lambda: os.sched_setaffinity(0, args.cpu_set)) if args.cpu_set else None
                p = subprocess.run(cmd, text=True, capture_output=True, timeout=args.timeout, preexec_fn=preexec)
                (folder / f'{label}-prepare-stdout.txt').write_text(p.stdout)
                (folder / f'{label}-prepare-stderr.txt').write_text(p.stderr)
                if p.returncode:
                    raise RuntimeError(f'{label} preparation failed')
                prepared = json.loads(p.stdout)
                if prepared['event'] != 'prepared' or prepared['successful_acks'] != case['acknowledged']:
                    raise RuntimeError('preparation did not acknowledge the exact requested history')
                oracles[label] = prepared['oracle_fnv1a64']
                templates[label] = template
                (folder / f'{label}-prepared.json').write_text(json.dumps(
                    dict(argv=cmd, event=prepared, files=inventory(template)), indent=2) + '\n')
            if len(set(oracles.values())) != 1:
                raise RuntimeError('full-value oracles disagree across matched variants')
            for round_index in range(args.rounds):
                order = list(variants)
                random.Random(args.seed + round_index).shuffle(order)
                for variant in order:
                    label, template = variant['label'], templates[variant['label']]
                    for phase, observe_memory in [('open', False), ('open', True), ('checkpoint', False)]:
                        suffix = f'{label}-r{round_index}-{phase}-' + ('memory' if observe_memory else 'time')
                        output = folder / suffix
                        data = template
                        if phase == 'checkpoint':
                            # This copy and the child's prerequisite open are
                            # excluded from the measured checkpoint interval.
                            data = folder / f'{suffix}-data'
                            shutil.copytree(template, data)
                        cmd = command(variant['build']['binary'], variant['engine'], phase, data, case, args)
                        receipt = measured(cmd, data, output, observe_memory, args)
                        if receipt['verified']['oracle_fnv1a64'] != oracles[label]:
                            raise RuntimeError('recovery/checkpoint changed the prepared state')
                        row = dict(variant=label, engine=variant['engine'], round=round_index,
                                   case=case, phase=phase, memory_observation=observe_memory,
                                   wall_ns=receipt['done']['wall_ns'], receipt=str(output / 'receipt.json'),
                                   files_before=receipt['files_before'], files_after=receipt['files_after'])
                        if observe_memory:
                            row['memory'] = receipt['memory']
                        observations.append(row)
                        (out / 'observations.json').write_text(json.dumps(observations, indent=2) + '\n')
                        print(json.dumps({k:v for k,v in row.items() if k not in ('files_before', 'files_after')}), flush=True)
        # No cross-engine pooled percentiles: retain every independent process.
        summary = []
        for case in cases:
            for variant in variants:
                rows = [r for r in observations if r['case'] == case and r['variant'] == variant['label']]
                timed_open = [r['wall_ns'] for r in rows if r['phase'] == 'open' and not r['memory_observation']]
                timed_cp = [r['wall_ns'] for r in rows if r['phase'] == 'checkpoint']
                memories = [r['memory'] for r in rows if r['memory_observation']]
                summary.append(dict(variant=variant['label'], case=case,
                                    open_wall_ns_median=statistics.median(timed_open),
                                    checkpoint_wall_ns_median=statistics.median(timed_cp),
                                    open_rss_hwm_kib_median=statistics.median(m['rss_kernel_hwm_after_kib'] for m in memories),
                                    open_pss_sampled_peak_kib_median=statistics.median(m['pss_peak_sampled_kib'] for m in memories),
                                    repeats=args.rounds, pss_peak_is_sampled_lower_bound=True))
        for variant in variants:
            validate_build(variant['build_path'], variant['engine'])
        (out / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')


if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""One-runner, full-feature owner study. No result is final performance acceptance."""
import argparse
import csv
import gzip
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import random
import re
import shutil
import signal
from statistics import median
import subprocess
import sys
import time
import traceback
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[3]
HARNESS = ROOT/'tools/redis_compat/pr158_performance'
PROFILE = 'full-o3-off-cgu128'
SOURCES = {
    'parent': '3207c15d75d926846fde6d3e368d4de81a4dca3d',
    'neutral': '256f8cabf863a2a7dc38b1aaa0d19b3c15014f04',
    'view': '65b93f999e632c67441a6aae459b8aa79e144e9a',
}
CORE_FEATURES = {'fixed-clock', 'json', 'key-watch', 'persistence',
                 'probabilistic', 'search', 'timeseries', 'vector'}
SERVER_FEATURES = {'default', 'sentinel', 'vector', 'timeseries', 'probabilistic'}
CONFIG = ['profile.release.opt-level=3', 'profile.release.lto="off"',
          'profile.release.debug=0', 'profile.release.codegen-units=128',
          'profile.release.incremental=false',
          'profile.release.build-override.opt-level=3',
          'profile.release.build-override.debug=0',
          'profile.release.build-override.codegen-units=128']
RUSTFLAGS = ['--edition=2024', '-C', 'opt-level=3', '-C', 'lto=off',
             '-C', 'debuginfo=0', '-C', 'codegen-units=128']
METRICS = ['commands_per_second', 'p99_us', 'cpu_ns', 'rss_kib', 'pss_kib', 'peak_rss_kib']
AA_LIMITS = {'commands_per_second': (0.05, 0.20), 'cpu_ns': (0.075, 0.25),
             'p99_us': (0.15, 0.35)}
AB_ALERTS = {'commands_per_second': 0.05, 'cpu_ns': 0.075, 'p99_us': 0.15}


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True)+'\n')


def utc():
    return time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())


def first_party_commands(stderr):
    # Cargo can insert an ANSI reset between `Running` and its command. Keep
    # the original stream, but parse the same text independently of its color.
    plain = re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', stderr)
    commands = [line for line in plain.splitlines() if 'Running `' in line
                and re.search(r'--crate-name (nazo_state|nazo_state_server) ', line)]
    if len(commands) != 3 or any('-C codegen-units=128' not in line or '-C opt-level=3' not in line
                                 for line in commands):
        raise RuntimeError('actual core/server rustc commands did not prove O3/CGU128')
    return commands


def topology():
    allowed = sorted(os.sched_getaffinity(0))
    if len(allowed) < 2:
        raise RuntimeError('two disjoint logical CPU masks are required')
    rows, groups = [], {}
    for cpu in allowed:
        directory = Path(f'/sys/devices/system/cpu/cpu{cpu}/topology')
        row = {'cpu': cpu}
        for name in ('physical_package_id', 'core_id', 'thread_siblings_list'):
            path = directory/name
            row[name] = path.read_text().strip() if path.exists() else None
        identity = (row['physical_package_id'], row['core_id'])
        groups.setdefault(identity if None not in identity else ('unknown', cpu), []).append(cpu)
        rows.append(row)
    physical = list(groups.values())
    if len(physical) >= 2:
        cut = max(1, len(physical)//2)
        server = [cpu for group in physical[:cut] for cpu in group]
        client = [cpu for group in physical[cut:] for cpu in group]
        disjoint_physical = all(row['core_id'] is not None and row['physical_package_id'] is not None for row in rows)
    else:
        cut = len(allowed)//2
        server, client, disjoint_physical = allowed[:cut], allowed[cut:], False
    return dict(allowed=allowed, logical_topology=rows, server_cpus=server,
                client_cpus=client, disjoint_physical_cores=disjoint_physical,
                tcp4_included=len(allowed) >= 4,
                note='Four TCP clients round-robin over client_cpus; four dedicated physical client cores are not assumed.')


def cells(include_tcp4):
    # One explicit risk per cell, not the Cartesian product of every dimension.
    rows = [('commands', 'memory', 32), ('commands', 'write', 32),
            ('commands', 'sync', 32), ('request', 'memory', 32),
            ('request', 'write', 4096), ('request', 'sync', 65536),
            ('tcp', 'memory', 32), ('tcp', 'write', 4096), ('tcp', 'sync', 32)]
    if include_tcp4:
        rows += [('tcp4', 'memory', 32), ('tcp4', 'write', 65536), ('tcp4', 'sync', 32)]
    return [dict(id=f'c{i+1:02}-{surface}-{mode}-v{width}', surface=surface,
                 mode=mode, workload='mixed50', value_bytes=width,
                 pipeline=1 if width == 65536 else 16,
                 keys=16 if width == 65536 else 64,
                 max_wal_mib=4096 if (surface, mode, width) == ('tcp4', 'write', 65536) else 1024)
            for i, (surface, mode, width) in enumerate(rows)]


def clock_cells(include_tcp4):
    rows = [('native', 'memory', 'get', 16), ('commands', 'memory', 'mixed50', 16),
            ('request', 'memory', 'get', 16), ('tcp', 'memory', 'get', 1),
            ('commands', 'write', 'mixed50', 16), ('request', 'sync', 'mixed50', 16)]
    if include_tcp4:
        rows += [('tcp4', 'memory', 'get', 16), ('tcp4', 'sync', 'mixed50', 16)]
    return [dict(id=f'k{i+1:02}-{surface}-{mode}-{workload}-v32-p{pipeline}',
                 surface=surface, mode=mode, workload=workload, value_bytes=32,
                 pipeline=pipeline, keys=64, max_wal_mib=1024)
            for i, (surface, mode, workload, pipeline) in enumerate(rows)]


def schedule(panel, phases):
    result = []
    for phase, arms in phases.items():
        for block in range(4):
            order = list(enumerate(panel[phase] if isinstance(panel, dict) else panel))
            random.Random(158+block).shuffle(order)
            for index, cell in order:
                roles = list(arms)
                # Each cell has exactly two AB and two BA blocks, fixed before data.
                if (block in (1, 2)) != bool(index % 2):
                    roles.reverse()
                result += [dict(phase=phase, block=block, cell_id=cell['id'],
                                role=role, source=arms[role]) for role in roles]
    return result


def pair_report(rows, roles):
    result = dict(observed_rows=len(rows), complete=False, valid=False)
    keys = [(row['block'], row['role']) for row in rows]
    expected = {(block, role) for block in range(4) for role in roles}
    if len(keys) != len(set(keys)):
        raise ValueError('duplicate block/role observation')
    if set(keys) != expected:
        result['missing'] = sorted(expected-set(keys))
        return result
    pairs = [[next(row for row in rows if row['block'] == block and row['role'] == role)
              for role in roles] for block in range(4)]
    result.update(complete=True, valid=all(
        row['final_state_verified'] and (row['mode'] == 'memory' or row['reopen_verified'])
        and row['minimum_batches_met'] and row['time_target_met']
        and all(sample['batches'] >= 1000 for sample in row['samples']) for row in rows),
        minimum_client_batches=min(sample['batches'] for row in rows for sample in row['samples']),
        all_time_targets_met=all(row['time_target_met'] for row in rows),
        all_minimum_batches_met=all(row['minimum_batches_met'] for row in rows))
    for metric in METRICS:
        ratios = [right[metric]/left[metric] for left, right in pairs]
        result[metric] = dict(baseline_median=median(left[metric] for left, _ in pairs),
                              candidate_median=median(right[metric] for _, right in pairs),
                              paired_baselines=[left[metric] for left, _ in pairs],
                              paired_ratios=ratios, paired_median=median(ratios),
                              paired_deltas=[right[metric]-left[metric] for left, right in pairs],
                              improved_pairs=sum(ratio > 1 if metric == 'commands_per_second' else ratio < 1
                                                 for ratio in ratios))
    return result


def aa_reasons(report):
    if not report['valid']:
        return ['incomplete, incorrect, time target or per-client sample floor not met']
    reasons = []
    for metric, (center, maximum) in AA_LIMITS.items():
        values = report[metric]
        if abs(values['paired_median']-1) > center+1e-12:
            reasons.append(metric+': paired median outside preregistered AA tolerance')
        if any(abs(value-1) > maximum+1e-12 for value in values['paired_ratios']):
            reasons.append(metric+': individual pair outside preregistered AA tolerance')
    for metric in ('rss_kib', 'pss_kib'):
        values = report[metric]
        for delta, baseline in zip(values['paired_deltas'], values['paired_baselines']):
            if abs(delta) > max(4096, 0.05*baseline):
                reasons.append(metric+': pair exceeds max(5%, 4 MiB) AA variation')
                break
    return reasons


def recovery_cases(output):
    # libtest may print its test-name prefix before the first --nocapture line.
    rows = re.findall(r'mode=(sync(?:-group)?) disable_group=(true|false) '
        r'explicit_barrier=(true|false) shared=(true|false) width=(\d+) '
        r'recovered_keys=(\d+) writers=(\d+) waves=(\d+)', output)
    expected = {(mode, disabled, barrier, shared, str(width))
        for mode, disabled in [('sync', 'false'), ('sync', 'true'), ('sync-group', 'false')]
        for barrier in ('false', 'true') for shared in ('false', 'true')
        for width in (4096, 16384, 65536, 65537)}
    if len(rows) != 48 or {row[:5] for row in rows} != expected:
        raise RuntimeError('recovery oracle did not emit all 48 unique isolated combinations')
    for row in rows:
        if row[5:] != ('1' if row[3] == 'true' else '4', '4', '3'):
            raise RuntimeError('recovery oracle key/writer/wave contract changed')
    return rows


class BudgetExpired(RuntimeError):
    pass


class Study:
    def __init__(self, args):
        self.args = args
        self.output = args.output.resolve()
        self.work = args.work.resolve()
        self.output.mkdir(parents=True, exist_ok=False)
        self.work.mkdir(parents=True, exist_ok=False)
        self.target = self.work/'target'
        self.measured = self.work/'measured'
        self.storage = self.work/'storage'
        self.storage.mkdir()
        self.started = time.monotonic()
        self.sequence = 0
        self.manifests = {}
        self.rows = {}
        self.state = dict(status='running', started_utc=utc(), performance_accepted=False)
        self.env = os.environ.copy()
        removed = []
        for key in list(self.env):
            if (key.startswith(('CARGO_PROFILE_', 'NAZO_')) or 'RUSTFLAGS' in key
                    or key in ('RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP',
                               'RUSTC', 'RUSTDOC', 'CARGO_BUILD_RUSTC', 'CARGO_BUILD_TARGET',
                               'CARGO_BUILD_RUSTC_WRAPPER', 'CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER',
                               'REQUEST_BYTE_LIMIT')):
                removed.append(key)
                self.env.pop(key)
        self.env.update(RUSTUP_TOOLCHAIN='1.100.0', CARGO_BUILD_JOBS='2',
                        CARGO_INCREMENTAL='0', CARGO_TERM_COLOR='never', CARGO_TARGET_DIR=str(self.target),
                        RUSTC_WRAPPER='', RUSTC_WORKSPACE_WRAPPER='', RUSTFLAGS='',
                        CARGO_ENCODED_RUSTFLAGS='')
        self.environment = {key: self.env[key] for key in ('RUSTUP_TOOLCHAIN', 'CARGO_BUILD_JOBS',
                            'CARGO_INCREMENTAL', 'CARGO_TERM_COLOR', 'CARGO_TARGET_DIR', 'RUSTC_WRAPPER',
                            'RUSTC_WORKSPACE_WRAPPER', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS')}
        self.environment['removed_inherited_keys'] = sorted(removed)

    def remaining(self):
        value = self.args.budget_seconds-(time.monotonic()-self.started)
        if value <= 0:
            raise BudgetExpired('global research budget exhausted; preserve incomplete evidence')
        return value

    def command(self, label, argv, cwd=None, env=None, timeout=None, cpus=None):
        self.sequence += 1
        base = self.output/'commands'/f'{self.sequence:03}-{label}'
        base.parent.mkdir(exist_ok=True)
        record = dict(command=argv, cwd=str(cwd or ROOT), started_utc=utc(),
                      environment=self.environment, cpus=cpus or sorted(os.sched_getaffinity(0)),
                      affinity_explicit=cpus is not None, timeout=False)
        if env is not None:
            record['command_environment'] = {key: env.get(key) for key in
                ('NAZO_SERVER_UNDER_TEST', 'NAZO_TEST_DATA_ROOT')}
        write_json(base.with_suffix('.json'), record)
        started = time.monotonic()
        child = None
        successful = False
        try:
            with base.with_suffix('.stdout').open('wb') as stdout, base.with_suffix('.stderr').open('wb') as stderr:
                child = subprocess.Popen(argv, cwd=cwd or ROOT, env=env or self.env,
                    stdout=stdout, stderr=stderr, start_new_session=True,
                    preexec_fn=(lambda: os.sched_setaffinity(0, cpus)) if cpus else None)
                record['exit'] = child.wait(timeout=min(self.remaining(), timeout or self.remaining()))
                if record['exit']:
                    raise RuntimeError(f'{label} failed ({record["exit"]}); see {base}')
                successful = True
        except subprocess.TimeoutExpired as error:
            record['timeout'] = True
            raise BudgetExpired(f'{label} timed out; see {base}') from error
        finally:
            if child is not None and (not successful or child.poll() is None):
                # A failed group leader may have already exited while rustc or
                # an oracle's server child is still alive in its process group.
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait()
            record.update(finished_utc=utc(), seconds=time.monotonic()-started,
                          exit=child.returncode if child else None)
            for suffix in ('stdout', 'stderr'):
                path = base.with_suffix('.'+suffix)
                if path.exists():
                    record[suffix] = dict(path=str(path.relative_to(self.output)), bytes=path.stat().st_size,
                                          sha256=digest(path))
            write_json(base.with_suffix('.json'), record)
        return base.with_suffix('.stdout')

    def git(self, label, *arguments, cwd=None):
        return self.command(label, ['git', *arguments], cwd=cwd).read_text().strip()

    def preflight(self):
        self.topology = topology()
        extras = {}
        for item in self.args.extra_parent_arm:
            name, sha = item.split('=', 1)
            if not re.fullmatch(r'[a-z][a-z0-9_]*', name) or name in SOURCES or name in extras:
                raise ValueError('extra arm needs a unique lowercase source name')
            if not re.fullmatch(r'[0-9a-f]{40}', sha):
                raise ValueError('extra arm must pin a complete 40-character commit SHA')
            extras[name] = sha
        self.sources = dict(SOURCES, **extras)
        self.panel = cells(self.topology['tcp4_included'])
        self.phases = {'aa': {'parent_a': 'parent', 'parent_b': 'parent'},
                       'neutral': {'parent': 'parent', 'neutral': 'neutral'},
                       'view': {'neutral': 'neutral', 'view': 'view'}}
        self.panels = {phase: self.panel for phase in self.phases}
        for name in extras:
            self.phases['aa-extra-'+name] = {'parent_a': 'parent', 'parent_b': 'parent'}
            self.phases['extra-'+name] = {'parent': 'parent', name: name}
            panel = clock_cells(self.topology['tcp4_included']) if name == 'clock' else self.panel
            self.panels['aa-extra-'+name] = self.panels['extra-'+name] = panel
        self.schedule = schedule(self.panels, self.phases)
        self.plan = dict(profile=PROFILE, sources=self.sources, owner_sources=SOURCES,
            phases=self.phases, cells=self.panels, schedule=self.schedule, topology=self.topology,
            blocks=4, ms=1000, max_ms=8000, min_batches=1000,
            environment=self.environment, cargo_config=CONFIG, driver_flags=RUSTFLAGS,
            aa_limits=AA_LIMITS, aa_memory='every RSS/PSS pair within max(5%, 4 MiB)',
            ab_review_alerts=AB_ALERTS, ab_memory_review_alert='paired median growth above max(5%, 1 MiB)',
            decision='AA failure or missing/time/sample evidence is inconclusive; never filter rows or change floors. A/B signals are descriptive review alerts, not final acceptance.',
            budget_seconds=self.args.budget_seconds, parent_binary_reused_for_aa=True,
            optional_arm_policy='only after complete valid owner phases; require at least 1200 remaining seconds before building each extra; independent same-parent AA panel before its A/B',
            measured_path=str(self.measured), source_strategy='one detached worktree in the verified checkout object database; no second shared clone',
            source_switch='exact checkout at same path; clean only core/server release artifacts between sources',
            accounting='whole-batch closed-loop latency including checks; Native/commands/request include driver CPU/RSS/PSS; TCP covers service only; process CPU clocks around ready/measured; peak RSS includes setup; WAL bytes are not physical device traffic',
            retention='all raw logs, histograms, measurements, command receipts, storage hashes/lengths; large binaries and storage payloads remain outside uploaded output',
            harness={name: digest(HARNESS/name) for name in ('run.py', 'driver.rs')},
            runner_sha256=digest(Path(__file__)), infra_head=self.git('infra-head', 'rev-parse', 'HEAD'))
        self.plan['github'] = {key: os.environ.get(key) for key in
            ('GITHUB_SHA', 'GITHUB_REF', 'GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'RUNNER_OS', 'RUNNER_ARCH')}
        write_json(self.output/'plan.json', self.plan)
        self.rustc = self.command('rustc-version', ['rustc', '-Vv']).read_text()
        self.cargo = self.command('cargo-version', ['cargo', '-V']).read_text()
        if not self.rustc.startswith('rustc 1.100.0 '):
            raise RuntimeError('this study requires Rust 1.100.0')
        compiler = self.command('rustc-real-path', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']).read_text().strip()
        self.compiler = str(Path(compiler).resolve())
        with Path(self.compiler).open('rb') as stream:
            if stream.read(4) != b'\x7fELF':
                raise RuntimeError('rustup which rustc did not resolve a real Linux ELF compiler')
        self.compiler_identity = dict(path=self.compiler, sha256=digest(self.compiler),
                                      bytes=Path(self.compiler).stat().st_size)
        actual_version = self.command('compiler-elf-version', [self.compiler, '-Vv']).read_text()
        if actual_version != self.rustc:
            raise RuntimeError('rustc shim and resolved compiler disagree')
        self.env['RUSTC'] = self.compiler
        self.environment['RUSTC'] = self.compiler
        self.plan['compiler_elf'] = self.compiler_identity
        write_json(self.output/'plan.json', self.plan)
        for label, argv in [('lscpu', ['lscpu', '--json']), ('filesystem', ['findmnt', '--target', str(self.storage), '--json']),
                            ('disk', ['df', '-B1', str(self.work)]), ('kernel', ['uname', '-a'])]:
            self.command(label, argv)
        for name, sha in self.sources.items():
            self.git('tree-'+name, 'cat-file', '-e', sha+'^{tree}')
            if name != 'parent':
                self.git('ancestry-'+name, 'merge-base', '--is-ancestor', SOURCES['parent'], sha)
        self.git('measured-worktree', 'worktree', 'add', '--detach', str(self.measured), SOURCES['parent'])

    def symbols(self, role, label, binary):
        prefix = self.output/'symbols'/role/label
        prefix.parent.mkdir(parents=True, exist_ok=True)
        size = self.command(role+'-'+label+'-sections', ['size', '-A', '-d', str(binary)])
        shutil.copyfile(size, prefix.with_suffix('.sections.txt'))
        nm = self.command(role+'-'+label+'-symbols', ['nm', '-S', '--size-sort', '--radix=d', str(binary)])
        raw_sha = digest(nm)
        with nm.open('rb') as source, gzip.open(prefix.with_suffix('.symbols.txt.gz'), 'wb') as target:
            shutil.copyfileobj(source, target)
        receipt_path = nm.with_suffix('.json')
        receipt = json.loads(receipt_path.read_text())
        receipt['stdout']['compressed_path'] = str(prefix.with_suffix('.symbols.txt.gz').relative_to(self.output))
        write_json(receipt_path, receipt)
        nm.unlink()
        sections = self.command(role+'-'+label+'-text', ['readelf', '--wide', '--sections', str(binary)])
        matches = re.findall(r'^\s*\[\s*\d+\]\s+\.text\s+\S+\s+[0-9a-fA-F]+\s+([0-9a-fA-F]+)\s+([0-9a-fA-F]+)\s',
                             sections.read_text(), re.MULTILINE)
        if len(matches) != 1:
            raise RuntimeError('expected exactly one ELF .text section')
        offset, length = (int(value, 16) for value in matches[0])
        section_hash = hashlib.sha256()
        with binary.open('rb') as stream:
            stream.seek(offset)
            remaining = length
            while remaining:
                chunk = stream.read(min(1024*1024, remaining))
                if not chunk:
                    raise RuntimeError('ELF .text exceeds file length')
                section_hash.update(chunk)
                remaining -= len(chunk)
        record = dict(binary_sha256=digest(binary), binary_bytes=binary.stat().st_size,
                      text_sha256=section_hash.hexdigest(), text_bytes=length, text_offset=offset,
                      nm_raw_sha256=raw_sha, nm_gzip_sha256=digest(prefix.with_suffix('.symbols.txt.gz')))
        write_json(prefix.with_suffix('.json'), record)
        return record

    def build(self, role, sha, first):
        self.state['stage'] = 'build-'+role
        write_json(self.output/'status.json', self.state)
        self.git('checkout-'+role, 'checkout', '--detach', sha, cwd=self.measured)
        if self.git('clean-source-'+role, 'status', '--porcelain', cwd=self.measured):
            raise RuntimeError('measured source must be clean')
        tree = self.git('source-tree-'+role, 'rev-parse', 'HEAD^{tree}', cwd=self.measured)
        output = self.output/'builds'/role
        output.mkdir(parents=True)
        binaries = self.work/'binaries'/role
        binaries.mkdir(parents=True)
        manifest = dict(complete=False, source=dict(head=sha, tree=tree, dirty=False), profile=PROFILE,
                        repository=str(self.measured), cargo_config=CONFIG, rustc=self.rustc, cargo=self.cargo,
                        compiler_elf=self.compiler_identity,
                        driver_source_sha256=digest(HARNESS/'driver.rs'), wrapper_sha256=None,
                        environment=self.environment, binaries={}, artifact_contract='one default server lib+bin Cargo invocation; drivers link its actual full-union rlibs')
        write_json(output/'manifest.json', manifest)
        if not first:
            self.command('clean-'+role, ['cargo', 'clean', '--release', '--offline', '--locked',
                                        '-p', 'nazo-state', '-p', 'nazo-state-server'], cwd=self.measured)
        elif self.target.exists():
            raise RuntimeError('parent must start with a fresh target directory')
        options = [item for config in CONFIG for item in ('--config', config)]
        cargo_json = self.command('cargo-'+role, ['cargo', 'build', '--release', '--locked', '--verbose',
            '--jobs', '2', '--message-format=json-render-diagnostics', *options,
            '-p', 'nazo-state-server', '--lib', '--bin', 'nazo-state-server'], cwd=self.measured)
        shutil.copyfile(cargo_json, output/'cargo.jsonl')
        artifacts = [json.loads(line) for line in cargo_json.read_text().splitlines()
                     if line.startswith('{') and json.loads(line).get('reason') == 'compiler-artifact']

        def unique(name, extension):
            found = [(artifact, filename) for artifact in artifacts if artifact['target']['name'] == name
                     for filename in artifact['filenames'] if filename.endswith(extension)]
            if len(found) != 1:
                raise RuntimeError(f'expected one full-union {name} {extension}: {found}')
            return found[0]

        core, core_rlib = unique('nazo_state', '.rlib')
        service, server_rlib = unique('nazo_state_server', '.rlib')
        executable = [artifact for artifact in artifacts if artifact.get('executable')
                      and artifact['target']['name'] == 'nazo-state-server']
        if len(executable) != 1 or set(core['features']) != CORE_FEATURES or set(service['features']) != SERVER_FEATURES:
            raise RuntimeError('actual server/core feature union or executable does not match the plan')
        if any(artifact['profile']['opt_level'] != '3' or artifact['profile']['debug_assertions']
               for artifact in (core, service, executable[0])):
            raise RuntimeError('Cargo artifact profile is not optimized release')
        stderr = cargo_json.with_suffix('.stderr').read_text()
        first_party = first_party_commands(stderr)
        (output/'first-party-rustc.txt').write_text('\n'.join(first_party)+'\n')
        manifest.update(artifacts=artifacts, core_features=core['features'], server_features=service['features'],
                        linked_rlibs={name: dict(path=path, sha256=digest(path), bytes=Path(path).stat().st_size)
                                      for name, path in [('nazo_state', core_rlib), ('nazo_state_server', server_rlib)]})
        write_json(output/'manifest.json', manifest)
        shutil.copy2(executable[0]['executable'], binaries/'server')
        manifest['binaries']['server'] = dict(path=str(binaries/'server'), sha256=digest(binaries/'server'),
                                             bytes=(binaries/'server').stat().st_size)
        write_json(output/'manifest.json', manifest)
        dependencies = sorted({str(Path(filename).parent) for artifact in artifacts for filename in artifact['filenames']})
        for label, cfg in [('native-driver', None), ('commands-driver', 'embedded_commands'), ('wire-driver', 'wire_only')]:
            command = [self.compiler, *RUSTFLAGS, '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)']
            if cfg:
                command += ['--cfg', cfg]
            command += [item for directory in dependencies for item in ('-L', 'dependency='+directory)]
            if cfg != 'wire_only':
                command += ['--extern', 'nazo_state='+core_rlib]
            if cfg == 'embedded_commands':
                command += ['--extern', 'nazo_state_server='+server_rlib]
            command += [str(HARNESS/'driver.rs'), '-o', str(binaries/label)]
            self.command(role+'-'+label, command, timeout=240)
            manifest['binaries'][label] = dict(path=str(binaries/label), sha256=digest(binaries/label),
                                              bytes=(binaries/label).stat().st_size)
            write_json(output/'manifest.json', manifest)
        for label in ('server', 'native-driver', 'commands-driver', 'wire-driver'):
            path = binaries/label
            manifest['binaries'][label] = dict(path=str(path), sha256=digest(path), bytes=path.stat().st_size,
                                              sections=self.symbols(role, label, path))
            write_json(output/'manifest.json', manifest)
        if self.git('source-after-'+role, 'rev-parse', 'HEAD', cwd=self.measured) != sha or self.git('status-after-'+role, 'status', '--porcelain', cwd=self.measured):
            raise RuntimeError('source changed while compiling')
        manifest['native_shards'] = int(self.command(role+'-shards', [str(binaries/'native-driver'), 'shards'],
            cpus=self.topology['server_cpus'], timeout=30).read_text())
        manifest['complete'] = True
        write_json(output/'manifest.json', manifest)
        self.manifests[role] = manifest
        self.command('disk-after-'+role, ['df', '-B1', str(self.work)])

    def validate_builds(self):
        for field in ('profile', 'core_features', 'server_features', 'driver_source_sha256', 'native_shards', 'rustc', 'cargo_config'):
            if len({json.dumps(manifest[field], sort_keys=True) for manifest in self.manifests.values()}) != 1:
                raise RuntimeError('build contract differs across sources: '+field)
        if len({manifest['binaries']['wire-driver']['sha256'] for manifest in self.manifests.values()}) != 1:
            raise RuntimeError('shared wire driver binary differs across roles')
        for manifest in self.manifests.values():
            for binary in manifest['binaries'].values():
                if digest(binary['path']) != binary['sha256']:
                    raise RuntimeError('frozen binary changed after copying from Cargo target')

    def correctness(self, roles=tuple(SOURCES)):
        source = ROOT/'crates/nazo-state-server/tests/sync_group_recovery.rs'
        binary = self.work/'sync-group-recovery'
        # The standalone oracle currently uses std only. Preserve its package
        # feature cfg contract as well, so later feature-gated cases cannot vanish.
        features = self.manifests['view']['server_features']
        cfg = [item for feature in features for item in ('--cfg', f'feature="{feature}"')]
        if not binary.exists():
            self.command('recovery-oracle-build', [self.compiler, *RUSTFLAGS, '--test', *cfg, str(source), '-o', str(binary)], timeout=120)
            listing = self.command('recovery-oracle-list', [str(binary), '--list'], timeout=30).read_text()
            if [line for line in listing.splitlines() if line.endswith(': test')] != [
                    'concurrent_sync_values_survive_ack_and_barrier_reopen: test']:
                raise RuntimeError('unexpected recovery oracle test list')
        receipt = self.output/'recovery-oracle.json'
        evidence = json.loads(receipt.read_text()) if receipt.exists() else dict(
            source_sha256=digest(source), binary_sha256=digest(binary), features=features, cases={})
        for role in roles:
            env = dict(self.env, NAZO_SERVER_UNDER_TEST=self.manifests[role]['binaries']['server']['path'],
                       NAZO_TEST_DATA_ROOT=str(self.storage))
            log = self.command('recovery-oracle-'+role, [str(binary), '--nocapture', '--test-threads=1'], env=env, timeout=180)
            observed = recovery_cases(log.read_text())
            if 'test result: ok.' not in log.read_text():
                raise RuntimeError('existing recovery oracle did not complete all 48 isolated controls')
            evidence['cases'][role] = dict(completed_cases=len(observed), combinations=observed, log_sha256=digest(log),
                server_sha256=self.manifests[role]['binaries']['server']['sha256'])
            write_json(receipt, evidence)

    def phase(self, phase, harness):
        self.state['stage'] = 'measure-'+phase
        write_json(self.output/'status.json', self.state)
        roles = list(self.phases[phase])
        panel = self.panels[phase]
        self.rows[phase] = []
        directory = self.output/'measurements'/phase
        directory.mkdir(parents=True)
        for cell in panel:
            destination = directory/cell['id']
            destination.mkdir()
            write_json(destination/'metadata.json', dict(cell=cell, roles=self.phases[phase], blocks=4,
                       topology=self.topology, profile=PROFILE, plan_sha256=digest(self.output/'plan.json')))
        try:
            with (directory/'runs.jsonl').open('w') as log:
                for item in (row for row in self.schedule if row['phase'] == phase):
                    self.remaining()
                    cell = next(cell for cell in panel if cell['id'] == item['cell_id'])
                    options = SimpleNamespace(storage=self.storage, server_cpus=self.topology['server_cpus'],
                        client_cpus=self.topology['client_cpus'], keys=cell['keys'], tcp4_keys=cell['keys'],
                        value_bytes=cell['value_bytes'], tcp4_value_bytes=cell['value_bytes'],
                        resident_keys=None, key_bytes=8, pipeline=cell['pipeline'], shared_reads=False,
                        max_wal_mib=cell['max_wal_mib'], max_batches=10000000, min_batches=1000, max_ms=8000,
                        ms=1000, timeout=min(30, max(1, int(self.remaining()))), retain_raw=True)
                    print(json.dumps(dict(event='run-start', **item)), flush=True)
                    row = harness.run_cell(options, self.manifests[item['source']],
                        self.manifests['parent']['binaries']['wire-driver']['path'],
                        (cell['surface'], cell['mode'], cell['workload']), item['role'], item['block'],
                        directory/cell['id'])
                    row.update(cell_id=cell['id'], phase=phase, source=item['source'])
                    self.rows[phase].append(row)
                    print(json.dumps(row), file=log, flush=True)
        finally:
            reports = []
            for cell in panel:
                report = pair_report([row for row in self.rows[phase] if row['cell_id'] == cell['id']], roles)
                report.update(cell=cell, roles=self.phases[phase])
                if phase.startswith('aa'):
                    report['aa_reasons'] = aa_reasons(report)
                elif report['valid']:
                    report['review_alerts'] = [metric for metric, limit in AB_ALERTS.items()
                        if (1-report[metric]['paired_median'] if metric == 'commands_per_second'
                            else report[metric]['paired_median']-1) > limit]
                    report['review_alerts'] += [metric for metric in ('rss_kib', 'pss_kib')
                        if median(report[metric]['paired_deltas']) > max(1024, 0.05*report[metric]['baseline_median'])]
                reports.append(report)
            write_json(directory/'summary.json', reports)
            with (directory/'paired.csv').open('w', newline='') as stream:
                writer = csv.writer(stream)
                writer.writerow(['cell', 'metric', 'baseline_median', 'candidate_median', 'paired_median',
                                 'pair0', 'pair1', 'pair2', 'pair3', 'improved_pairs', 'valid'])
                for report in reports:
                    if report['complete']:
                        for metric in METRICS:
                            value = report[metric]
                            writer.writerow([report['cell']['id'], metric, value['baseline_median'],
                                value['candidate_median'], value['paired_median'], *value['paired_ratios'],
                                value['improved_pairs'], report['valid']])
        return all(not report['aa_reasons'] for report in reports) if phase.startswith('aa') else all(report['valid'] for report in reports)

    def run(self):
        self.preflight()
        for index, (role, sha) in enumerate(SOURCES.items()):
            self.build(role, sha, index == 0)
        self.validate_builds()
        self.correctness()
        spec = importlib.util.spec_from_file_location('owner_study_harness', HARNESS/'run.py')
        harness = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(harness)
        # Runtime subprocesses inherit only the recorded, sanitized benchmark environment.
        os.environ.clear()
        os.environ.update(self.env)
        os.sched_setaffinity(0, self.topology['client_cpus'])
        if not self.phase('aa', harness):
            self.state['status'] = 'inconclusive-aa'
            return 2
        valid = True
        for phase in ('neutral', 'view'):
            valid = self.phase(phase, harness) and valid
        self.validate_builds()
        self.state['owner_status'] = 'complete-descriptive-only' if valid else 'inconclusive-samples-or-time'
        self.state['optional_arms'] = {}
        for role, sha in self.sources.items():
            if role in SOURCES:
                continue
            if not valid or self.remaining() < 1200:
                self.state['optional_arms'][role] = 'inconclusive-not-started-owner-or-budget'
                continue
            # The optional independent source never takes time from unfinished
            # owner measurements. Its own AA calibrates its possibly different panel.
            os.sched_setaffinity(0, self.topology['allowed'])
            self.git('tree-'+role, 'cat-file', '-e', sha+'^{tree}')
            self.git('ancestry-'+role, 'merge-base', '--is-ancestor', SOURCES['parent'], sha)
            self.build(role, sha, False)
            self.validate_builds()
            self.correctness((role,))
            os.sched_setaffinity(0, self.topology['client_cpus'])
            if not self.phase('aa-extra-'+role, harness):
                self.state['optional_arms'][role] = 'inconclusive-aa'
            else:
                complete = self.phase('extra-'+role, harness)
                self.state['optional_arms'][role] = 'complete-descriptive-only' if complete else 'inconclusive-samples-or-time'
        self.state['status'] = self.state['owner_status']
        return 0 if valid else 2

    def finish(self):
        self.state.update(finished_utc=utc(), elapsed_seconds=time.monotonic()-self.started,
                          observed_rows={phase: len(rows) for phase, rows in self.rows.items()})
        write_json(self.output/'status.json', self.state)
        (self.output/'REPORT.md').write_text(
            '# Shared owner study\n\nStatus: **'+self.state['status']+'**.\n\n'
            'This is one runner and one explicit full-feature research profile, not a release acceptance. '
            'Read plan.json, exact build manifests, every measurements/*/summary.json and paired.csv, '
            'and raw cell records. AA failure stops A/B; incomplete/short/capped observations remain visible. '
            'No AA drift is subtracted and no adverse cell is removed. Whole-batch closed-loop P99, '
            'CPU and memory accounting boundaries are recorded in the plan. No cross-machine absolute '
            'comparison, power-loss guarantee, global Pareto optimum or final no-regression claim follows.\n')
        files = {str(path.relative_to(self.output)): dict(bytes=path.stat().st_size, sha256=digest(path))
                 for path in sorted(self.output.rglob('*')) if path.is_file() and path.name != 'files.sha256.json'}
        write_json(self.output/'files.sha256.json', files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--work', required=True, type=Path)
    parser.add_argument('--budget-seconds', type=int, default=3120)
    parser.add_argument('--extra-parent-arm', action='append', default=[], metavar='NAME=FULL_SHA')
    args = parser.parse_args()
    if not 60 <= args.budget_seconds <= 3120:
        parser.error('budget must be 60..3120 seconds, leaving artifact-upload time in a 60-minute job')
    if (args.output.resolve() == args.work.resolve() or args.work.resolve() in args.output.resolve().parents
            or args.output.resolve() in args.work.resolve().parents):
        parser.error('uploaded output must be separate from work/build/storage paths')
    if ROOT in args.output.resolve().parents or ROOT in args.work.resolve().parents:
        parser.error('keep output/work outside the measured repository and infrastructure checkout')
    study = Study(args)
    def expired(signum, frame):
        raise BudgetExpired('global deadline or termination; retain partial evidence')
    signal.signal(signal.SIGALRM, expired)
    signal.signal(signal.SIGTERM, expired)
    signal.setitimer(signal.ITIMER_REAL, args.budget_seconds)
    try:
        code = study.run()
    except BaseException as error:
        study.state.update(status='inconclusive-budget' if isinstance(error, BudgetExpired) else 'failed-stage',
                           error=repr(error))
        (study.output/'failure.txt').write_text(traceback.format_exc())
        code = 2
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        study.finish()
    print(json.dumps(study.state), flush=True)
    return code


if __name__ == '__main__':
    sys.exit(main())

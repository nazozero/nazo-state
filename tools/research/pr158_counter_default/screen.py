#!/usr/bin/env python3
"""Frozen CounterBank screen. No profile fallback, retry, sample removal or adoption.

H panel2.py (7c4f71a6) supplies the exact mirrored scheduling loop below.
H run.py/client.rs (18ac31ce) supply the workload; audit.py reuses 9430f6ad.
This controller only owns source/build identities and bounded process groups.
"""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import signal
import statistics
import subprocess as sp
import sys
import time

sys.dont_write_bytecode = True
import audit
from run import panel

HERE = Path(__file__).resolve().parent
REMOTE = 'https://github.com/nazozero/nazo-state.git'
BASE = 'c776ac89d4a645539c3fa47358a83733aeb9d73c'
CANDIDATE = 'b01b52aa5ef03fb6733ed599e7e84870e374d700'
TREES = {'base': 'a3f328bb3c94eb1d1337841874361bf4d675f60d',
         'candidate': 'c162c3bc0a3a2c4184ca4190d75b0b08058ce7ec'}
CLIENT_SHA256 = '6f01fb8a4487d7bf7ec5d0314c51066c5e1e7ce2e60f8057f7a3cf10beb80f4f'
LOCK_SHA256 = 'fedc747cf04faf3f7216c868c89162611403dc728ed3c149b4cf3f8965db8b6f'
INDEXES, ARMS, SCALE = [0, 1, 2, 3, 4, 6, 7], ['base', 'base_alias', 'candidate'], 4
WINDOW_SECONDS, BUILD_SECONDS, TOTAL_SECONDS = 60, 1200, 4200


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def write_json(path, value):
    temporary = path.with_name(path.name + '.writing')
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
    temporary.replace(path)


def append_json(path, value):
    with path.open('a') as stream:
        stream.write(json.dumps(value, sort_keys=True) + '\n')


def cpu_list(value):
    cpus = set()
    for part in value.split(','):
        lo, _, hi = part.partition('-')
        cpus.update(range(int(lo), int(hi or lo) + 1))
    return cpus


def topology():
    allowed = sorted(os.sched_getaffinity(0))
    rows, groups = [], {}
    for cpu in allowed:
        directory = Path(f'/sys/devices/system/cpu/cpu{cpu}/topology')
        row = {'cpu': cpu}
        for name in ('physical_package_id', 'core_id', 'thread_siblings_list'):
            path = directory / name
            row[name] = path.read_text().strip() if path.exists() else None
        rows.append(row)
        if any(row[name] is None for name in ('physical_package_id', 'core_id', 'thread_siblings_list')):
            raise TopologyBlocked('complete sysfs CPU topology is required', allowed, rows)
        key = (int(row['physical_package_id']), int(row['core_id']))
        if min(key) < 0 or cpu not in cpu_list(row['thread_siblings_list']):
            raise TopologyBlocked('reported CPU identity is not established', allowed, rows)
        groups.setdefault(key, []).append(cpu)
    for row in rows:
        identity = (int(row['physical_package_id']), int(row['core_id']))
        if cpu_list(row['thread_siblings_list']) & set(allowed) != set(groups[identity]):
            raise TopologyBlocked('core IDs and sibling masks disagree', allowed, rows)
    physical = sorted(groups.items())
    choices = []
    for cut in range(1, len(physical)):
        server = sorted(cpu for _, group in physical[:cut] for cpu in group)
        client = sorted(cpu for _, group in physical[cut:] for cpu in group)
        if len(server) >= 2 and len(client) >= 2:
            choices.append((abs(len(server) - len(client)), cut, server, client))
    if len(allowed) < 4 or not choices:
        raise TopologyBlocked('need >=4 allowed logical CPUs and two nonsharing groups, each >=2', allowed, rows)
    _, cut, server, client = min(choices)
    for row in rows:
        other = set(client if row['cpu'] in server else server)
        if cpu_list(row['thread_siblings_list']) & other:
            raise TopologyBlocked('server and client would share a reported core/SMT sibling', allowed, rows)
    return dict(allowed=allowed, logical_topology=rows, server_cpus=server, client_cpus=client,
                controller_cpus=client, controller_shares_client_role=True,
                topology_source='sysfs_reported_topology',
                server_reported_core_count=cut, client_reported_core_count=len(physical) - cut,
                grouping='sorted package/core groups; nearest equal logical split; earlier cut wins ties',
                host_physical_core_identity_proven=False, physical_host_exclusivity_proven=False)


class TopologyBlocked(RuntimeError):
    def __init__(self, reason, allowed, rows):
        super().__init__(reason)
        self.observation = dict(allowed=allowed, logical_topology=rows)


class BudgetExpired(RuntimeError):
    pass


class CapacityBlocked(RuntimeError):
    def __init__(self, observation):
        super().__init__('predeclared memory/disk reservation is unavailable; zero builds/windows')
        self.observation = observation


def resources(work):
    result = {'disk_free_bytes': shutil.disk_usage(work).free,
              'clk_tck': os.sysconf('SC_CLK_TCK')}
    result['meminfo'] = {line.split(':')[0]: line.split(':', 1)[1].strip()
                         for line in Path('/proc/meminfo').read_text().splitlines()
                         if line.startswith(('MemTotal:', 'MemAvailable:', 'SwapTotal:', 'SwapFree:'))}
    result['cgroup'] = {}
    root = Path('/sys/fs/cgroup')
    directories = {root}
    membership = Path('/proc/self/cgroup').read_text()
    result['cgroup_membership'] = membership.strip()
    for line in membership.splitlines():
        if line.startswith('0::'):
            current = root / line.split('::', 1)[1].lstrip('/')
            if current.is_relative_to(root):
                directories.update([current, *[p for p in current.parents if p.is_relative_to(root)]])
    for directory in sorted(directories):
        values = {}
        for name in ('memory.max', 'memory.current', 'memory.events', 'cpu.max', 'cpu.stat'):
            path = directory / name
            if path.exists():
                values[name] = path.read_text().strip()
        if values:
            result['cgroup'][str(directory)] = values
    return result


def effective_memory(snapshot):
    budgets = [int(snapshot['meminfo']['MemAvailable'].split()[0]) * 1024]
    for values in snapshot['cgroup'].values():
        if values.get('memory.max', 'max') != 'max' and 'memory.current' in values:
            budgets.append(max(0, int(values['memory.max']) - int(values['memory.current'])))
    return min(budgets)


def capacity_contract(snapshot, roots):
    # Reservation chosen before observation. Target peaks are not yet measured.
    # The old same-host stock -j1 process peak was 7.282GiB and ended SIGKILL;
    # 9GiB observed available leaves >1.5GiB above that reference, not a fit proof.
    by_device = {}
    for name, directory, gib in roots:
        device = str(directory.stat().st_dev)
        entry = by_device.setdefault(device, dict(paths=[], required_bytes=0,
                                                   available_bytes=shutil.disk_usage(directory).free))
        entry['paths'].append(dict(role=name, path=str(directory), budget_gib=gib))
        entry['required_bytes'] += gib * 1024**3
    available = effective_memory(snapshot)
    return dict(qualified=available >= 9 * 1024**3 and all(
                    x['available_bytes'] >= x['required_bytes'] for x in by_device.values()),
                effective_available_memory_bytes=available, minimum_available_memory_gib=9,
                reference_child_peak_rss_gib=7.282, reference_was_sigkill=True,
                reference_receipt='/workspace/scratch/4d4e8a4886fb/baseline-build-resource.json',
                reference_source='e08ec3a4984c6d04eddd08bce13f3b87a95b2f20',
                rss_is_not_incremental_anonymous_memory=True,
                reserve_gib=1.5, disk_by_device=by_device,
                interpretation='preflight reservation, not a measured target peak or a guarantee the build fits')


def descendants():
    rows = {}
    for path in Path('/proc').glob('[0-9]*/stat'):
        try:
            fields = path.read_text().rsplit(')', 1)[1].split()
            rows[int(path.parent.name)] = dict(ppid=int(fields[1]), pgid=int(fields[2]),
                                               start=fields[19], state=fields[0])
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            pass
    owned = {os.getpid()}
    while True:
        found = {pid for pid, row in rows.items() if row['ppid'] in owned} - owned
        if not found:
            return {pid: rows[pid] for pid in sorted(owned - {os.getpid()})}
        owned.update(found)


class Runner:
    def __init__(self, work, output, target_root, started):
        self.work, self.output, self.target_root, self.sequence = work, output, target_root, 0
        self.deadline = started + TOTAL_SECONDS
        self.last_command = None
        # Adopt orphaned grandchildren so timeout cleanup performs real waitpid,
        # not merely killpg or a vanished leader check. Only this process changes.
        libc = ctypes.CDLL(None, use_errno=True)
        if libc.prctl(36, 1, 0, 0, 0) != 0:  # PR_SET_CHILD_SUBREAPER
            raise OSError(ctypes.get_errno(), 'cannot own orphaned benchmark children')

    def resource_guard(self):
        available = effective_memory(resources(self.work))
        free = shutil.disk_usage(self.target_root).free
        if available < 1536 * 1024**2 or free < 512 * 1024**2:
            raise RuntimeError(f'resource guard: MemAvailable={available}, target_free={free}; need 1536MiB/512MiB')

    def command(self, label, argv, cwd, env, bound):
        self.sequence += 1
        log = self.work / 'logs' / f'{self.sequence:03}-{label}'
        log.parent.mkdir(exist_ok=True)
        stdout, stderr = log.with_suffix('.stdout'), log.with_suffix('.stderr')
        remaining = self.deadline - time.monotonic() - 5  # reserve bounded cleanup
        if remaining <= 0:
            raise BudgetExpired('70-minute controller budget exhausted; job reserves setup/upload time')
        timeout = min(bound, remaining)
        record = dict(label=label, argv=[str(x) for x in argv], cwd=str(cwd),
                      bound_seconds=bound, effective_timeout_seconds=timeout, budget_limited=timeout < bound)
        child, failure, residue = None, None, {}
        record['reaped_adopted_children'] = []
        start = time.monotonic()
        observer_cpu_start = time.process_time_ns()
        try:
            self.resource_guard()
            if label.startswith('window-'):
                record['cgroup_before'] = resources(self.work)['cgroup']
            with stdout.open('wb') as out, stderr.open('wb') as err:
                child = sp.Popen(record['argv'], cwd=cwd, env=env, stdout=out, stderr=err,
                                 start_new_session=True)
                while child.poll() is None:
                    self.resource_guard()
                    left = timeout - (time.monotonic() - start)
                    if left <= 0:
                        raise sp.TimeoutExpired(record['argv'], timeout)
                    try:
                        child.wait(timeout=min(0.25, left))
                    except sp.TimeoutExpired:
                        pass
                record['observed_leader_exit_seconds'] = time.monotonic() - start
                if record['observed_leader_exit_seconds'] > timeout:
                    raise sp.TimeoutExpired(record['argv'], timeout)
                record['returncode'] = child.returncode
                if child.returncode:
                    failure = f'{label} exited {child.returncode}'
        except sp.TimeoutExpired:
            record['timeout'] = True
            failure = f'{label} exceeded its whole-process-group deadline'
        except BaseException as error:
            failure = f'{type(error).__name__}: {error}'
        finally:
            residue = descendants()
            record['residue_before_cleanup'] = residue
            if residue:
                failure = failure or f'{label} left child processes after its leader exited'
            if child is not None and (failure or child.poll() is None):
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                # A residual adopted child is still ours even if its PG changed.
                for pid, identity in residue.items():
                    current = descendants().get(pid)
                    if current and current['start'] == identity['start']:
                        try:
                            os.kill(pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                end = time.monotonic() + 5
                try:
                    child.wait(timeout=max(0.01, end - time.monotonic()))
                except sp.TimeoutExpired:
                    failure += '; leader could not be reaped after SIGKILL'
                while time.monotonic() < end:
                    try:
                        while True:
                            reaped, wait_status = os.waitpid(-1, os.WNOHANG)
                            if not reaped:
                                break
                            record['reaped_adopted_children'].append([reaped, wait_status])
                    except ChildProcessError:
                        pass
                    if not descendants():
                        break
                    time.sleep(0.02)
                record['residue_after_cleanup'] = descendants()
                if record['residue_after_cleanup']:
                    failure += '; cleanup incomplete'
            if label.startswith('window-'):
                try:
                    record['cgroup_after'] = resources(self.work)['cgroup']
                except OSError as error:
                    failure = failure or f'final cgroup observation failed: {error}'
            record.update(seconds=time.monotonic() - start,
                          observer_cpu_ns=time.process_time_ns() - observer_cpu_start,
                          returncode=child.returncode if child else None, failure=failure)
            self.last_command = dict(record, stdout_path=str(stdout), stderr_path=str(stderr))
            append_json(self.output / 'commands.jsonl', {key: value for key, value in record.items()
                                                       if key not in ('cgroup_before', 'cgroup_after')})
        if failure:
            self.record_failure(RuntimeError(failure), {})
            if record.get('timeout') and record['budget_limited']:
                raise BudgetExpired(failure)
            raise RuntimeError(failure)
        return stdout, stderr

    def record_failure(self, error, context):
        # Also used when the child succeeded but profile/JSON/identity validation
        # failed. The original output must not disappear into an unretained log.
        record = dict(self.last_command or {})
        record.update(reported_error=f'{type(error).__name__}: {error}', validation_context=context)
        for kind in ('stdout', 'stderr'):
            path = Path(record[kind + '_path']) if kind + '_path' in record else None
            if path is not None and path.exists():
                with path.open('rb') as stream:
                    stream.seek(max(0, path.stat().st_size - 8192))
                    record[kind + '_tail'] = stream.read(8192).decode(errors='replace')
                if kind == 'stderr' and record.get('label', '').startswith('stock-build-'):
                    # At most three expected invocations; retain a bounded wider
                    # set if a duplicate/unexpected command caused audit failure.
                    lines, total = [], 0
                    with path.open() as stream:
                        for line in stream:
                            if 'Running `' in line and '--crate-name nazo_state' in line:
                                total += 1
                                if len(lines) < 8:
                                    lines.append(line.rstrip()[:16384])
                    record['observed_first_party_rustc_commands'] = lines
                    record['observed_first_party_command_count'] = total
        write_json(self.output / 'failure.json', record)


def schedule():
    # Exact H panel2 order generation; only the frozen arms/indexes/scale differ.
    rng = random.Random(202612120655)
    windows = []
    for pair in range(3):
        orders = {i: rng.sample(ARMS, len(ARMS)) for i in INDEXES}
        for lane in (0, 1):
            for i in rng.sample(INDEXES, len(INDEXES)):
                order = orders[i]
                for arm in (order[::-1] if lane else order):
                    windows.append(dict(sequence=len(windows), arm=arm, round=2 * pair + lane,
                                        cell=i, definition=panel[i], scale=SCALE))
    return windows


def paired(rows):
    if len(rows) != 126:
        raise RuntimeError('a partial study cannot produce a complete paired summary')
    lookup = {(x['cell'], x['r'], x['arm']): x for x in rows}
    if len(lookup) != len(rows):
        raise RuntimeError('duplicate window identity')
    result = []
    for cell in INDEXES:
        metrics = {}
        for metric in ('qps', 'cpu', 'cli', 'total_cpu', 'p99', 'pss'):
            pairs = {}
            for name, other in [('AA', 'base_alias'), ('AB', 'candidate')]:
                values = [[lookup[cell, r, 'base'][metric], lookup[cell, r, other][metric]]
                          for r in range(6)]
                deltas = [(b / a - 1) * 100 for a, b in values]
                pairs[name] = dict(values=values, paired_percent=deltas,
                                   median_percent=statistics.median(deltas),
                                   max_absolute_percent=max(map(abs, deltas)),
                                   beneficial_pairs=sum(x > 0 if metric == 'qps' else x < 0 for x in deltas))
            pairs['absolute_medians'] = {
                arm: statistics.median(lookup[cell, r, arm][metric] for r in range(6)) for arm in ARMS}
            metrics[metric] = pairs
        result.append(dict(cell=cell, definition=panel[cell], metrics=metrics))
    return {'cells': result, 'screening_gate': screening_gate(result), 'performance_adopted': False,
            'interpretation': 'descriptive six-pair screen; AA is reported, not subtracted or used to delete rows'}


def screening_gate(cells):
    # H 7c4f71a6 results/gate6.txt, made explicit before this run.
    qualified, harms = [], []
    for cell in cells:
        metrics = cell['metrics']
        if cell['cell'] in (0, 1, 2, 3) and all(
                (1 if metric == 'qps' else -1) * metrics[metric]['AB']['median_percent']
                > abs(metrics[metric]['AA']['median_percent']) for metric in ('qps', 'cpu')):
            qualified.append(cell['cell'])
        for metric in ('qps', 'cpu', 'p99'):
            aa, ab = metrics[metric]['AA'], metrics[metric]['AB']
            sign = -1 if metric == 'qps' else 1
            loss = sign * ab['median_percent']
            adverse = sum(sign * value > 0 for value in ab['paired_percent'])
            if loss > 3 and loss > abs(aa['median_percent']) and adverse >= 5:
                harms.append(dict(cell=cell['cell'], metric=metric, median_loss_percent=loss,
                                  adverse_pairs=adverse, aa_noise_percent=abs(aa['median_percent'])))
    eligible = len(qualified) >= 3 and not harms
    return dict(status='FOLLOWUP_ELIGIBLE' if eligible else 'HOLD', qualifying_core_cells=qualified,
                required_core_cells=3, material_harms=harms,
                reason='core 3/4 gate met without gate6 material harm' if eligible else
                       'material harm under gate6' if harms else 'fewer than 3/4 core cells exceed AA on both T and server CPU',
                pss_policy='report all values; no new PSS percentage veto; stable adverse PSS needs cold/anon/file follow-up',
                performance_adopted=False)


def study(args):
    started = time.monotonic()
    work, output, repo = args.work_root.resolve(), args.output.resolve(), args.repository.resolve()
    output.mkdir(parents=True, exist_ok=False)
    status = dict(status='preflight', windows_completed=0, performance_adopted=False)
    runner, rows, phase, context = None, [], None, {'stage': 'preflight'}
    try:
        if sys.platform != 'linux':
            raise RuntimeError('Linux ELF/process CPU/PSS/affinity evidence is required')
        work.mkdir(parents=True, exist_ok=False)
        machine = topology()  # No build or workload if CPU proof is insufficient.
        source_root = (args.source_root or work / 'sources').resolve()
        target_root = (args.target_root or work / 'targets').resolve()
        binary_root = (args.binary_root or work / 'binaries').resolve()
        cargo_home = (args.cargo_home or work / 'cargo-home').resolve()
        for directory in (source_root, target_root, binary_root):
            directory.mkdir(parents=True, exist_ok=False)
        cargo_home.mkdir(parents=True, exist_ok=True)  # Reusing registry data is not a target/ELF reuse.
        env, removed = audit.clean_environment(cargo_home)
        rustc, cargo = ['rustc', '+1.100.0'], ['cargo', '+1.100.0']
        snapshot = resources(work)
        capacity = capacity_contract(snapshot, [('targets', target_root, 20), ('sources', source_root, 1),
                                                ('registry', cargo_home, 2), ('retained-elfs', binary_root, 1)])
        plan = dict(baseline=BASE, candidate=CANDIDATE, trees=TREES, topology=machine,
                    resources_before=snapshot, preflight_capacity=capacity, windows=schedule(), scale=SCALE,
                    window_seconds=WINDOW_SECONDS, build_seconds=BUILD_SECONDS,
                    total_seconds=TOTAL_SECONDS, build_jobs=2, removed_environment_keys=removed,
                    rust='1.100.0', profile='stock --locked --release; O3/ThinLTO/debug1/CGU1',
                    paths=dict(source=str(source_root), target=str(target_root), binary=str(binary_root),
                               cargo_home=str(cargo_home), output=str(output)),
                    resource_guard=dict(memavailable_floor_mib=1536, target_free_floor_mib=512, interval_seconds=0.25),
                    target_free_bytes_before=shutil.disk_usage(target_root).free,
                    client_source_sha256=CLIENT_SHA256, aliases={'base_alias': 'same base ELF/inode'},
                    controller_sources={name: digest(HERE / name) for name in ('screen.py', 'run.py', 'audit.py')},
                    latency='complete pipeline batch nanoseconds, not per-command P99',
                    pss='server smaps_rollup snapshots after warmup and measurement; not peak',
                    client_headroom='100*(1-client_cpu_ns/elapsed_ns/client_logical_cpus); quota/SMT/waiting can limit this interpretation; it is not a capacity proof',
                    remaining_scope='cold allocator, long duration, embedded, main gap and combined leaves remain untested')
        write_json(output / 'plan.json', plan)
        print(json.dumps({'preflight': machine, 'resources': plan['resources_before']}), flush=True)
        if not capacity['qualified']:
            raise CapacityBlocked(capacity)
        runner = Runner(work, output, target_root, started)
        status['status'] = 'building'
        write_json(output / 'status.json', status)
        version, _ = runner.command('rustc-version', [*rustc, '-vV'], work, env, 30)
        rustc_version = version.read_text()
        if '\nrelease: 1.100.0\n' not in '\n' + rustc_version:
            raise RuntimeError('actual rustc is not 1.100.0')
        cargo_version, _ = runner.command('cargo-version', [*cargo, '-V'], work, env, 30)
        if not cargo_version.read_text().startswith('cargo 1.100.0 '):
            raise RuntimeError('actual Cargo is not 1.100.0')
        runner.command('fetch-frozen-sources', ['git', 'fetch', '--no-tags', '--depth=1', REMOTE, BASE, CANDIDATE], repo, env, 180)
        changed, _ = runner.command('source-difference', ['git', 'diff', '--name-only', BASE, CANDIDATE], repo, env, 30)
        expected = ['crates/nazo-state-server/src/diagnostics.rs',
                    'crates/nazo-state-server/src/diagnostics/counter_tests.rs',
                    'docs/convergence/source-manifest.json',
                    'research/pr158-session-a/counter-bank-20261212/CHECKPOINT.md']
        if changed.read_text().splitlines() != expected:
            raise RuntimeError('frozen leaf is not the independent four-path CounterBank difference')
        binaries, builds = {}, {}
        for arm, sha in [('base', BASE), ('candidate', CANDIDATE)]:
            context = dict(stage='source-contract', arm=arm, source_sha=sha)
            source, target = source_root / arm, target_root / arm
            if target.exists() or binary_root.is_relative_to(target):
                raise RuntimeError('target must be a new isolated directory, separate from retained ELFs')
            runner.command('checkout-' + arm, ['git', 'worktree', 'add', '--detach', str(source), sha], repo, env, 120)
            contract = audit.source_contract(source, sha, final=True)
            context.update(actual_source=contract, actual_lock_sha256=digest(source / 'Cargo.lock'))
            if contract['tree'] != TREES[arm] or context['actual_lock_sha256'] != LOCK_SHA256:
                raise RuntimeError('source tree or lockfile identity changed')
            audit.reject_cargo_configuration(source, Path(env['CARGO_HOME']))
            build_env = dict(env, CARGO_TARGET_DIR=str(target))
            before = resources(work)
            builds[arm] = dict(status='building', source=contract, target=str(target),
                               profile_verified=False, resources_before=before)
            write_json(output / 'builds.json', dict(rustc=rustc_version,
                       cargo=cargo_version.read_text().strip(), arms=builds))
            context['stage'] = 'stock-default-build'
            _, log = runner.command('stock-build-' + arm,
                                    [*cargo, 'build', '--locked', '--release',
                                     '-p', 'nazo-state-server', '-vv'], source, build_env, BUILD_SECONDS)
            with log.open() as stream:
                actual_lines = ''.join(line for line in stream if 'Running `' in line
                                       and '--crate-name nazo_state' in line)
            context['stage'] = 'actual-rustc-profile-audit'
            actual = audit.first_party_commands(actual_lines, contract['features'])
            clean, _ = runner.command('source-clean-' + arm, ['git', 'status', '--porcelain', '--untracked-files=no'], source, env, 30)
            if clean.stat().st_size:
                raise RuntimeError('build modified tracked source')
            binary = binary_root / ('server-' + arm)
            shutil.copy2(target / 'release/nazo-state-server', binary)
            binary.chmod(0o555)
            with binary.open('rb') as stream:
                if stream.read(4) != b'\x7fELF':
                    raise RuntimeError('service binary is not an ELF')
            binaries[arm] = binary
            builds[arm] = dict(status='built', profile_verified=True, source=contract,
                               target=str(target), sha256=digest(binary),
                               bytes=binary.stat().st_size, executed_rustc=actual,
                               resources_before=before, resources_after=resources(work))
            write_json(output / 'builds.json', dict(rustc=rustc_version,
                       cargo=cargo_version.read_text().strip(), arms=builds))
        binaries['base_alias'] = binary_root / 'server-base_alias'
        os.link(binaries['base'], binaries['base_alias'])
        if not os.path.samefile(binaries['base'], binaries['base_alias']):
            raise RuntimeError('AA arm is not the identical baseline ELF')
        if digest(HERE / 'client.rs') != CLIENT_SHA256:
            raise RuntimeError('H client source bytes changed')
        client = binary_root / 'client'
        runner.command('compile-original-client', [*rustc, '-O', '--edition=2024',
                       str(HERE / 'client.rs'), '-o', str(client)], work, env, 120)
        client.chmod(0o555)
        write_json(output / 'client.json', dict(source_sha256=CLIENT_SHA256,
                   elf_sha256=digest(client), bytes=client.stat().st_size,
                   flags=['-O', '--edition=2024'], rustc=rustc_version))
        status['status'] = 'measuring'
        write_json(output / 'status.json', status)
        os.sched_setaffinity(0, machine['controller_cpus'] or machine['client_cpus'])
        if set(os.sched_getaffinity(0)) != set(machine['controller_cpus'] or machine['client_cpus']):
            raise RuntimeError('controller placement was silently reduced')
        for item in plan['windows']:
            status['next_window_sequence'] = item['sequence']
            context = dict(stage='window', planned_window=item)
            if runner.deadline - time.monotonic() < WINDOW_SECONDS + 5:
                raise BudgetExpired('not enough budget to start another complete 60-second window')
            directory = work / f'window-{item["sequence"]:03}'
            directory.mkdir()
            phase = directory / 'phase.json'
            request = dict(item, server=str(binaries[item['arm']]), client=str(client),
                           server_cpus=machine['server_cpus'], client_cpus=machine['client_cpus'],
                           controller_cpus=machine['controller_cpus'],
                           phase_file=str(phase))
            request_path = directory / 'request.json'
            write_json(request_path, request)
            out, _ = runner.command(f'window-{item["sequence"]:03}',
                                    [sys.executable, str(HERE / 'run.py'), str(request_path)],
                                    directory, env, WINDOW_SECONDS)
            if out.stat().st_size > 16384:
                raise RuntimeError('window output exceeded the bounded single-row contract')
            row = json.loads(out.read_text())
            if (row['arm'], row['r'], row['cell']) != (item['arm'], item['round'], item['cell']):
                raise RuntimeError('window result identity differs from its frozen schedule')
            row.update(sequence=item['sequence'], valid=True)
            row['cgroup_observation'] = dict(
                scope='whole window: before startup through check/cleanup; ancestor groups can include other work',
                before=runner.last_command['cgroup_before'], after=runner.last_command['cgroup_after'])
            append_json(output / 'rows.jsonl', row)
            rows.append(row)
            status['windows_completed'] = len(rows)
            write_json(output / 'status.json', status)
            print(json.dumps({'valid_windows': len(rows), 'planned_windows': 126,
                              'arm': row['arm'], 'cell': row['cell'], 'round': row['r']}), flush=True)
        context = dict(stage='final-ELF-and-paired-validation')
        for arm in ('base', 'candidate'):
            if digest(binaries[arm]) != builds[arm]['sha256']:
                raise RuntimeError('measured service ELF changed during the screen')
        summary = paired(rows)
        write_json(output / 'pairs.json', summary)
        for cell in summary['cells']:
            compact = {metric: dict(
                absolute_medians={arm: round(value, 3) for arm, value in pairs['absolute_medians'].items()},
                paired_percent_median={name: round(pairs[name]['median_percent'], 6) for name in ('AA', 'AB')},
                beneficial_pairs={name: pairs[name]['beneficial_pairs'] for name in ('AA', 'AB')})
                for metric, pairs in cell['metrics'].items()}
            print(json.dumps({'paired_cell': cell['cell'], 'definition': cell['definition'],
                              'metrics': compact}, separators=(',', ':')), flush=True)
        print(json.dumps({'screening_gate': summary['screening_gate']}), flush=True)
        status.update(status='completed', resources_after=resources(work))
    except BaseException as error:
        status.update(status='blocked' if runner is None else 'incomplete' if isinstance(error, BudgetExpired) else 'invalid',
                      reason=f'{type(error).__name__}: {error}', windows_completed=len(rows))
        if isinstance(error, TopologyBlocked):
            status['observed_topology'] = error.observation
        if isinstance(error, CapacityBlocked):
            status['observed_capacity'] = error.observation
        if work.exists():
            status['resources_after'] = resources(work)
        if phase is not None and phase.exists():
            status['last_window_phase'] = json.loads(phase.read_text())
        if runner is not None:
            runner.record_failure(error, dict(context, last_window_phase=status.get('last_window_phase')))
        print(json.dumps(status, sort_keys=True), flush=True)
        return 1
    finally:
        write_json(output / 'status.json', status)
    print(json.dumps(status, sort_keys=True), flush=True)
    return 0


if __name__ == '__main__':
    def interrupted(_signum, _frame):
        raise KeyboardInterrupt('controller termination requested')
    signal.signal(signal.SIGTERM, interrupted)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository', required=True, type=Path)
    parser.add_argument('--work-root', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--source-root', type=Path)
    parser.add_argument('--target-root', type=Path)
    parser.add_argument('--binary-root', type=Path)
    parser.add_argument('--cargo-home', type=Path)
    sys.exit(study(parser.parse_args()))

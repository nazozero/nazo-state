#!/usr/bin/env python3
"""Frozen, paired default-release study; all results remain descriptive evidence."""
import argparse
import csv
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
from statistics import median
import subprocess
import sys
import time
import traceback
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True
import contracts

BASE_METRICS = ('commands_per_second', 'p99_us', 'cpu_ns', 'rss_kib', 'pss_kib', 'peak_rss_kib')
TCP_METRICS = ('clients_cpu_ns', 'total_cpu_ns', 'clients_rss_kib', 'total_rss_kib',
               'clients_pss_kib', 'total_pss_kib')
COMPARISONS = ('main-native-tcp', 'pr-commands-request', 'paired-native-tcp', 'paired-commands-request')
DRIVER_ENV = ('OWNER', 'VALUE_BYTES', 'KEYS', 'RESIDENT_KEYS', 'KEY_BYTES', 'PIPELINE',
              'BATCH_LIMIT', 'MIN_BATCHES', 'MAX_MS', 'COMMAND_API', 'HISTOGRAM',
              'REQUEST_BYTE_LIMIT', 'HOLD_AFTER_VERIFY', 'WAL_BUDGET_SIGNAL')


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def write_json(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name+'.writing')
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True)+'\n')
    temporary.replace(path)


def utc():
    return time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())


def single_option(tokens, flag):
    values = [tokens[i+1] for i, token in enumerate(tokens[:-1]) if token == flag]
    if len(values) != 1:
        raise RuntimeError(f'expected one {flag}: {values}')
    return values[0]


def codegen_options(tokens):
    result = {}
    for i, token in enumerate(tokens):
        value = tokens[i+1] if token == '-C' and i+1 < len(tokens) else token[2:] if token.startswith('-C') else None
        if value is None:
            continue
        key, _, argument = value.partition('=')
        if key in result:
            raise RuntimeError('duplicate rustc codegen option: '+key)
        result[key] = argument
    return result


def first_party_commands(stderr, expected_features):
    """Read executed rustc commands, never infer release settings from a job name."""
    plain = re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', stderr)
    records = []
    for line in plain.splitlines():
        if ('Running `' not in line
                or not re.search(r'--crate-name (?:nazo_state|nazo_state_server)(?:\s|$)', line)):
            continue
        tokens = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
        crate = single_option(tokens, '--crate-name')
        if crate not in ('nazo_state', 'nazo_state_server'):
            continue
        kind = single_option(tokens, '--crate-type')
        options = codegen_options(tokens)
        required = {'opt-level': '3', 'codegen-units': '1', 'debuginfo': '1'}
        if any(options.get(key) != value for key, value in required.items()):
            raise RuntimeError(f'actual {crate}/{kind} is not default O3/ThinLTO/CGU1/debug1: {options}')
        if options.get('debug-assertions', 'off') not in ('off', 'no', 'false'):
            raise RuntimeError('release debug assertions were overridden')
        if any(key in options for key in ('target-cpu', 'profile-generate', 'profile-use', 'incremental')):
            raise RuntimeError('unplanned compiler profile/CPU override')
        if kind == 'bin' and options.get('lto') != 'thin':
            raise RuntimeError('actual service linker did not use ThinLTO')
        if kind != 'bin':
            # Cargo may defer the library's ThinLTO to the final executable.
            # Both the original flags and the final executable are retained.
            if (options.get('lto') not in (None, 'thin')
                    or (options.get('embed-bitcode') in ('no', 'off', 'false') and 'linker-plugin-lto' not in options)):
                raise RuntimeError('library cannot participate in the checked-in ThinLTO profile')
        actual = sorted(token.split('=', 1)[1].strip('"') for i, token in enumerate(tokens)
                        if i and tokens[i-1] == '--cfg' and token.startswith('feature='))
        wanted = expected_features['core' if crate == 'nazo_state' else 'server']
        if actual != sorted(wanted):
            raise RuntimeError(f'actual rustc feature cfg differs for {crate}/{kind}: {actual} != {wanted}')
        records.append(dict(crate=crate, kind=kind, argv=tokens, codegen=options,
                            features=actual, original=line))
    identities = [(row['crate'], row['kind']) for row in records]
    if sorted(identities) != [('nazo_state', 'lib'), ('nazo_state_server', 'bin'), ('nazo_state_server', 'lib')]:
        raise RuntimeError('expected exactly the executed core library, service library and service binary commands')
    return records



def memory_limits():
    meminfo = {}
    for line in Path('/proc/meminfo').read_text().splitlines():
        key, _, value = line.partition(':')
        fields = value.split()
        if fields and key in ('MemTotal', 'MemAvailable', 'SwapTotal', 'SwapFree'):
            meminfo[key+'_kib'] = int(fields[0])
    cgroups = {}
    root = Path('/sys/fs/cgroup')
    directories = {root}
    for line in Path('/proc/self/cgroup').read_text().splitlines():
        if line.startswith('0::'):
            current = root / line.split('::', 1)[1].lstrip('/')
            if current.is_relative_to(root):
                directories.update([current, *[parent for parent in current.parents if parent.is_relative_to(root)]])
    for directory in sorted(directories):
        values = {}
        for name in ('memory.max', 'memory.current', 'memory.peak', 'memory.events', 'cpu.max'):
            path = directory/name
            try:
                if path.is_file():
                    values[name] = path.read_text().strip()
            except OSError as error:
                values[name] = {'read_error': repr(error)}
        if values:
            cgroups[str(directory)] = values
    return dict(meminfo=meminfo, cgroups=cgroups,
                note='Observed capacity and cgroup counters; no assumption that default CGU1 fits this runner. OOM/time failures are retained without profile fallback.')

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
        disjoint = all(row['core_id'] is not None and row['physical_package_id'] is not None for row in rows)
    else:
        cut = len(allowed)//2
        server, client, disjoint = allowed[:cut], allowed[cut:], False
    return dict(allowed=allowed, logical_topology=rows, server_cpus=server,
                client_cpus=client, disjoint_physical_cores=disjoint,
                physical_host_exclusivity_proven=False)


def metrics_for(surface):
    return BASE_METRICS+(TCP_METRICS if surface.startswith('tcp') else ())


def pair_report(rows, roles, cell):
    result = dict(observed_rows=len(rows), complete=False, valid=False,
                  tail_sample_target_met=False, metric_scope=list(metrics_for(cell['surface'])))
    keys = [(row['block'], row['role']) for row in rows]
    expected = {(block, role) for block in range(4) for role in roles}
    if len(keys) != len(set(keys)):
        raise ValueError('duplicate block/role observation')
    if set(keys) != expected:
        result['missing'] = sorted(expected-set(keys))
        result['unexpected'] = sorted(set(keys)-expected)
        return result
    pairs = [[next(row for row in rows if row['block'] == block and row['role'] == role)
              for role in roles] for block in range(4)]
    result.update(complete=True, valid=all(
        row['final_state_verified'] and (row['mode'] == 'memory' or row['reopen_verified'])
        and row['minimum_batches_met'] and row['time_target_met'] and not row['hit_wal_budget']
        and all(sample['batches'] >= cell['min_batches'] for sample in row['samples']) for row in rows),
        minimum_client_batches=min(sample['batches'] for row in rows for sample in row['samples']),
        all_time_targets_met=all(row['time_target_met'] for row in rows),
        all_minimum_batches_met=all(row['minimum_batches_met'] for row in rows),
        all_wal_budgets_respected=all(not row['hit_wal_budget'] for row in rows),
        wal_budget_observations=[dict(block=row['block'], role=row['role'],
            wal_file_bytes=row.get('wal_file_bytes'), storage_bytes=row.get('storage_bytes'))
            for row in rows if row['hit_wal_budget']],
        tail_sample_target_met=all(row['tail_sample_target_met'] for row in rows),
        tail_low_sample_observations=[dict(block=row['block'], role=row['role'], batches=[s['batches'] for s in row['samples']])
            for row in rows if not row['tail_sample_target_met']],
        cap_observations=[dict(block=row['block'], role=row['role'], cap=row['batch_cap_per_client'])
            for row in rows if row['hit_batch_cap']],
        tail_policy='Low sample P99 is retained and described; it does not change AA eligibility.')
    for metric in metrics_for(cell['surface']):
        values = [(left[metric], right[metric]) for left, right in pairs]
        if any(not isinstance(a, (int, float)) or not isinstance(b, (int, float))
               or not (0 < a < float('inf') and 0 < b < float('inf')) for a, b in values):
            raise RuntimeError('missing, nonpositive or nonfinite measured metric: '+metric)
        ratios = [b/a for a, b in values]
        result[metric] = dict(baseline_median=median(a for a, _ in values),
            candidate_median=median(b for _, b in values), paired_baselines=[a for a, _ in values],
            paired_candidates=[b for _, b in values], paired_ratios=ratios, paired_median=median(ratios),
            paired_deltas=[b-a for a, b in values],
            improved_pairs=[i for i, ratio in enumerate(ratios) if (ratio > 1 if metric == 'commands_per_second' else ratio < 1)],
            adverse_pairs=[i for i, ratio in enumerate(ratios) if (ratio < 1 if metric == 'commands_per_second' else ratio > 1)],
            equal_pairs=[i for i, ratio in enumerate(ratios) if ratio == 1])
    return result


def aa_reasons(report):
    if not report['valid']:
        return ['incomplete, incorrect, actual WAL stop, time target or per-client execution sample floor not met']
    reasons = []
    for metric, (center, maximum) in contracts.AA_LIMITS.items():
        if metric not in report['metric_scope']:
            continue
        value = report[metric]
        if abs(value['paired_median']-1) > center+1e-12:
            reasons.append(metric+': paired median outside frozen AA tolerance')
        if any(abs(ratio-1) > maximum+1e-12 for ratio in value['paired_ratios']):
            reasons.append(metric+': individual pair outside frozen AA tolerance')
    for metric in (m for m in report['metric_scope'] if m.endswith(('rss_kib', 'pss_kib')) and m != 'peak_rss_kib'):
        value = report[metric]
        if any(abs(delta) > max(4096, 0.05*baseline)
               for delta, baseline in zip(value['paired_deltas'], value['paired_baselines'])):
            reasons.append(metric+': pair exceeds max(5%, 4 MiB) AA variation')
    return reasons


def recovery_cases(output):
    rows = re.findall(r'mode=(sync(?:-group)?) disable_group=(true|false) '
        r'explicit_barrier=(true|false) shared=(true|false) width=(\d+) '
        r'recovered_keys=(\d+) writers=(\d+) waves=(\d+) crash_signal=(\d+)', output)
    expected = {(mode, disabled, barrier, shared, str(width))
        for mode, disabled in [('sync', 'false'), ('sync', 'true'), ('sync-group', 'false')]
        for barrier in ('false', 'true') for shared in ('false', 'true')
        for width in (4096, 16384, 65536, 65537)}
    if len(rows) != 48 or {row[:5] for row in rows} != expected:
        raise RuntimeError('recovery oracle did not emit all 48 unique isolated combinations')
    for row in rows:
        if row[5:] != ('1' if row[3] == 'true' else '4', '4', '3', '9'):
            raise RuntimeError('recovery key/writer/wave/actual SIGKILL contract changed')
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
        self.manifests, self.rows = {}, {}
        self.measuring = False
        self.state = dict(status='running', started_utc=utc(), performance_accepted=False)
        self.env = os.environ.copy()
        removed = []
        for key in list(self.env):
            if (key.startswith(('CARGO_', 'NAZO_')) or 'RUSTFLAGS' in key
                    or key in ('RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP',
                               'RUSTC', 'RUSTDOC', *DRIVER_ENV)):
                removed.append(key)
                self.env.pop(key)
        self.env.update(RUSTUP_TOOLCHAIN='1.100.0', CARGO_BUILD_JOBS=str(args.build_jobs),
                        CARGO_INCREMENTAL='0', CARGO_TERM_COLOR='never',
                        CARGO_TARGET_DIR=str(self.target), CARGO_HOME=str(self.work/'cargo-home'))
        self.environment = {key: self.env[key] for key in ('RUSTUP_TOOLCHAIN', 'CARGO_BUILD_JOBS',
                            'CARGO_INCREMENTAL', 'CARGO_TERM_COLOR', 'CARGO_TARGET_DIR', 'CARGO_HOME')}
        self.environment['removed_inherited_keys'] = sorted(removed)
        write_json(self.output/'status.json', self.state)

    def remaining(self):
        value = self.args.budget_seconds-(time.monotonic()-self.started)
        if value <= 0:
            raise BudgetExpired('global research budget exhausted; partial evidence retained')
        return value

    def command(self, label, argv, cwd=None, env=None, timeout=None, cpus=None):
        argv = [str(value) for value in argv]
        if self.measuring and (argv[0] in ('cargo', 'rustc') or argv[0] == getattr(self, 'compiler', None)):
            raise RuntimeError('compiler execution after measurement started is forbidden')
        self.sequence += 1
        base = self.output/'commands'/f'{self.sequence:03}-{label}'
        base.parent.mkdir(exist_ok=True)
        record = dict(command=argv, cwd=str(cwd or ROOT), started_utc=utc(), environment=self.environment,
                      cpus=cpus or sorted(os.sched_getaffinity(0)), affinity_explicit=cpus is not None, timeout=False)
        if env is not None:
            record['command_environment'] = {key: env.get(key) for key in ('NAZO_SERVER_UNDER_TEST', 'NAZO_TEST_DATA_ROOT')}
        launch = argv
        compiling = label.startswith('cargo-') or (argv[0] == getattr(self, 'compiler', None) and '-o' in argv)
        if compiling:
            record['memory_before'] = memory_limits()
            timer = shutil.which('time')
            if timer:
                launch = [timer, '-v', '-o', str(base.with_suffix('.resources')), '--', *argv]
                record['launch_command'] = launch
            else:
                record['resource_timer'] = 'unavailable; cgroup counters retained'
        write_json(base.with_suffix('.json'), record)
        started, child, successful = time.monotonic(), None, False
        try:
            with base.with_suffix('.stdout').open('wb') as stdout, base.with_suffix('.stderr').open('wb') as stderr:
                child = subprocess.Popen(launch, cwd=cwd or ROOT, env=env or self.env,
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
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait()
            record.update(finished_utc=utc(), seconds=time.monotonic()-started, exit=child.returncode if child else None)
            if compiling:
                record['memory_after'] = memory_limits()
            for suffix in ('stdout', 'stderr', 'resources'):
                path = base.with_suffix('.'+suffix)
                if path.exists():
                    record[suffix] = dict(path=str(path.relative_to(self.output)), bytes=path.stat().st_size, sha256=digest(path))
            write_json(base.with_suffix('.json'), record)
        return base.with_suffix('.stdout')

    def git(self, label, *arguments, cwd=None):
        return self.command(label, ['git', *arguments], cwd=cwd).read_text().strip()

    def host_snapshot(self, label):
        destination = self.output/'host'/label
        destination.mkdir(parents=True)
        for name in ('stat', 'loadavg', 'meminfo', 'self/status'):
            source = Path('/proc')/name
            if source.exists():
                (destination/name.replace('/', '-')).write_bytes(source.read_bytes())
        write_json(destination/'at.json', dict(utc=utc(), monotonic_ns=time.monotonic_ns()))
        self.command('processes-'+label, ['ps', '-eo', 'pid,ppid,comm,pcpu,rss'])

    def assert_no_cargo_configuration(self, role):
        directories = [self.measured, *self.measured.parents, Path(self.env['CARGO_HOME'])]
        paths = sorted({str(directory/name) for directory in directories
                        for name in ('.cargo/config', '.cargo/config.toml') if (directory/name).exists()})
        paths += [str(Path(self.env['CARGO_HOME'])/name) for name in ('config', 'config.toml')
                  if (Path(self.env['CARGO_HOME'])/name).exists()]
        write_json(self.output/'builds'/role/'cargo-config-discovery.json', dict(found=paths,
                   policy='No inherited or checked-in Cargo config may silently change this frozen default-profile comparison.'))
        if paths:
            raise RuntimeError('unexpected Cargo configuration; inspect before changing the frozen contract')

    def preflight(self):
        if sys.platform != 'linux':
            raise RuntimeError('Linux process counters and ELF validation are required')
        self.topology = topology()
        self.plan = contracts.make_plan(ROOT, self.args.candidate, self.args.comparison, self.args.segment,
                                        paired_baseline=self.args.paired_baseline)
        self.plan.update(topology=self.topology, environment=self.environment, runner_resources=memory_limits(),
            budget_seconds=self.args.budget_seconds, build_jobs=self.args.build_jobs, cargo_config_overrides=[], driver_flags=contracts.DRIVER_FLAGS,
            resource_failure_policy='Preserve actual compiler OOM/time failure; use different capacity only through a newly reviewed run. Never change ThinLTO, CGU1, optimization or debug profile.',
            measured_path=str(self.measured), target_path=str(self.target),
            source_switch='One exact detached checkout path; clean every local first-party package before the second build.',
            aa_policy='Finish every AA window before any AB; each rejected cell has zero AB windows. No retry or replacement.',
            timing_scope='Whole closed-loop batch including reply checks. Native/API includes its complete process; TCP reports service, client and their sum.',
            memory_scope='RSS/PSS are observed process resident pages; peak RSS includes construction and warmup.',
            retention='Original command stderr/stdout, source contracts, actual rustc/Cargo receipts, full product/driver ELFs and core/service rlibs, all raw cells/histograms, every adverse pair, failures and ACK/SIGKILL/reopen records.',
            binary_retention='Copied and hashed before any timing; immutable paths used for both AA roles and all AB windows.',
            wal_scope='Logical/allocated WAL file bytes, not physical device traffic; per-window limits remain visible.',
            harness={name: dict(bytes=(HERE/name).stat().st_size, sha256=digest(HERE/name))
                     for name in ('framework.py', 'contracts.py', 'measurement.py', 'driver.rs', 'process_metrics.py', 'sync_group_recovery.rs', 'test_controls.py', 'test_framework.py', 'global-performance.workflow.yml', 'frozen-runs.json')},
            infra_head=self.git('infra-head', 'rev-parse', 'HEAD'),
            infra_tree=self.git('infra-tree', 'rev-parse', 'HEAD^{tree}'))
        if self.git('infra-clean', 'status', '--porcelain'):
            raise RuntimeError('freeze and commit the complete harness before a real experiment')
        self.plan['github'] = {key: os.environ.get(key) for key in
            ('GITHUB_SHA', 'GITHUB_REF', 'GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'RUNNER_OS', 'RUNNER_ARCH')}
        write_json(self.output/'plan.json', self.plan)
        self.rustc = self.command('rustc-version', ['rustc', '-Vv']).read_text()
        self.cargo = self.command('cargo-version', ['cargo', '-V']).read_text()
        if not self.rustc.startswith('rustc 1.100.0 '):
            raise RuntimeError('this frozen study requires Rust 1.100.0')
        self.compiler = str(Path(self.command('rustc-real-path', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']).read_text().strip()).resolve())
        with Path(self.compiler).open('rb') as stream:
            if stream.read(4) != b'\x7fELF':
                raise RuntimeError('resolved compiler is not a Linux ELF')
        self.compiler_identity = dict(path=self.compiler, sha256=digest(self.compiler), bytes=Path(self.compiler).stat().st_size)
        if self.command('compiler-version', [self.compiler, '-Vv']).read_text() != self.rustc:
            raise RuntimeError('rustup shim and resolved compiler disagree')
        self.env['RUSTC'] = self.compiler
        self.environment['RUSTC'] = self.compiler
        self.plan['compiler_elf'] = self.compiler_identity
        write_json(self.output/'plan.json', self.plan)
        self.plan_sha256 = digest(self.output/'plan.json')
        for label, argv in [('lscpu', ['lscpu', '--json']), ('filesystem', ['findmnt', '--target', str(self.storage), '--json']),
                            ('disk', ['df', '-B1', str(self.work)]), ('kernel', ['uname', '-a'])]:
            self.command(label, argv)
        self.host_snapshot('before-build')
        self.git('measured-worktree', 'worktree', 'add', '--detach', str(self.measured), self.plan['sources']['baseline']['sha'])

    def retain_binary(self, source, destination, label, elf=False):
        source, destination = Path(source), Path(destination)
        destination.parent.mkdir(parents=True, exist_ok=True)
        before = digest(source)
        shutil.copy2(source, destination)
        if digest(destination) != before or digest(source) != before:
            raise RuntimeError('binary changed while being frozen: '+label)
        if elf:
            with destination.open('rb') as stream:
                if stream.read(4) != b'\x7fELF':
                    raise RuntimeError('expected actual ELF: '+label)
        return dict(path=str(destination), retained_path=str(destination.relative_to(self.output)),
                    source_path=str(source), bytes=destination.stat().st_size, sha256=before, full_payload_retained=True)

    def build(self, role):
        contract = self.plan['sources'][role]
        sha = contract['sha']
        self.state['stage'] = 'build-'+role
        write_json(self.output/'status.json', self.state)
        self.git('checkout-'+role, 'checkout', '--detach', sha, cwd=self.measured)
        if self.git('source-clean-'+role, 'status', '--porcelain', cwd=self.measured):
            raise RuntimeError('measured source must be clean before compilation')
        if self.git('source-tree-'+role, 'rev-parse', 'HEAD^{tree}', cwd=self.measured) != contract['tree']:
            raise RuntimeError('measured tree differs from the frozen source contract')
        output = self.output/'builds'/role
        output.mkdir(parents=True, exist_ok=True)
        self.assert_no_cargo_configuration(role)
        manifest = dict(complete=False, source=dict(head=sha, tree=contract['tree'], dirty=False),
            source_contract=contract, profile=contracts.PROFILE, repository=str(self.measured), cargo_config=[],
            rustc=self.rustc, cargo=self.cargo, compiler_elf=self.compiler_identity,
            driver_source_sha256=digest(HERE/'driver.rs'), environment=self.environment, binaries={},
            artifact_contract='One default-feature service lib+bin Cargo invocation; Native driver links its exact core rlib.')
        write_json(output/'manifest.json', manifest)
        if role == 'baseline' and self.target.exists():
            raise RuntimeError('baseline must start from a fresh target directory')
        metadata_path = self.command('metadata-'+role, ['cargo', 'metadata', '--format-version=1', '--locked'], cwd=self.measured)
        metadata = json.loads(metadata_path.read_text())
        first_party = [package for package in metadata['packages']
                       if Path(package['manifest_path']).resolve().is_relative_to(self.measured)]
        if not first_party:
            raise RuntimeError('metadata did not bind any local first-party packages')
        local_ids = {package['id'] for package in first_party}
        package_specs = sorted({package['name']+'@'+package['version'] for package in first_party})
        write_json(output/'first-party-packages.json', first_party)
        if role != 'baseline':
            self.command('clean-'+role, ['cargo', 'clean', '--release', '--offline', '--locked',
                        *[argument for package in package_specs for argument in ('-p', package)]], cwd=self.measured)
        cargo_json = self.command('cargo-'+role, ['cargo', 'build', '--release', '--locked', '--verbose',
            '--jobs', str(self.args.build_jobs), '--message-format=json-render-diagnostics',
            '-p', 'nazo-state-server', '--lib', '--bin', 'nazo-state-server'], cwd=self.measured)
        shutil.copyfile(cargo_json, output/'cargo.jsonl')
        artifacts = []
        for line in cargo_json.read_text().splitlines():
            row = json.loads(line)
            if row.get('reason') == 'compiler-artifact':
                artifacts.append(row)
        if any(artifact['fresh'] for artifact in artifacts if artifact['package_id'] in local_ids):
            raise RuntimeError('a local first-party artifact was reused instead of rebuilt')

        def unique(name, suffix):
            found = [(artifact, filename) for artifact in artifacts if artifact['target']['name'] == name
                     for filename in artifact['filenames'] if filename.endswith(suffix)]
            if len(found) != 1:
                raise RuntimeError(f'expected one actual {name} {suffix}: {len(found)}')
            return found[0]

        core, core_rlib = unique('nazo_state', '.rlib')
        service, server_rlib = unique('nazo_state_server', '.rlib')
        libc, libc_rlib = unique('libc', '.rlib')
        executable = [artifact for artifact in artifacts if artifact.get('executable')
                      and artifact['target']['name'] == 'nazo-state-server']
        if len(executable) != 1:
            raise RuntimeError('expected exactly one actual service executable')
        expected = contract['features']
        if sorted(core['features']) != expected['core'] or sorted(service['features']) != expected['server'] or sorted(executable[0]['features']) != expected['server']:
            raise RuntimeError('actual Cargo core/service feature graph differs from the arm-specific source contract')
        for artifact in (core, service, executable[0]):
            if artifact['fresh'] or artifact['profile']['opt_level'] != '3' or artifact['profile']['debug_assertions']:
                raise RuntimeError('Cargo first-party artifact is not a fresh optimized release')
            if not Path(artifact['manifest_path']).resolve().is_relative_to(self.measured):
                raise RuntimeError('first-party compiler artifact came from a different source checkout')
        actual_commands = first_party_commands(cargo_json.with_suffix('.stderr').read_text(), expected)
        write_json(output/'first-party-rustc.json', actual_commands)
        (output/'first-party-rustc.txt').write_text('\n'.join(row['original'] for row in actual_commands)+'\n')
        manifest.update(artifacts=artifacts, core_features=core['features'], server_features=service['features'],
            local_first_party_packages=package_specs, actual_rustc_commands=actual_commands, linked_rlibs={})
        for name, path in [('nazo_state', core_rlib), ('nazo_state_server', server_rlib), ('libc', libc_rlib)]:
            manifest['linked_rlibs'][name] = self.retain_binary(path, output/'rlibs'/Path(path).name, role+'-'+name)
        manifest['binaries']['server'] = self.retain_binary(executable[0]['executable'], output/'bin'/'server', role+'-server', elf=True)
        write_json(output/'manifest.json', manifest)
        dependency_directories = sorted({str(Path(filename).parent) for artifact in artifacts for filename in artifact['filenames']})
        drivers = [('native-driver', None)]
        if contracts.uses_commands(self.args.comparison):
            drivers.append(('commands-driver', 'embedded_commands'))
        for label, cfg in drivers:
            binary = self.work/'drivers'/role/label
            binary.parent.mkdir(parents=True, exist_ok=True)
            argv = [self.compiler, *contracts.DRIVER_FLAGS, '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)']
            if cfg:
                argv += ['--cfg', cfg]
            argv += [argument for directory in dependency_directories for argument in ('-L', 'dependency='+directory)]
            argv += ['--extern', 'nazo_state='+core_rlib, '--extern', 'libc='+libc_rlib]
            if cfg:
                argv += ['--extern', 'nazo_state_server='+server_rlib]
            argv += [str(HERE/'driver.rs'), '-o', str(binary)]
            self.command(role+'-'+label, argv)
            record = self.retain_binary(binary, output/'bin'/label, role+'-'+label, elf=True)
            record['actual_command'] = argv
            record['linked_rlibs'] = {name: manifest['linked_rlibs'][name]['sha256']
                                     for name in ('nazo_state', 'libc', *(['nazo_state_server'] if cfg else []))}
            manifest['binaries'][label] = record
            write_json(output/'manifest.json', manifest)
        if self.git('head-after-'+role, 'rev-parse', 'HEAD', cwd=self.measured) != sha or self.git('clean-after-'+role, 'status', '--porcelain', cwd=self.measured):
            raise RuntimeError('source changed while compiling')
        manifest['native_shards'] = int(self.command(role+'-shards', [manifest['binaries']['native-driver']['path'], 'shards'],
            cpus=self.topology['server_cpus'], timeout=30).read_text())
        manifest['complete'] = True
        write_json(output/'manifest.json', manifest)
        self.manifests[role] = manifest
        self.command('disk-after-'+role, ['df', '-B1', str(self.work)])

    def shared_wire(self):
        binary = self.work/'wire-driver'
        libc = self.manifests['baseline']['linked_rlibs']['libc']
        argv = [self.compiler, *contracts.DRIVER_FLAGS, '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)',
                '--cfg', 'wire_only', '--extern', 'libc='+libc['path'], str(HERE/'driver.rs'), '-o', str(binary)]
        self.command('shared-wire-driver', argv)
        record = self.retain_binary(binary, self.output/'builds'/'shared'/'wire-driver', 'shared-wire-driver', elf=True)
        record['actual_command'] = argv
        record['product_dependencies'] = []
        record['signal_runtime_dependency'] = dict(name='libc', source_role='baseline',
            sha256=libc['sha256'], retained_path=libc['retained_path'])
        for role, manifest in self.manifests.items():
            manifest['binaries']['wire-driver'] = record
            write_json(self.output/'builds'/role/'manifest.json', manifest)

    def validate_builds(self):
        for field in ('profile', 'driver_source_sha256', 'native_shards', 'rustc', 'cargo', 'cargo_config'):
            if len({json.dumps(manifest[field], sort_keys=True) for manifest in self.manifests.values()}) != 1:
                raise RuntimeError('build contract differs across arms: '+field)
        # Each graph must equal its source contract. Historical unconditional
        # modules need not have the new source's nine public feature labels.
        for role, manifest in self.manifests.items():
            if not manifest['complete']:
                raise RuntimeError('incomplete build: '+role)
            for binary in [*manifest['binaries'].values(), *manifest['linked_rlibs'].values()]:
                if digest(binary['path']) != binary['sha256']:
                    raise RuntimeError('retained build artifact changed')
        wires = [manifest['binaries']['wire-driver'] for manifest in self.manifests.values()]
        if len({(row['path'], row['sha256']) for row in wires}) != 1:
            raise RuntimeError('TCP arms must use the identical shared wire ELF')
        if digest(self.output/'plan.json') != self.plan_sha256:
            raise RuntimeError('frozen plan was modified')
        for name, identity in self.plan['harness'].items():
            if digest(HERE/name) != identity['sha256']:
                raise RuntimeError('frozen harness input changed: '+name)

    def correctness(self):
        source = HERE/'sync_group_recovery.rs'
        binary = self.work/'sync-group-recovery'
        argv = [self.compiler, *contracts.DRIVER_FLAGS, '--test', str(source), '-o', str(binary)]
        self.command('recovery-oracle-build', argv)
        listing = self.command('recovery-oracle-list', [str(binary), '--list'], timeout=30).read_text()
        if [line for line in listing.splitlines() if line.endswith(': test')] != ['concurrent_sync_values_survive_ack_and_barrier_reopen: test']:
            raise RuntimeError('unexpected recovery oracle test list')
        evidence = dict(source_sha256=digest(source), command=argv,
            binary=self.retain_binary(binary, self.output/'builds'/'shared'/'sync-group-recovery', 'recovery-oracle', elf=True), cases={})
        for role, manifest in self.manifests.items():
            env = dict(self.env, NAZO_SERVER_UNDER_TEST=manifest['binaries']['server']['path'], NAZO_TEST_DATA_ROOT=str(self.storage))
            log = self.command('recovery-oracle-'+role, [evidence['binary']['path'], '--nocapture', '--test-threads=1'], env=env, timeout=600)
            observed = recovery_cases(log.read_text())
            if 'test result: ok.' not in log.read_text():
                raise RuntimeError('recovery oracle did not complete all 48 isolated controls')
            evidence['cases'][role] = dict(completed_cases=len(observed), combinations=observed,
                log_sha256=digest(log), server_sha256=manifest['binaries']['server']['sha256'])
            write_json(self.output/'recovery-oracle.json', evidence)

    def release_build_target(self):
        # This new target belongs exclusively to this study. Every executable
        # and every rlib used directly by a driver is already retained above.
        if self.target.parent != self.work or self.target.name != 'target' or self.target.is_symlink():
            raise RuntimeError('refuse to remove a non-owned build target')
        self.validate_builds()
        before = self.command('owned-target-size', ['du', '-sb', str(self.target)]).read_text().strip()
        shutil.rmtree(self.target)
        write_json(self.output/'target-release.json', dict(path=str(self.target), completed_utc=utc(),
            before=before, released=True, artifacts_frozen_before_release=True,
            note='Only this study target was removed; no other workspace, Cargo cache or runner directories were touched.'))
        self.command('disk-before-measurement', ['df', '-B1', str(self.work)])

    def phase(self, phase, harness, eligible=None):
        self.state['stage'] = 'measure-'+phase
        write_json(self.output/'status.json', self.state)
        roles = ['baseline_a', 'baseline_b'] if phase == 'aa' else ['baseline', 'candidate']
        self.rows[phase] = []
        directory = self.output/'measurements'/phase
        directory.mkdir(parents=True)
        panel = {cell['id']: cell for cell in self.plan['cells']}
        for cell in panel.values():
            (directory/cell['id']).mkdir()
            write_json(directory/cell['id']/'metadata.json', dict(cell=cell, roles=roles, blocks=4,
                topology=self.topology, profile=contracts.PROFILE, plan_sha256=self.plan_sha256,
                aa_eligible=True if phase == 'aa' else cell['id'] in eligible))
        reports = []
        try:
            with (directory/'runs.jsonl').open('w') as log, (directory/'attempts.jsonl').open('w') as attempts:
                for item in (item for item in self.plan['schedule'] if item['phase'] == phase):
                    if phase == 'ab' and item['cell_id'] not in eligible:
                        print(json.dumps(dict(**item, status='skipped-aa-ineligible', observed=False)), file=attempts, flush=True)
                        continue
                    self.remaining()
                    cell = panel[item['cell_id']]
                    options = SimpleNamespace(storage=self.storage, server_cpus=self.topology['server_cpus'],
                        client_cpus=self.topology['client_cpus'], keys=cell['keys'], tcp4_keys=cell['keys'],
                        value_bytes=cell['value_bytes'], tcp4_value_bytes=cell['value_bytes'], resident_keys=None,
                        key_bytes=cell['key_bytes'], pipeline=cell['pipeline'], shared_reads=cell.get('shared_reads', False),
                        max_wal_mib=cell['max_wal_mib'], max_batches=cell['max_batches'], min_batches=cell['min_batches'],
                        tail_min_batches=cell['tail_min_batches'], max_ms=cell['max_ms'], ms=cell['ms'],
                        timeout=min(max(120, cell['max_ms']//1000+60), max(1, int(self.remaining()))), retain_raw=True)
                    attempt = dict(**item, started_utc=utc(), status='running')
                    print(json.dumps(attempt), file=attempts, flush=True)
                    print(json.dumps(dict(event='run-start', **item)), flush=True)
                    try:
                        row = harness.run_cell(options, self.manifests[item['source']],
                            self.manifests['baseline']['binaries']['wire-driver']['path'],
                            (cell['surface'], cell['mode'], cell['workload']), item['role'], item['block'], directory/cell['id'])
                    except BaseException as error:
                        print(json.dumps(dict(**item, finished_utc=utc(), status='failed', error=repr(error))), file=attempts, flush=True)
                        raise
                    row.update(cell_id=cell['id'], phase=phase, source=item['source'],
                        source_sha=self.plan['sources'][item['source']]['sha'], plan_sha256=self.plan_sha256,
                        binaries={name: record['sha256'] for name, record in self.manifests[item['source']]['binaries'].items()})
                    self.rows[phase].append(row)
                    print(json.dumps(row), file=log, flush=True)
                    print(json.dumps(dict(**item, finished_utc=utc(), status='completed')), file=attempts, flush=True)
        finally:
            for cell in panel.values():
                report = pair_report([row for row in self.rows[phase] if row['cell_id'] == cell['id']], roles, cell)
                report.update(cell=cell, roles=roles)
                if phase == 'aa':
                    report['aa_reasons'] = aa_reasons(report)
                else:
                    report['aa_eligible'] = cell['id'] in eligible
                    report['review_alerts'] = []
                    if report['valid']:
                        report['review_alerts'] = [metric for metric, limit in contracts.AB_ALERTS.items()
                            if metric in report['metric_scope'] and
                            (1-report[metric]['paired_median'] if metric == 'commands_per_second' else report[metric]['paired_median']-1) > limit]
                        report['review_alerts'] += [metric for metric in report['metric_scope']
                            if metric.endswith(('rss_kib', 'pss_kib')) and metric != 'peak_rss_kib'
                            and median(report[metric]['paired_deltas']) > max(1024, 0.05*report[metric]['baseline_median'])]
                    if not report['aa_eligible'] and report['observed_rows'] != 0:
                        raise RuntimeError('AA-ineligible cell acquired an AB observation')
                reports.append(report)
            write_json(directory/'summary.json', reports)
            with (directory/'paired.csv').open('w', newline='') as stream:
                writer = csv.writer(stream)
                writer.writerow(['cell', 'metric', 'baseline_median', 'candidate_median', 'paired_median',
                                 'pair0', 'pair1', 'pair2', 'pair3', 'adverse_pairs', 'valid', 'tail_sample_target_met'])
                for report in reports:
                    if report['complete']:
                        for metric in report['metric_scope']:
                            value = report[metric]
                            writer.writerow([report['cell']['id'], metric, value['baseline_median'], value['candidate_median'],
                                value['paired_median'], *value['paired_ratios'], json.dumps(value['adverse_pairs']),
                                report['valid'], report['tail_sample_target_met']])
        return reports

    def run(self):
        self.preflight()
        for role in ('baseline', 'candidate'):
            self.build(role)
        self.shared_wire()
        self.validate_builds()
        self.correctness()
        self.release_build_target()
        self.state['build_and_correctness_completed_utc'] = utc()
        write_json(self.output/'status.json', self.state)
        spec = importlib.util.spec_from_file_location('global_default_measurement', HERE/'measurement.py')
        harness = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(harness)
        self.host_snapshot('before-measurement')
        os.environ.clear()
        os.environ.update(self.env)
        os.sched_setaffinity(0, self.topology['client_cpus'])
        self.measuring = True
        aa = self.phase('aa', harness)
        eligible = {report['cell']['id'] for report in aa if not report['aa_reasons']}
        write_json(self.output/'aa-eligibility.json', dict(frozen_utc=utc(), plan_sha256=self.plan_sha256,
            eligible=sorted(eligible), rejected={report['cell']['id']: report['aa_reasons'] for report in aa if report['aa_reasons']},
            all_aa_windows_finished_before_any_ab=True, retry=False))
        ab = self.phase('ab', harness, eligible)
        self.validate_builds()
        self.host_snapshot('after-measurement')
        incomplete = [report['cell']['id'] for report in ab if report['aa_eligible'] and not report['valid']]
        rejected = len(aa)-len(eligible)
        self.state.update(status='complete-descriptive-only' if not rejected and not incomplete else 'inconclusive-partial-aa-or-execution',
            aa_eligible_cells=len(eligible), aa_rejected_cells=rejected, incomplete_ab_cells=incomplete,
            tail_insufficient_cells=[report['cell']['id'] for report in ab if report['aa_eligible'] and not report['tail_sample_target_met']],
            performance_accepted=False)
        return 0 if not rejected and not incomplete else 2

    def finish(self):
        if hasattr(self, 'topology'):
            os.sched_setaffinity(0, self.topology['allowed'])
        self.state.update(finished_utc=utc(), elapsed_seconds=time.monotonic()-self.started,
                          observed_rows={phase: len(rows) for phase, rows in self.rows.items()})
        write_json(self.output/'status.json', self.state)
        (self.output/'REPORT.md').write_text(
            '# Default release paired research\n\nStatus: **'+self.state['status']+'**.\n\n'
            'Read plan.json, exact build manifests, aa-eligibility.json, all measurements/*/summary.json, paired.csv and raw cell records. '
            'The checked-in default release profile is verified against actual rustc commands. Native drivers use the core rlib from the same full service build. '
            'Every AA window precedes every AB window; rejected cells have zero AB samples. No AA subtraction, repeated sampling, or dropped adverse pair is used. '
            'All product/driver ELFs, directly linked core/service/libc rlibs, original stderr, histograms, process CPU/RSS/PSS and ACK/SIGKILL/reopen evidence are retained. '
            'TCP CPU and resident pages include separate service, client and summed views. P99 covers whole closed-loop batches including checks; low sample counts remain uncertain. '
            'A completed panel is descriptive evidence, not automatic acceptance, proof of physical host isolation, physical power-loss durability or a global Pareto optimum.\n')
        files = {str(path.relative_to(self.output)): dict(bytes=path.stat().st_size, sha256=digest(path))
                 for path in sorted(self.output.rglob('*')) if path.is_file() and path.name != 'files.sha256.json'}
        write_json(self.output/'files.sha256.json', files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--comparison', required=True, choices=COMPARISONS)
    parser.add_argument('--segment', required=True, choices=('memory', 'write', 'sync', 'large', 'api'))
    parser.add_argument('--paired-baseline')
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--work', type=Path)
    parser.add_argument('--budget-seconds', type=int, default=14400)
    parser.add_argument('--build-jobs', type=int, default=2)
    parser.add_argument('--plan-only', action='store_true', help='Resolve exact Git/source contracts only; no compile, service or benchmark.')
    args = parser.parse_args()
    if not 60 <= args.budget_seconds <= 18000 or not 1 <= args.build_jobs <= 16:
        parser.error('budget must be 60..18000 seconds and build-jobs 1..16')
    if args.plan_only:
        plan = contracts.make_plan(ROOT, args.candidate, args.comparison, args.segment, paired_baseline=args.paired_baseline)
        if args.output.exists():
            parser.error('plan output already exists')
        write_json(args.output, plan)
        print(json.dumps(dict(status='plan-only', output=str(args.output), cells=len(plan['cells']),
                              scheduled_rows=plan['rows_if_all_eligible'], product_execution=False)))
        return 0
    if args.work is None:
        parser.error('--work is required for execution')
    output, work = args.output.resolve(), args.work.resolve()
    if output == work or work in output.parents or output in work.parents:
        parser.error('artifact output must be separate from work/build/storage paths')
    if ROOT in output.parents or ROOT in work.parents or output == ROOT or work == ROOT:
        parser.error('keep output and work outside the infrastructure checkout')
    study = Study(args)
    def expired(signum, frame):
        raise BudgetExpired('global deadline or termination; partial evidence retained')
    signal.signal(signal.SIGALRM, expired)
    signal.signal(signal.SIGTERM, expired)
    signal.setitimer(signal.ITIMER_REAL, args.budget_seconds)
    try:
        code = study.run()
    except BaseException as error:
        study.state.update(status='inconclusive-budget' if isinstance(error, BudgetExpired) else 'failed-stage', error=repr(error))
        (study.output/'failure.txt').write_text(traceback.format_exc())
        code = 2
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        study.finish()
    print(json.dumps(study.state), flush=True)
    return code


if __name__ == '__main__':
    sys.exit(main())

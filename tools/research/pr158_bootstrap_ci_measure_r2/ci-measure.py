"""One fresh CI-host Lua panel from exact existing CI binaries; no compilation."""
import argparse
from collections import Counter
import copy
import hashlib
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import platform
import random
import shutil
import signal
import subprocess
import sys
import tarfile
import time

HERE = Path(__file__).resolve().parent
HELPERS_HEAD = 'bf6e5fc93d5319d31448ca280ddca039ebcfb3fd'
RUSTC_COMMIT = '0ef1bc386059596dada8fb65b50425aab2ea637a'
CASE_SHA = '6cf49319a6852f8f430c2aebaf0bdad0cf728bdf3658864b7266e9f63985c005'
PRODUCTS = {
    'head': dict(source='ff77e624151ad976ce7ef4440fe2a95b3e96c507',
                 tree='82962894fa8e6c5352cd4571bdc129732144ab45',
                 harness=HELPERS_HEAD, run_id=48792679516,
                 artifact='pr158-o3-ubuntu2404-head-48792679516',
                 archive_sha256='f216ecf89dc1d68977147cd5414584e15e4cf45d4d4d482b03a955eeb74ab27d',
                 archive_bytes=209145608,
                 manifest_sha256='47dee08a7ee1a06126ca77424282992f94f15d9551befe5686c8c39bc373b539'),
    'bootstrap': dict(source='ce3f284a4deaa62acdb82c5ff1a81b51150357c2',
                 tree='d7833ed8d0677d23e681deb44a7de74d9ad72756',
                 harness='683023314c9de7917f26d11028631982b12a8d9d', run_id=48801968337,
                 artifact='pr158-o3-bootstrap-head-48801968337',
                 archive_sha256='df3354389f8bb419f0acc9652587f3622b293260727bde21b2707b9b05681aa6',
                 archive_bytes=209174836,
                 manifest_sha256='13da61cc79d887ddb2a94e6e7e5cf842677c0eaaa9d4592bd41157e69c5e7861'),
}
ROLES = {'p0': 'head', 'c0': 'bootstrap', 'p1': 'head'}
SERVER_FEATURES = ['default', 'json', 'probabilistic', 'sentinel', 'timeseries', 'vector']
NATIVE_FEATURES = ['fixed-clock', 'json', 'key-watch', 'persistence',
                   'probabilistic', 'search', 'timeseries', 'vector']
PROFILE = dict(opt_level='3', debuginfo=1, debug_assertions=False,
               overflow_checks=False, test=False)


def require(value, message):
    if not value:
        raise ValueError(message)


def sha(path):
    with Path(path).open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def identity(path):
    path = Path(path).resolve()
    return dict(path=str(path), bytes=path.stat().st_size, sha256=sha(path))


def read(path):
    return json.loads(Path(path).read_text())


def save(path, value):
    path = Path(path)
    pending = path.with_name(path.name + '.pending')
    pending.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
    pending.replace(path)


def import_product(label, artifacts, private):
    """Adapt the verified reset-2 importer; original downloaded records stay intact."""
    contract = PRODUCTS[label]
    container = artifacts / label
    packed = container / 'artifact-head.tar.gz'
    archive_record = read(container / 'artifact-head.archive.json')
    require(archive_record.get('complete') is True and archive_record['role'] == 'head'
            and archive_record['archive_policy'] == 'quiescent_build_and_logs',
            'artifact is not a complete, quiescent service build')
    require(archive_record['sha256'] == sha(packed) == contract['archive_sha256']
            and archive_record['bytes'] == packed.stat().st_size == contract['archive_bytes'],
            'downloaded archive is not the exact planned artifact')
    destination = private / 'imports' / label
    destination.mkdir(parents=True, exist_ok=False)
    with tarfile.open(packed, 'r:gz') as archive:
        members = archive.getmembers()
        names = [member.name for member in members]
        require(len(names) == len(set(names)), 'duplicate archive members')
        inventory = json.loads(archive.extractfile('head/inventory.json').read())
        expected = {'head/' + row['path']: row for row in inventory['files']}
        require(inventory.get('complete') is True and inventory['role'] == 'head'
                and len(expected) == len(inventory['files'])
                and set(names) == set(expected) | {'head/inventory.json'},
                'archive inventory is incomplete or differs from members')
        for member in members:
            name = PurePosixPath(member.name)
            require(member.isfile() and not name.is_absolute() and '..' not in name.parts,
                    'archive member is not a safe regular file')
            target = destination / member.name
            require(target.resolve().is_relative_to(destination.resolve()), 'archive path escapes destination')
            target.parent.mkdir(parents=True, exist_ok=True)
            with archive.extractfile(member) as source, target.open('xb') as sink:
                shutil.copyfileobj(source, sink)
            if member.name in expected:
                row = expected[member.name]
                require(row['bytes'] == target.stat().st_size and row['sha256'] == sha(target),
                        'archive member differs from its original inventory')
            target.chmod(0o755 if member.mode & 0o111 else 0o644)
    base = destination / 'head'
    ci = read(base / 'ci-execution.json')
    require(ci == read(container / 'artifact-head/ci-execution.json'), 'inner/outer CI records differ')
    require(ci['actual_head'] == ci['expected_head'] == contract['source']
            and ci['harness_head'] == contract['harness']
            and ci.get('complete') is True and ci['exit_code'] == 0 and not ci['timed_out']
            and ci['build_artifacts_quiescent'] and ci['product_benchmarks_executed'] is False
            and RUSTC_COMMIT in ci['compiler'] and '2.39' in ci['system_runtime']['glibc'],
            'original CI source/compiler/completion contract differs')
    manifest_path = base / 'build/manifest.json'
    require(sha(manifest_path) == ci['manifest_sha256'] == contract['manifest_sha256'],
            'normal manifest is not the pinned original')
    manifest = read(manifest_path)
    require(manifest.get('complete') is True
            and manifest['builder_kind'] == 'single-normal-cargo-recovery-r3'
            and manifest['normal_libraries'] == manifest['linked_artifact_identities_after'],
            'normal dependency/link completion differs')
    normal = manifest['base']
    require(normal.get('complete') is True
            and normal['builder_kind'] == manifest['builder_kind']
            and normal['source']['head'] == contract['source']
            and normal['source']['head_tree'] == contract['tree']
            and normal['source']['dirty'] is False and not normal['source']['untracked']
            and normal['profile'] == 'ci-release' and normal['native_only'] is False
            and normal['checked_in_release_profile'] == {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
            and normal['service_codegen_units'] == 128,
            'normal source/tree/full-release contract differs')
    for key in ('base_manifest', 'preclean_receipt', 'controls_manifest'):
        require(sha(base / 'build' / Path(manifest[key + '_path']).name)
                == manifest[key + '_sha256'], 'original companion record changed')
    require(read(base / 'build' / Path(manifest['base_manifest_path']).name) == manifest['base'],
            'inline normal record differs from its retained file')
    rows = manifest['base']['artifacts']['normal']
    require(all(row['profile']['test'] is False for row in rows), 'test producer in normal build')
    for name, kind, features in (('nazo_state', ['lib'], NATIVE_FEATURES),
                                ('nazo_state_server', ['lib'], SERVER_FEATURES),
                                ('nazo-state-server', ['bin'], SERVER_FEATURES)):
        selected = [row for row in rows if row['target']['name'] == name and row['target']['kind'] == kind]
        require(len(selected) == 1 and selected[0]['profile'] == PROFILE
                and selected[0]['fresh'] is False and sorted(selected[0]['features']) == features,
                'normal first-party feature/profile/freshness contract differs')
    for entry in manifest['binaries'].values():
        binary = base / 'build' / Path(entry['path']).name
        require(sha(binary) == entry['sha256']
                and binary.stat().st_size == expected['head/build/' + binary.name]['bytes']
                and entry.get('bytes', binary.stat().st_size) == binary.stat().st_size,
                'original executable identity changed')
    return dict(label=label, contract=contract, base=str(base), manifest=identity(manifest_path),
                archive=identity(packed), inventory=identity(base / 'inventory.json'),
                ci=ci, files_verified=len(expected))


def localize_role(role, product, private, public, common):
    """New equal-length role paths; no original record or executable is rewritten."""
    base = Path(product['base']) / 'build'
    original = base / 'manifest.json'
    manifest = copy.deepcopy(read(original))
    require(manifest['source_hashes'] == common.hashes(), 'artifact does not use the exact frozen R3 helper')
    target = private / 'roles' / role
    target.mkdir(parents=True, exist_ok=False)
    changes = []

    def binaries(record, prefix):
        for name, entry in record['binaries'].items():
            old = entry['path']
            source = base / Path(old).name
            destination = target / (prefix + name)
            require(sha(source) == entry['sha256'] and os.access(source, os.X_OK),
                    'source executable differs before localization')
            os.link(source, destination)
            require(sha(destination) == entry['sha256'], 'role hardlink differs')
            entry['path'] = str(destination)
            changes.append(dict(field=prefix + 'binaries.' + name + '.path', old=old, new=str(destination)))

    binaries(manifest, '')
    controls = read(base / Path(manifest['controls_manifest_path']).name)
    binaries(controls, 'control-')
    controls_path = public / ('controls-' + role + '.json')
    save(controls_path, controls)
    for key in ('base_manifest', 'preclean_receipt', 'controls_manifest'):
        old = manifest[key + '_path']
        if key == 'controls_manifest':
            localized = controls_path
        else:
            localized = public / (key + '-' + role + '.json')
            shutil.copy2(base / Path(old).name, localized)
        manifest[key + '_path'] = str(localized)
        changes.append(dict(field=key + '_path', old=old, new=str(localized)))
    old_hash = manifest['controls_manifest_sha256']
    manifest['controls_manifest_sha256'] = sha(controls_path)
    changes.append(dict(field='controls_manifest_sha256', old=old_hash, new=sha(controls_path)))
    path = public / ('manifest-' + role + '.json')
    save(path, manifest)
    common.check_manifest(path)
    return dict(role=role, product=product['label'], original=identity(original), localized=identity(path),
                binaries=manifest['binaries'], changes=changes)


def group_exists(group):
    try:
        os.killpg(group, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def wait_absent(group, seconds=3):
    end = time.monotonic() + seconds
    while group_exists(group) and time.monotonic() < end:
        time.sleep(0.05)
    return not group_exists(group)


def run_owned(command, cwd, private, checkpoint, execution, deadline):
    """The versioned runner/launcher and exact R3 drivers do not start nested sessions."""
    stage = dict(command=command, complete=False, spawn_attempted=False, owned_group=None,
                 exit_code=None, timed_out=False, interruption=None, signals=[], waited=False,
                 quiescent=False, started_unix=time.time())
    execution['runner'] = stage
    checkpoint()
    child = None
    try:
        with (private / 'runner.stdout.log').open('x') as stdout, (private / 'runner.stderr.log').open('x') as stderr:
            stage['spawn_attempted'] = True
            checkpoint()
            try:
                child = subprocess.Popen(command, cwd=cwd, stdout=stdout, stderr=stderr,
                                         start_new_session=True)
                stage['owned_group'] = child.pid
                checkpoint()
                child.wait(timeout=max(0.01, deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                stage['timed_out'] = True
                raise
            except BaseException as error:
                stage['interruption'] = dict(type=type(error).__name__, message=str(error))
                raise
            finally:
                if child is not None:
                    for sig, seconds in ((signal.SIGINT, 30), (signal.SIGTERM, 30), (signal.SIGKILL, 5)):
                        # Never signal a previously reaped PID/PG number.
                        if child.poll() is not None:
                            break
                        stage['signals'].append(dict(signal=sig.name, sent_unix=time.time()))
                        try:
                            os.killpg(child.pid, sig)
                        except ProcessLookupError:
                            pass
                        try:
                            child.wait(timeout=seconds)
                        except subprocess.TimeoutExpired:
                            continue
                    if child.poll() is not None:
                        child.wait()
                        stage['waited'] = True
                        stage['quiescent'] = wait_absent(child.pid)
                    stage['exit_code'] = child.returncode
    finally:
        stage['ended_unix'] = time.time()
        stage['cleanup_scope'] = ('Only this runner process group. The pinned runner and explicit-budget server helper '
                                  'have no nested setsid/session creation. After reap, only absence is checked.')
        stage['complete'] = (stage['exit_code'] == 0 and not stage['timed_out']
                             and stage['interruption'] is None and stage['quiescent'])
        checkpoint()
    require(stage['complete'], 'runner did not complete cleanly and quiescently')


def verify_panel(panel, plan):
    metadata = read(panel / 'metadata.json')
    rows = [json.loads(line) for line in (panel / 'runs.jsonl').read_text().splitlines()]
    require(metadata.get('complete') is True and len(rows) == 144, 'panel incomplete; keep partial evidence')
    require([(row['block'], row['role'], row['case']['id']) for row in rows]
            == [tuple(value) for value in plan['order']], 'actual randomized order differs')
    require(metadata['measurement_adapter']['schema'] == plan['measurement_adapter']['schema']
            and metadata['measurement_adapter']['sources'] == plan['measurement_adapter']['sources']
            and metadata['measurement_adapter']['connection_limit']
                == plan['measurement_adapter']['connection_limit'],
            'actual measurement adapter contract differs')
    for row in rows:
        require(row['case']['mode'] == row['effective_mode'] == 'memory'
                and row['final_state_verified'] and row['minimum_batches_met']
                and row['time_target_met'] and row['p99_reportable'] and not row['smoke'],
                'cell correctness/time/sample contract failed')
        destination = Path(row['evidence_directory'])
        exits = read(destination / 'driver-exits.json')
        require(len(exits) == row['clients']
                and [item['client'] for item in exits] == list(range(row['clients']))
                and all(item['waited'] and item['exit_code_before_cleanup'] == 0
                        and item['exit_code_after_wait'] == 0 and not item['kill_requested']
                        for item in exits), 'successful cell driver exit evidence differs')
        if row['case']['surface'].startswith('tcp'):
            launch = read(destination / 'server-initial.json')
            cpus = plan['affinity']['service_cpus']
            limit = max(row['clients'] + 1, len(cpus))
            require(launch['complete'] and launch['startup_ready'] and launch['body_returned']
                    and launch['failure'] is None and launch['cleanup']['waited']
                    and launch['cleanup']['kill_requested']
                    and launch['startup_exit_code'] is None
                    and launch['exit_code_before_server_cleanup'] is None
                    and launch['exit_code_after_wait'] == -signal.SIGKILL
                    and launch['stdout_eof_after_wait']
                    and launch['service_affinity'] == launch['observed_leader_affinity'] == cpus
                    and launch['connection_limit'] == limit
                    and launch['measured_clients'] == row['clients']
                    and launch['readiness_probe_headroom'] == 1
                    and launch['command'][1:] == ['127.0.0.1:0', str(limit)],
                    'TCP connection budget, affinity or server exit evidence differs')
            require(Path(launch['stdout_path']).is_file() and Path(launch['stderr_path']).is_file(),
                    'TCP stdout/stderr preservation missing')
        samples = read(destination / 'samples.json')
        require(samples == row['samples'] and read(destination / 'resources.json') == row['resources'],
                'retained client/resource samples differ')
        for index, sample in enumerate(samples):
            counts = Counter()
            for line in (destination / 'hist' / str(index)).read_text().splitlines():
                ns, count = map(int, line.split())
                require(ns >= 0 and count > 0, 'invalid retained histogram')
                counts[ns] += count
            require(sum(counts.values()) == sample['batches'] >= 1000
                    and sample['minimum_batches_met'] and sample['time_target_met'],
                    'histogram/client minimum count differs')
        require((destination / 'protocol.jsonl').is_file()
                and set(row['resources']) == {'prepare_ready', 'prepared', 'first_measured', 'ready', 'measured'},
                'cold/warm protocol or phase resource evidence missing')
    return dict(rows=144, blocks=3, cases=16, exact_order=True, cold_warm_evidence_present=True,
                minimum_1000_per_client=True, state_and_time_checks=True,
                server_budget_and_exit_records_verified=True, driver_exit_records_verified=True,
                independent_performance_analysis='pending; no candidate acceptance')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository', type=Path, default=Path.cwd())
    parser.add_argument('--artifacts', type=Path, default=Path('artifacts'))
    parser.add_argument('--private', type=Path, default=Path('ci-private'))
    parser.add_argument('--output', type=Path, default=Path('ci-results'))
    args = parser.parse_args()
    repo, artifacts, private, public = (path.resolve() for path in
                                       (args.repository, args.artifacts, args.private, args.output))
    public.mkdir(parents=True, exist_ok=False)
    execution = dict(schema='pr158-bootstrap-fresh-ci-measure-r2', complete=False, started_unix=time.time(),
        environment_kind='new GitHub Ubuntu 24.04 measurement job; not the previous local host',
        github={name: os.environ.get(name) for name in ('GITHUB_REPOSITORY', 'GITHUB_RUN_ID',
                'GITHUB_RUN_ATTEMPT', 'GITHUB_JOB', 'GITHUB_SHA', 'RUNNER_OS', 'RUNNER_ARCH')},
        products=PRODUCTS, roles=ROLES, helpers_source=HELPERS_HEAD, compiler_executed=False,
        performance_accepted=False, runtime_data_reconstructed=False, archive_policy='receipt_only_until_quiescent')

    def checkpoint():
        save(public / 'execution.json', execution)

    def interrupted(number, _frame):
        raise InterruptedError('CI wrapper interrupted by signal ' + str(number))

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    checkpoint()
    deadline = time.monotonic() + 70 * 60
    private_owned = False
    try:
        require(not public.is_relative_to(private) and not private.is_relative_to(public),
                'private execution and public evidence directories must be separate')
        private.mkdir(parents=True, exist_ok=False)
        private_owned = True
        execution['private_directory_owned'] = True
        execution['actual_workflow_head'] = subprocess.check_output(
            ['git', '-C', str(repo), 'rev-parse', 'HEAD'], text=True, timeout=10).strip()
        require(execution['github']['GITHUB_SHA'] == execution['actual_workflow_head'],
                'workflow checkout does not match the current CI event source')
        helpers = repo / 'tools/research/pr158_service_build_r3'
        original = repo / 'tools/redis_compat/pr158_performance'
        pins = read(HERE / 'r3-required-hashes.json')
        require(len(pins) == 14 and all(sha(helpers / name) == value for name, value in pins.items()),
                'the fourteen bf6 R3 source files differ')
        original_pins = read(helpers / 'frozen-originals.json')
        require(all(sha(original / name) == value for name, value in original_pins.items()),
                'the frozen original harness differs')
        measurement_pins = read(HERE / 'measurement-sources.json')
        require(set(measurement_pins) == {'run.py', 'service_launch.py'}
                and all(sha(HERE / name) == value for name, value in measurement_pins.items()),
                'measurement runner or explicit connection-budget launcher changed')
        execution['measurement_adapter'] = dict(
            schema='pr158-explicit-connection-runner-r2', sources=measurement_pins,
            source_pin_file=identity(HERE / 'measurement-sources.json'),
            connection_limit='max(measured_clients + 1, len(service_cpus))')
        cases_path = HERE / 'cases.json'
        require(sha(cases_path) == CASE_SHA, 'the fixed sixteen-case source differs')
        cases = read(cases_path)['cases']
        require(len(cases) == 16 and len({case['id'] for case in cases}) == 16
                and all(case['mode'] == 'memory' for case in cases), 'case scope differs')
        allowed = sorted(os.sched_getaffinity(0))
        require(len(allowed) >= 2, 'need at least two disjoint allowed logical CPUs')
        service_cpus, client_cpus = allowed[:max(1, len(allowed) // 2)], [allowed[-1]]
        require(not set(service_cpus) & set(client_cpus), 'service/client CPU masks overlap')
        execution['host'] = dict(uname=platform.uname()._asdict(),
            os_release=Path('/etc/os-release').read_text(), glibc=platform.libc_ver(),
            allowed_affinity=allowed, service_cpus=service_cpus, client_cpus=client_cpus,
            topology={str(cpu): {name: (Path(f'/sys/devices/system/cpu/cpu{cpu}/topology') / name).read_text().strip()
                for name in ('core_id', 'physical_package_id', 'thread_siblings_list')
                if (Path(f'/sys/devices/system/cpu/cpu{cpu}/topology') / name).exists()} for cpu in allowed},
            isolation='One workflow job; no concurrent build or other product phase in this job. No whole-host exclusivity claim.')
        execution['host']['affinity_policy'] = ('First half of allowed logical CPUs for service/embedded; '
            'last allowed logical CPU for all TCP clients. Coordinator keeps inherited affinity. '
            'Topology is recorded; logical disjointness is not a claim of distinct physical cores or the old 4+4 setup.')
        require('VERSION_ID="24.04"' in execution['host']['os_release'], 'measurement job is not Ubuntu 24.04')
        execution['sources'] = dict(wrapper=identity(__file__), cases=identity(cases_path),
                                    r3_hashes=pins, original_hashes=original_pins)
        checkpoint()
        products = {label: import_product(label, artifacts, private) for label in PRODUCTS}
        execution['imports'] = products
        for label, product in products.items():
            source = Path(product['base'])
            shutil.copy2(source / 'ci-execution.json', public / ('original-ci-' + label + '.json'))
            shutil.copy2(source / 'build/manifest.json', public / ('original-manifest-' + label + '.json'))
        sys.dont_write_bytecode = True
        spec = importlib.util.spec_from_file_location('pr158_ci_frozen_common', helpers / 'common.py')
        common = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(common)
        views = {role: localize_role(role, products[label], private, public, common)
                 for role, label in ROLES.items()}
        execution['localized_views'] = views
        require({name: row['sha256'] for name, row in views['p0']['binaries'].items()}
                == {name: row['sha256'] for name, row in views['p1']['binaries'].items()},
                'A/A roles are not the same executable bytes')
        for key in ('profile', 'checked_in_release_profile', 'service_codegen_units', 'rustc', 'cargo', 'wrapper_sha256'):
            require(len({json.dumps(read(view['localized']['path'])['base'][key], sort_keys=True)
                         for view in views.values()}) == 1, 'compiler contract differs: ' + key)
        order, rng = [], random.Random(158)
        for block in range(3):
            for case in rng.sample(cases, len(cases)):
                order.extend([block, role, case['id']] for role in rng.sample(list(ROLES), len(ROLES)))
        command = [sys.executable, str(HERE / 'run.py')]
        for role, view in views.items():
            command += ['--role', role + '=' + view['localized']['path']]
        command += ['--frozen-harness', str(original), '--cases', str(cases_path),
                    '--output', str(private / 'panel'), '--storage', str(private / 'storage'),
                    '--server-cpus', ','.join(map(str, service_cpus)),
                    '--client-cpus', ','.join(map(str, client_cpus)),
                    '--blocks', '3', '--ms', '500', '--max-ms', '60000',
                    '--min-batches', '1000', '--timeout', '120', '--seed', '158']
        plan = dict(schema='pr158-bootstrap-ci-panel-plan-r2', command=command, order=order,
                    cells=144, cases=cases, roles=ROLES, affinity=execution['host'],
                    source_hashes=pins, measurement_adapter=execution['measurement_adapter'], cases_sha256=CASE_SHA,
                    limits='P99 is pooled nearest-rank batch latency. Cold first use has one sample per fresh runtime; no cold P99.',
                    comparison='c0/p0 and c0/p1 paired blocks plus exact-parent A/A p1/p0; all adverse blocks retained.')
        save(public / 'plan.json', plan)
        checkpoint()
        run_owned(command, repo, private, checkpoint, execution, deadline)
        require(all(sha(HERE / name) == value for name, value in measurement_pins.items()),
                'measurement adapter source changed during the panel')
        execution['verification'] = verify_panel(private / 'panel', plan)
        execution['complete'] = True
    except BaseException as error:
        execution['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        stage = execution.get('runner')
        quiet = stage is None or stage.get('quiescent') is True
        execution['archive_policy'] = 'quiescent_raw_and_receipts' if quiet else 'receipt_only_cleanup_unproven'
        execution['ended_unix'] = time.time()
        checkpoint()
        if quiet and private_owned:
            try:
                raw = public / 'raw'
                raw.mkdir(exist_ok=False)
                for name in ('runner.stdout.log', 'runner.stderr.log', 'panel', 'storage'):
                    source = private / name
                    if source.is_dir():
                        shutil.copytree(source, raw / name, copy_function=os.link)
                    elif source.is_file():
                        os.link(source, raw / name)
                inventory = {path.relative_to(public).as_posix(): identity(path)
                             for path in sorted(public.rglob('*')) if path.is_file()}
                save(public / 'inventory.json', dict(files=inventory, raw_quiescent=True,
                    evidence='Original successful and failed cell records; no retry stitching or negative-result deletion.'))
            except BaseException as error:
                execution['complete'] = False
                execution['preservation_failure'] = dict(type=type(error).__name__, message=str(error))
                checkpoint()
                raise


if __name__ == '__main__':
    main()

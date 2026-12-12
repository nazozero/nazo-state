#!/usr/bin/env python3
"""One composition build and five original panels, consuming reviewed ELF only."""
import argparse
import contextlib
import copy
import os
from pathlib import Path
import signal
import shutil
import sys
import tempfile
import time
from types import SimpleNamespace

from common import (CANDIDATE, HERE, KINDS, PANELS, ROOT, canonical, config,
                    contracts, framework, inputs, measurement, owner_signals,
                    r2, read, require, review_gate, save, sha, snapshot,
                    source_gate, verify_snapshots)
from legacy import compatible_builds, current_payload, legacy_payload


class Build(r2.Build):
    def preflight(self):
        initial = inputs()
        value = config()
        source_gate(value)
        require(sys.platform == 'linux' and os.uname().machine == 'x86_64', 'Linux x86_64 build required')
        require(not self.git('infra-clean', 'status', '--porcelain'), 'commit this helper before building')
        self.topology = framework.topology()
        source = contracts.source_contract(ROOT, CANDIDATE['sha'], final=True, commands=True)
        require(source['tree'] == CANDIDATE['tree']
                and self.git('candidate-src', 'rev-parse', CANDIDATE['sha'] + ':src') == CANDIDATE['src_tree'],
                'composition tree differs')
        self.rustc = self.command('rustc-version', ['rustc', '-Vv']).read_text()
        self.cargo = self.command('cargo-version', ['cargo', '-V']).read_text()
        require(self.rustc.startswith('rustc 1.100.0 '), 'Rust 1.100.0 required')
        self.compiler = str(Path(self.command('rustc-path', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc'])
                                .read_text().strip()).resolve())
        with Path(self.compiler).open('rb') as stream:
            require(stream.read(4) == b'\x7fELF', 'actual rustc ELF required')
        require(self.command('compiler-version', [self.compiler, '-Vv']).read_text() == self.rustc,
                'compiler/shim identity differs')
        self.compiler_identity = {'path': self.compiler, 'bytes': Path(self.compiler).stat().st_size,
                                  'sha256': sha(self.compiler)}
        self.env['RUSTC'] = self.compiler
        self.environment['RUSTC'] = self.compiler
        require(inputs() == initial, 'controller changed during build preflight')
        self.plan = {'schema': 'pr158-composition-build-v1', 'sources': {'candidate': source},
                     'config': value, 'topology': self.topology, 'environment': self.environment,
                     'profile': contracts.PROFILE, 'harness': initial, 'compiler_elf': self.compiler_identity,
                     'lock': self.args.lock_identity, 'runner_resources': framework.memory_limits(),
                     'architecture': os.uname().machine,
                     'infra_head': self.git('infra-head', 'rev-parse', 'HEAD'),
                     'infra_tree': self.git('infra-tree', 'rev-parse', 'HEAD^{tree}'), 'performance_accepted': False}
        save(self.output / 'plan.json', self.plan)
        self.plan_sha256 = sha(self.output / 'plan.json')
        require(shutil.disk_usage(self.work).free >= value['minimum_build_free_bytes'],
                'insufficient build space; no profile fallback')
        self.host_snapshot('before-build')

    def link_demand_driver(self, role):
        # The inherited independent_arm calls this hook before its cache pair.
        # This study has no demand panel and deliberately links no demand ELF.
        require(role == 'candidate', 'only the composition source may be built')

    def run(self):
        self.preflight()
        self.independent_arm('candidate')
        manifest = self.manifests['candidate']
        require(manifest['extra_inputs_complete'] is True and set(manifest['binaries']) == set(KINDS),
                'only three ordinary ELFs and the cache pair are expected')
        self.release_target('candidate')
        require(inputs() == self.plan['harness'], 'controller changed during production/linking')
        binaries = {'candidate': {name: {'path': item['retained_path'], 'bytes': item['bytes'],
                                         'sha256': item['sha256']}
                                  for name, item in manifest['binaries'].items()}}
        receipt = {'schema': 'pr158-composition-current-elf-v1', 'sources': self.plan['sources'],
                   'profile': contracts.PROFILE, 'rustc': self.rustc, 'cargo': self.cargo,
                   'compiler_elf': self.compiler_identity, 'controller_inputs': self.plan['harness'],
                   'producer': {'head': self.plan['infra_head'], 'tree': self.plan['infra_tree'],
                                'plan_sha256': self.plan_sha256},
                   'architecture': self.plan['architecture'], 'build_topology': self.topology,
                   'build_anchors': {'candidate': manifest['build_anchors']}, 'binaries': binaries,
                   'build_manifests': {'candidate': sha(self.output / 'builds/candidate/manifest.json')},
                   'link_inputs': {'candidate': manifest['retained_link_inputs']},
                   'cache_oracles': {'candidate': manifest['cache_oracles']},
                   'frozen_at': framework.utc(), 'performance_accepted': False, 'timing_windows': 0}
        save(self.output / 'receipt.json', receipt)
        self.state.update(status='HOLD_PENDING_ACTUAL_INPUT_REVIEW', stage='build-complete',
                          timing_windows=0, performance_accepted=False)
        save(self.output / 'status.json', self.state)
        return 0


def plans():
    result = {}
    for name, comparison, segment, count, _ in PANELS:
        plan = contracts.make_plan(ROOT, CANDIDATE['sha'], comparison, segment)
        require(len(plan['cells']) == count and plan['rows_if_all_eligible'] == count * 16,
                'original panel inventory changed: ' + name)
        result[name] = plan
    require(sum(len(p['cells']) for p in result.values()) == 70, 'original 70-case inventory changed')
    return result


def qualify(args, review):
    source_gate(config())
    review_gate(review)
    expected = plans()
    main, main_evidence, recovery = legacy_payload(args.main_payload, 'main', review,
                                                   expected['main-memory']['sources']['baseline'])
    api, api_evidence, _ = legacy_payload(args.api_payload, 'api', review, expected['api']['sources']['baseline'])
    candidate, current_evidence, receipt = current_payload(args.candidate_payload, review)
    require(receipt['sources']['candidate'] == expected['main-memory']['sources']['candidate'],
            'composition source contract differs between build and measurement')
    compatible_builds({'main': main, 'api': api, 'candidate': candidate})
    # All TCP comparisons share this one original main wire file and inode.
    wire = main['binaries']['wire-driver']
    for manifest in (api, candidate):
        manifest['binaries']['wire-driver'] = copy.deepcopy(wire)
    manifests = {'main': main, 'api': api, 'candidate': candidate}
    evidence = {'main': main_evidence, 'api': api_evidence, 'candidate': current_evidence,
                'legacy_receipts_unchanged': True, 'old_candidate_7b_used': False}
    return expected, manifests, evidence, recovery


def command_owner(output, work, guard):
    owner = SimpleNamespace(output=output, work=work, sequence=0, started=time.monotonic(),
        args=SimpleNamespace(budget_seconds=config()['coordinator_budget_seconds']),
        measuring=True, env={k: v for k, v in os.environ.items() if k in r2.DRIVER_OS_ENV},
        environment={}, state={'performance_accepted': False})
    owner.remaining = lambda: framework.Study.remaining(owner)
    owner.command = lambda *a, **k: owner_signals.command(owner, guard, framework, *a, **k)
    return owner


def qualify_host(owner, manifests, topology):
    result = {}
    for role, kind in [('main', 'native-driver'), ('api', 'commands-driver'), ('candidate', 'native-driver')]:
        output = owner.command('shards-' + role, [manifests[role]['binaries'][kind]['path'], 'shards'],
                               cpus=topology['server_cpus'], timeout=30)
        value = int(output.read_text().strip())
        require(value > 0, 'actual measurement shards are invalid: ' + role)
        result[role] = value
    require(len(set(result.values())) == 1, 'comparison arms use different native shards')
    return {'current': result, 'historical': {role: manifest['native_shards'] for role, manifest in manifests.items()},
            'affinity': topology['server_cpus'], 'environment': owner.env,
            'policy': config()['native_shards_policy'], 'original_manifests_changed': False}


def candidate_recovery(owner, manifests, recovery, storage):
    binary = recovery['binary']['path']
    listing = owner.command('inherited-recovery-list', [binary, '--list'], timeout=30)
    require([line for line in listing.read_text().splitlines() if line.endswith(': test')] ==
            ['concurrent_sync_values_survive_ack_and_barrier_reopen: test'], 'original recovery test identity differs')
    environment = dict(owner.env, NAZO_SERVER_UNDER_TEST=manifests['candidate']['binaries']['server']['path'],
                       NAZO_TEST_DATA_ROOT=str(storage))
    output = owner.command('composition-recovery', [binary, '--nocapture', '--test-threads=1'],
                           env=environment, timeout=config()['recovery_budget_seconds'])
    text = output.read_text()
    observed = framework.recovery_cases(text)
    require('test result: ok.' in text and len(observed) == 48, 'composition recovery did not complete all 48 cases')
    result = {'inherited_main': recovery['inherited_main'], 'old_receipt': recovery['receipt'],
              'binary_sha256': recovery['binary']['sha256'], 'source_sha256': recovery['source_sha256'],
              'candidate': {'server_sha256': manifests['candidate']['binaries']['server']['sha256'],
                            'completed_cases': len(observed), 'combinations': observed,
                            'output': str(output.relative_to(owner.output)), 'sha256': sha(output)},
              'compiled_oracle': False}
    save(owner.output / 'recovery-oracle.json', result)
    return result


def validate_phase_launch(plan, path, fingerprint):
    require(path == Path(plan['output']) / 'plan.json' and sha(path) == fingerprint,
            'phase plan identity changed')
    require(plan['budget_seconds'] == 3600 and plan['controller_inputs'] == inputs(), 'phase budget/controller changed')
    owner = plan['owner']
    require(os.getppid() == owner['pid'] and r2.start_ticks(owner['pid']) == owner['start_ticks'],
            'phase lacks its original coordinator')
    require(os.getpid() == os.getpgrp() == os.getsid(0), 'phase is not its owned session leader')
    for fd, name in [(1, 'runner.stdout.log'), (2, 'runner.stderr.log')]:
        actual, expected = os.fstat(fd), (Path(plan['output']) / name).stat()
        require((actual.st_dev, actual.st_ino) == (expected.st_dev, expected.st_ino), 'phase bypassed owner output')
    execution = read(Path(plan['output']) / 'owned-execution.json')
    require(execution['plan_sha256'] == fingerprint and execution['complete'] is False
            and execution['runner']['spawn_attempted'] is True
            and execution['runner']['owned_group'] in (None, os.getpid()), 'phase lacks matching owned launch')
    for name in ('output', 'work', 'storage'):
        require(r2.directory_identity(plan[name]) == plan['directories'][name], 'phase directory incarnation changed')
    require(Path(plan['storage']).parent == Path(plan['work']), 'phase storage is not owned')
    r2.validate_held_lock(plan['lock'])
    require(r2.measured_topology() == plan['topology'], 'measurement host/topology changed')
    verify_snapshots(plan['payload_snapshots'])


def aa_barrier_eligibility(plan):
    barrier = plan['aa_barrier']
    require(len(barrier) == 5 and {item['panel'] for item in barrier} == {row[0] for row in PANELS},
            'not all five distinct AA panels completed')
    own_rows = None
    for item in barrier:
        require(sha(item['summary']) == item['summary_sha256']
                and sha(item['owned']) == item['owned_sha256'], 'AA barrier evidence changed')
        execution = read(item['owned'])
        require(execution['complete'] is True and execution['outer_group_absent'] is True,
                'AB followed an incomplete AA owner')
        aa_path = Path(item['owned']).parent / 'plan.json'
        require(sha(aa_path) == execution['plan_sha256'], 'AA source plan changed')
        aa_plan = read(aa_path)
        require(aa_plan['phase'] == 'aa' and aa_plan['panel'] == item['panel']
                and all(aa_plan[key] == plan[key] for key in
                        ('owner', 'lock', 'review_sha256', 'controller_inputs', 'topology',
                         'payload_snapshots', 'driver_environment')),
                'AA came from another coordinator, review, or host')
        panel = next(row for row in PANELS if row[0] == item['panel'])
        rows = read(item['summary'])
        require([row['cell'] for row in rows] == contracts.panel(panel[1], panel[2]),
                'AA summary does not contain the original complete case inventory')
        if item['panel'] == plan['panel']:
            require(aa_plan['manifests'] == plan['manifests'], 'AB uses different retained inputs from its AA panel')
            own_rows = rows
    require(own_rows is not None, 'current panel has no AA evidence')
    return {row['cell']['id'] for row in own_rows if not framework.aa_reasons(row)}


@contextlib.contextmanager
def cell_directory(options, output, label):
    """Retain failures for the outer owner; retire successful storage after archive."""
    storage = Path(options.storage).resolve()
    directory = Path(tempfile.mkdtemp(dir=storage))
    identity = r2.directory_identity(directory)

    def owned():
        require(directory.parent == storage and not directory.is_symlink()
                and r2.directory_identity(directory) == identity,
                'cell storage identity changed before retirement')

    try:
        yield directory
    except BaseException as error:
        try:
            save(output / 'retained-failures' / (label + '.json'),
                 {'path': str(directory), 'failure': repr(error), 'outer_quiescence_required': True})
        except BaseException as retention_error:
            error.add_note('cell failure pointer could not be retained: ' + repr(retention_error))
        raise
    else:
        # run_cell reaches this boundary only after its product/reopen owners
        # have stopped. Keep the original archive and WAL hashes before removal.
        owned()
        measurement.archive_cell(directory, output / 'raw' / label, failed=False)
        owned()
        shutil.rmtree(directory)
        require(not directory.exists(), 'successful cell storage was not retired')


def phase_child(path, fingerprint):
    plan = read(path)
    require(plan['schema'] == 'pr158-composition-phase-v1' and plan['performance_accepted'] is False,
            'unexpected phase scope')
    validate_phase_launch(plan, path, fingerprint)
    source_gate(config())
    review_gate(read(plan['review_path']))
    panel = next((row for row in PANELS if row[0] == plan['panel']), None)
    require(panel is not None and plan['phase'] in ('aa', 'ab'), 'unknown phase')
    cells = contracts.panel(panel[1], panel[2])
    require(plan['cells'] == cells and plan['schedule'] == contracts.balanced_schedule(cells)
            and plan['aa_limits'] == {k: list(v) for k, v in contracts.AA_LIMITS.items()}
            and plan['ab_review_alerts'] == contracts.AB_ALERTS and plan['pairs_per_phase'] == 4,
            'original matrix/schedule/gates changed')
    require(sha(plan['review_path']) == plan['review_sha256'], 'root review changed')
    if plan['phase'] == 'ab':
        expected = aa_barrier_eligibility(plan)
        require(plan['eligible'] == sorted(expected), 'AB eligibility was edited')
    output = Path(plan['output'])
    study = SimpleNamespace(output=output, storage=Path(plan['storage']),
        args=SimpleNamespace(budget_seconds=plan['budget_seconds']), started=time.monotonic(),
        state={'status': 'running', 'performance_accepted': False}, plan=plan,
        topology=plan['topology'], plan_sha256=fingerprint, manifests=plan['manifests'], rows={})
    study.remaining = lambda: framework.Study.remaining(study)
    os.environ.clear()
    os.environ.update(plan['driver_environment'])
    os.sched_setaffinity(0, study.topology['client_cpus'])
    measurement.cell_directory = cell_directory
    for sig in (signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, lambda signum, frame: (_ for _ in ()).throw(InterruptedError(str(signum))))
    reports = framework.Study.phase(study, plan['phase'], measurement,
                                   set(plan['eligible']) if plan['phase'] == 'ab' else None)
    save(output / 'result.json', {'status': 'PHASE_COMPLETED', 'performance_accepted': False,
         'phase': plan['phase'], 'panel': plan['panel'], 'observed_rows': len(study.rows[plan['phase']]),
         'report_count': len(reports), 'summary_sha256': sha(output / 'measurements' / plan['phase'] / 'summary.json')})
    return 0


def run_phase(args, owner, panel, phase, template, manifests, topology, snapshots, barrier, eligible):
    require(owner.remaining() >= 3600, 'remaining coordinator budget cannot grant a complete phase; no shortened retry')
    output = owner.output / 'phases' / (panel + '-' + phase)
    work = owner.work / 'phases' / (panel + '-' + phase)
    output.mkdir(parents=True, exist_ok=False)
    work.mkdir(parents=True, exist_ok=False)
    storage = work / 'storage'
    storage.mkdir()
    plan = {**copy.deepcopy(template), 'schema': 'pr158-composition-phase-v1', 'panel': panel, 'phase': phase,
        'controller_inputs': inputs(), 'performance_accepted': False, 'output': str(output), 'work': str(work),
        'storage': str(storage), 'directories': {k: r2.directory_identity(p) for k, p in
            [('output', output), ('work', work), ('storage', storage)]},
        'owner': {'pid': os.getpid(), 'start_ticks': r2.start_ticks(os.getpid())}, 'lock': args.lock_identity,
        'budget_seconds': 3600, 'driver_environment': owner.env, 'topology': topology,
        'review_path': str(args.review.resolve()), 'review_sha256': sha(args.review),
        'payload_snapshots': snapshots, 'manifests': manifests, 'aa_barrier': barrier, 'eligible': sorted(eligible)}
    save(output / 'plan.json', plan)
    fingerprint = sha(output / 'plan.json')
    execution = {'complete': False, 'performance_accepted': False, 'plan_sha256': fingerprint}
    checkpoint = lambda: owner_signals.checkpoint(args.owner_signals, execution,
        lambda: save(output / 'owned-execution.json', execution))
    checkpoint()
    try:
        owner_signals.run_owned(args.owner_signals, [sys.executable, '-B', str(HERE / 'study.py'),
            '_phase', '--plan', str(output / 'plan.json'), '--expected-plan-sha256', fingerprint],
            ROOT, output, checkpoint, execution, time.monotonic() + 3600)
        require(sha(output / 'plan.json') == fingerprint, 'phase plan changed')
        verify_snapshots(snapshots)
        execution['complete'] = True
    finally:
        quiet = owner_signals.group_absent(execution.get('runner', {}).get('owned_group'))
        execution['outer_group_absent'] = quiet
        execution['complete'] = execution['complete'] and quiet and not args.owner_signals.pending
        checkpoint()
        if quiet:
            for pointer in (output / 'measurements').glob('*/*/retained-failures/*.json'):
                directory = Path(read(pointer)['path']).resolve()
                require(directory.is_relative_to(storage) and directory.is_dir(), 'failed storage escaped phase owner')
                destination = output / 'joined-failure-evidence' / pointer.relative_to(output / 'measurements').with_suffix('')
                measurement.archive_cell(directory, destination, failed=True)
        require(quiet, 'phase owned group is not quiescent')
    args.owner_signals.deliver()
    return output


def measure(args):
    output, work = args.output.resolve(), args.work.resolve()
    require(not output.is_relative_to(work) and not work.is_relative_to(output), 'output/work overlap')
    if output.exists():
        require(read(output / 'consumption-status.json')['status'] == 'READY_FOR_INPUT_QUALIFICATION'
                and not (output / 'phases').exists() and not (output / 'result.json').exists(),
                'only the first prepared consumer may enter measurement')
    else:
        output.mkdir(parents=True, exist_ok=False)
    state = {'status': 'HOLD_INPUT_QUALIFICATION', 'stage': 'metadata-and-retained-inputs',
             'performance_accepted': False, 'completed_phases': [], 'maximum_windows': 1120}
    save(output / 'status.json', state)
    try:
        work.mkdir(parents=True, exist_ok=False)
        review = read(args.review)
        expected, manifests, evidence, recovery = qualify(args, review)
        topology = r2.measured_topology()
        owner = command_owner(output, work, args.owner_signals)
        save(output / 'input-mappings.json', evidence)
        save(output / 'plans.json', expected)
        save(output / 'host.json', {'uname': list(os.uname()), 'topology': topology, 'resources': framework.memory_limits()})
        state.update(status='RUNNING', stage='actual-host-and-recovery')
        save(output / 'status.json', state)
        save(output / 'native-shards.json', qualify_host(owner, manifests, topology))
        recovery_storage = work / 'recovery-storage'
        recovery_storage.mkdir()
        candidate_recovery(owner, manifests, recovery, recovery_storage)
        paths = {item['path'] for manifest in manifests.values() for item in manifest['binaries'].values()}
        paths.add(recovery['binary']['path'])
        snapshots = [snapshot(path) for path in sorted(paths)]
        barrier, eligibility, results = [], {}, {}
        for phase in ('aa', 'ab'):
            for panel, _, _, _, baseline in PANELS:
                state['stage'] = 'measure-' + panel + '-' + phase
                save(output / 'status.json', state)
                runtime = {'baseline': manifests[baseline], 'candidate': manifests['candidate']}
                result = run_phase(args, owner, panel, phase, expected[panel], runtime, topology,
                                   snapshots, barrier, eligibility.get(panel, set()))
                summary = result / 'measurements' / phase / 'summary.json'
                rows = read(summary)
                results[panel + '-' + phase] = {'summary': str(summary.relative_to(output)), 'sha256': sha(summary)}
                if phase == 'aa':
                    eligibility[panel] = {row['cell']['id'] for row in rows if not framework.aa_reasons(row)}
                    barrier.append({'panel': panel, 'summary': str(summary), 'summary_sha256': sha(summary),
                                    'owned': str(result / 'owned-execution.json'),
                                    'owned_sha256': sha(result / 'owned-execution.json')})
                state['completed_phases'].append(panel + '-' + phase)
                save(output / 'status.json', state)
            if phase == 'aa':
                save(output / 'aa-barrier.json', {'phases': barrier,
                    'eligible': {k: sorted(v) for k, v in eligibility.items()}, 'all_five_aa_before_any_ab': True})
        verify_snapshots(snapshots)
        require(inputs() == read(next((output / 'phases').glob('*/plan.json')))['controller_inputs'],
                'controller changed across phases')
        eligible_count = sum(len(value) for value in eligibility.values())
        ab = [row for panel, *_ in PANELS for row in read(output / results[panel + '-ab']['summary'])]
        state.update(status='COMPLETE_DESCRIPTIVE_ONLY' if eligible_count == 70 and all(row['valid'] for row in ab)
                     else 'HOLD_PARTIAL_OR_AA', eligible_cases=eligible_count,
                     tail_insufficient=[row['cell']['id'] for row in ab if row['aa_eligible'] and not row['tail_sample_target_met']],
                     results=results, automatic_adoption=False)
        save(output / 'result.json', state)
    except BaseException as error:
        state.update(status='HOLD_INPUT_FAILURE' if state['stage'] == 'metadata-and-retained-inputs'
                     else 'HOLD_PARTIAL_OR_FAILURE', error=repr(error))
        raise
    finally:
        save(output / 'status.json', state)
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='action', required=True)
    build = sub.add_parser('build')
    measure_parser = sub.add_parser('measure')
    for command in (build, measure_parser):
        for name in ('output', 'work', 'lock-path'):
            command.add_argument('--' + name, type=Path, required=True)
        command.add_argument('--expected-lock-inode', type=int)
    for name in ('main-payload', 'api-payload', 'candidate-payload', 'review'):
        measure_parser.add_argument('--' + name, type=Path, required=True)
    phase = sub.add_parser('_phase')
    phase.add_argument('--plan', type=Path, required=True)
    phase.add_argument('--expected-plan-sha256', required=True)
    sub.add_parser('inspect')
    args = parser.parse_args()
    if args.action == 'inspect':
        value = config()
        print({'source_build_enabled': value['source_build_enabled'], 'candidate': CANDIDATE,
               'cases': 70, 'maximum_windows': 1120, 'controller_inputs_sha256': canonical(inputs()),
               'performance_accepted': False})
        return 0
    if args.action == '_phase':
        return phase_child(args.plan.resolve(), args.expected_plan_sha256)
    source_gate(config())
    if args.action == 'measure':
        review_gate(read(args.review))
    with owner_signals.Guard() as guard, r2.heavy_lock(args.lock_path, args.expected_lock_inode) as identity:
        args.owner_signals, args.lock_identity = guard, identity
        if args.action == 'build':
            args.build_jobs, args.budget_seconds = 2, config()['build_budget_seconds']
            args.comparison, args.segment = 'paired-commands-request', 'api'
            study = Build(args)
            try:
                result = study.run()
                guard.deliver()
                return result
            except BaseException as error:
                study.state.update(status='HOLD_BUILD_FAILURE', error=repr(error), performance_accepted=False)
                save(study.output / 'status.json', study.state)
                raise
        return measure(args)


if __name__ == '__main__':
    raise SystemExit(main())

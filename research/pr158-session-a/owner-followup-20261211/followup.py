#!/usr/bin/env python3
"""Preregistered, per-cell follow-up to the retained inconclusive owner AA."""
import argparse
import csv
import importlib.util
import json
import os
from pathlib import Path
import signal
from statistics import median
import sys
import time
import traceback


HERE = Path(__file__).resolve().parent
BASE_PATH = HERE.parent/'owner-study-20261211/study.py'
spec = importlib.util.spec_from_file_location('session_a_original_study', BASE_PATH)
base = importlib.util.module_from_spec(spec)
spec.loader.exec_module(base)
ROOT = base.ROOT
CLOCK = '2b6909b6942e676e6f8538bd3007794dc4deb1fd'
FROZEN_INPUTS = {
    BASE_PATH: 'db6eaa12abac5bca9d34d60e845640c014024189aa773a3807fb69fa39d29800',
    base.HARNESS/'run.py': 'e0e6be25e79569d9b584ee09a609114b5d9783782f4095f4755c6f3e7d15bb4d',
    base.HARNESS/'driver.rs': '3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6',
}
OWNER = {
    'parent': '3207c15d75d926846fde6d3e368d4de81a4dca3d',
    'neutral': '256f8cabf863a2a7dc38b1aaa0d19b3c15014f04',
    'view': '65b93f999e632c67441a6aae459b8aa79e144e9a',
}
PRIOR = dict(run_id=48771842284, artifact_id=16518895229,
    artifact_sha256='3b9050a096421501f65cc29e448d0f0e95f8e3d5c309b8693d822118edfd8088',
    infrastructure_sha='3224ce98bc213eb5fdb6e18392f9472b79a21f97',
    status='inconclusive-aa', observed_rows=96,
    note='Retained unchanged. This follow-up is a different preregistered experiment, not a retry or reinterpretation.')


def design(mode):
    """Pure predeclaration: no observed result can change cells or contrast order."""
    if mode == 'owner':
        sources = OWNER.copy()
        contrasts = [('parent-neutral', 'parent', 'neutral'), ('neutral-view', 'neutral', 'view')]
    elif mode == 'clock':
        sources = {'parent': OWNER['parent'], 'clock': CLOCK}
        contrasts = [('parent-clock', 'parent', 'clock')]
    elif mode == 'direct':
        sources = {'parent': OWNER['parent'], 'view': OWNER['view']}
        contrasts = [('parent-view', 'parent', 'view')]
    else:
        raise ValueError('unknown follow-up mode')
    panel = base.clock_cells(True) if mode == 'clock' else base.cells(True)
    for cell in panel:
        cell.update(ms=1000 if cell['mode'] == 'write' else 5000,
                    max_ms=20000, min_batches=1000)
        if mode != 'clock' and cell['id'] == 'c05-request-write-v4096':
            cell['max_wal_mib'] = 2048
        if mode != 'clock' and cell['id'] == 'c06-request-sync-v65536':
            cell['max_wal_mib'] = 4096
    phases, comparisons = {}, []
    for name, left, right in contrasts:
        aa = 'aa-'+left
        phases[aa] = {left+'_a': left, left+'_b': left}
        phases[name] = {left: left, right: right}
        comparisons.append(dict(id=name, baseline=left, candidate=right,
                                calibration=aa, measurement=name))
    return dict(sources=sources, cells=panel, phases=phases, contrasts=comparisons,
                schedule=base.schedule(panel, phases))


def calibration_decisions(reports, contrast):
    """Return cell-local gates, with the exact baseline calibration attached."""
    decisions = {}
    for report in reports:
        cell_id = report['cell']['id']
        reasons = base.aa_reasons(report)
        decisions[cell_id] = dict(calibration=contrast['calibration'],
            baseline=contrast['baseline'], candidate=contrast['candidate'],
            eligible=not reasons, reasons=reasons,
            calibration_observations=report['observed_rows'])
    return decisions


def options(cell, topology, storage, timeout):
    return argparse.Namespace(storage=storage, server_cpus=topology['server_cpus'],
        client_cpus=topology['client_cpus'], keys=cell['keys'], tcp4_keys=cell['keys'],
        value_bytes=cell['value_bytes'], tcp4_value_bytes=cell['value_bytes'],
        resident_keys=None, key_bytes=8, pipeline=cell['pipeline'], shared_reads=False,
        max_wal_mib=cell['max_wal_mib'], max_batches=10000000,
        min_batches=cell['min_batches'], max_ms=cell['max_ms'], ms=cell['ms'],
        timeout=timeout, retain_raw=True)


class Followup(base.Study):
    def __init__(self, args):
        super().__init__(args)
        self.termination_reason = None

    def terminate(self, reason):
        # The frozen harness completes compact evidence after interruption.
        # Its failed-cell archival deliberately preserves the original local
        # exception. Keep global termination outside that exception chain so
        # a partial archive cannot turn cancellation into a skipped cell.
        if self.termination_reason is None:
            self.termination_reason = reason
            self.state['termination_requested'] = dict(reason=reason, utc=base.utc())
        raise base.BudgetExpired(self.termination_reason)

    def remaining(self):
        if self.termination_reason is not None:
            raise base.BudgetExpired(self.termination_reason)
        return super().remaining()

    def preflight(self):
        if base.SOURCES != OWNER:
            raise RuntimeError('the original source identities changed')
        for path, expected in FROZEN_INPUTS.items():
            if base.digest(path) != expected:
                raise RuntimeError('frozen infrastructure changed: '+str(path))
        self.topology = base.topology()
        if not self.topology['tcp4_included']:
            raise RuntimeError('four allowed logical CPUs are required to retain every preregistered cell')
        self.design = design(self.args.mode)
        self.sources = self.design['sources']
        self.panel = self.design['cells']
        self.phases = self.design['phases']
        self.schedule = self.design['schedule']
        self.decisions = {}
        self.reports = {}
        self.state.update(mode=self.args.mode, contrasts={}, cell_failures=[])
        self.plan = dict(schema='session-a-followup-v1', mode=self.args.mode,
            profile=base.PROFILE, sources=self.sources, design=self.design,
            topology=self.topology, blocks=4, environment=self.environment,
            cargo_config=base.CONFIG, driver_flags=base.RUSTFLAGS,
            core_features=sorted(base.CORE_FEATURES), server_features=sorted(base.SERVER_FEATURES),
            aa_limits=base.AA_LIMITS, aa_memory='every RSS/PSS pair within max(5%, 4 MiB)',
            ab_review_alerts=base.AB_ALERTS,
            ab_memory_review_alert='paired median growth above max(5%, 1 MiB)',
            previous_experiment=PRIOR, budget_seconds=self.args.budget_seconds,
            duration_policy='Memory and Sync: 5000 ms; Write: 1000 ms. All cells: 20000 ms ceiling and at least 1000 batches per client.',
            budget_changes=({
                'c05-request-write-v4096': '2 GiB, replacing 1 GiB: all eight prior runs reached 30771 batches in 0.939770222..0.961727478 s.',
                'c06-request-sync-v65536': '4 GiB, replacing 1 GiB: the prior 16298 cap at 6645..9129 batches/s predicts 1.79..2.45 s, insufficient for the new five-second target.',
                'other_cells': 'Unchanged; TCP4 Write 64 KiB retains 4 GiB, all other budgets retain 1 GiB.'}
                if self.args.mode != 'clock' else {'all_cells': 'Original clock budgets unchanged at 1 GiB.'}),
            gate_policy='Each cell uses only its own same-binary baseline AA; a rejected/incomplete cell has no corresponding A/B. Other eligible cells continue. No retry, outlier removal, duration reduction, drift subtraction or tolerance change.',
            failure_policy='Every cell execution exception stops the job after retaining that attempt and all partial reports; an interrupted cleanup cannot contaminate later measurements. Only completed AA decisions are cell-local. Global budget/termination is sticky across archival and retains partial evidence.',
            causal_policy='Parent-to-neutral and neutral-to-view remain separate contrasts. The latter has its own neutral-versus-neutral AA. Ratios are not multiplied into a direct parent-to-view result. Clock has a separate job and independent parent AA; no cross-runner absolute comparisons.',
            deferred_direct=dict(mode='direct', workflow_enabled=False,
                note='A separate explicit direct mode is implemented but absent from the workflow matrix and owner schedule.'),
            runtime_budget_estimate=dict(
                prior_cargo_seconds=dict(parent=315.261879341, neutral=232.876587383, view=191.829624871),
                nominal_measurement_seconds=sum(c['ms']/1000*8 for c in self.panel)*len(self.phases),
                owner_estimate_seconds='approximately 2600..3000 including full build, drivers, longer Sync WAL reopen/hash and all four phases; not guaranteed',
                clock_estimate_seconds='approximately 1200..1500 including two full arms and two phases; not guaranteed',
                scheduling='owner and clock use separate GitHub-hosted runner jobs; every build and observation within a job is serial; each retains a 3120-second internal deadline'),
            measured_path=str(self.measured),
            source_strategy='one detached worktree in the verified checkout object database; same absolute source path for every selected arm',
            accounting='Original full-feature harness. Whole-batch closed-loop latency; Native/commands/request include driver CPU/RSS/PSS, TCP covers service. Peak RSS can include setup; WAL size is not physical device traffic.',
            retention='Original all-cell raw logs/histograms/storage hashes and build manifests. Explicit per-cell execution/gating and original exception traces are added.',
            frozen_inputs={str(p.relative_to(ROOT)): base.digest(p) for p in FROZEN_INPUTS},
            runner_sha256=base.digest(Path(__file__)),
            infra_head=self.git('infra-head', 'rev-parse', 'HEAD'))
        self.plan['github'] = {key: os.environ.get(key) for key in
            ('GITHUB_SHA', 'GITHUB_REF', 'GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'RUNNER_OS', 'RUNNER_ARCH')}
        base.write_json(self.output/'plan.json', self.plan)
        self.rustc = self.command('rustc-version', ['rustc', '-Vv']).read_text()
        self.cargo = self.command('cargo-version', ['cargo', '-V']).read_text()
        if not self.rustc.startswith('rustc 1.100.0 '):
            raise RuntimeError('this study requires Rust 1.100.0')
        compiler = self.command('rustc-real-path', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']).read_text().strip()
        self.compiler = str(Path(compiler).resolve())
        with Path(self.compiler).open('rb') as stream:
            if stream.read(4) != b'\x7fELF':
                raise RuntimeError('rustup which rustc did not resolve a real Linux ELF compiler')
        self.compiler_identity = dict(path=self.compiler, sha256=base.digest(self.compiler),
                                      bytes=Path(self.compiler).stat().st_size)
        if self.command('compiler-elf-version', [self.compiler, '-Vv']).read_text() != self.rustc:
            raise RuntimeError('rustc shim and resolved compiler disagree')
        self.env['RUSTC'] = self.compiler
        self.environment['RUSTC'] = self.compiler
        self.plan['compiler_elf'] = self.compiler_identity
        base.write_json(self.output/'plan.json', self.plan)
        for label, argv in [('lscpu', ['lscpu', '--json']),
                            ('filesystem', ['findmnt', '--target', str(self.storage), '--json']),
                            ('disk', ['df', '-B1', str(self.work)]), ('kernel', ['uname', '-a'])]:
            self.command(label, argv)
        for name, sha in self.sources.items():
            self.git('tree-'+name, 'cat-file', '-e', sha+'^{tree}')
            if name != 'parent':
                self.git('ancestry-'+name, 'merge-base', '--is-ancestor', OWNER['parent'], sha)
        self.git('measured-worktree', 'worktree', 'add', '--detach', str(self.measured), OWNER['parent'])

    def correctness(self):
        source = ROOT/'crates/nazo-state-server/tests/sync_group_recovery.rs'
        binary = self.work/'sync-group-recovery'
        features = self.manifests['parent']['server_features']
        cfg = [item for feature in features for item in ('--cfg', f'feature="{feature}"')]
        self.command('recovery-oracle-build', [self.compiler, *base.RUSTFLAGS, '--test', *cfg,
                                             str(source), '-o', str(binary)], timeout=120)
        listing = self.command('recovery-oracle-list', [str(binary), '--list'], timeout=30).read_text()
        if [line for line in listing.splitlines() if line.endswith(': test')] != [
                'concurrent_sync_values_survive_ack_and_barrier_reopen: test']:
            raise RuntimeError('unexpected recovery oracle test list')
        evidence = dict(source_sha256=base.digest(source), binary_sha256=base.digest(binary),
                        features=features, cases={})
        for role in self.sources:
            env = dict(self.env, NAZO_SERVER_UNDER_TEST=self.manifests[role]['binaries']['server']['path'],
                       NAZO_TEST_DATA_ROOT=str(self.storage))
            log = self.command('recovery-oracle-'+role, [str(binary), '--nocapture', '--test-threads=1'],
                               env=env, timeout=180)
            observed = base.recovery_cases(log.read_text())
            if 'test result: ok.' not in log.read_text():
                raise RuntimeError('recovery oracle did not complete all 48 isolated controls')
            evidence['cases'][role] = dict(completed_cases=len(observed), combinations=observed,
                log_sha256=base.digest(log), server_sha256=self.manifests[role]['binaries']['server']['sha256'])
            base.write_json(self.output/'recovery-oracle.json', evidence)

    def phase(self, phase, harness, decisions=None):
        self.state['stage'] = 'measure-'+phase
        base.write_json(self.output/'status.json', self.state)
        roles = list(self.phases[phase])
        allowed = {c['id'] for c in self.panel} if decisions is None else {
            key for key, decision in decisions.items() if decision['eligible']}
        if decisions is not None and set(decisions) != {c['id'] for c in self.panel}:
            raise ValueError('calibration must account for every cell exactly once')
        self.rows[phase] = []
        directory = self.output/'measurements'/phase
        directory.mkdir(parents=True)
        failures = {}
        for cell in self.panel:
            base.write_json(directory/cell['id']/'metadata.json', dict(cell=cell,
                roles=self.phases[phase], blocks=4, topology=self.topology, profile=base.PROFILE,
                plan_sha256=base.digest(self.output/'plan.json'),
                calibration=None if decisions is None else decisions[cell['id']]))
        try:
            with (directory/'runs.jsonl').open('w') as log:
                for item in (row for row in self.schedule if row['phase'] == phase):
                    cell_id = item['cell_id']
                    if cell_id not in allowed or cell_id in failures:
                        continue
                    self.remaining()
                    cell = next(c for c in self.panel if c['id'] == cell_id)
                    args = options(cell, self.topology, self.storage,
                                   min(40, max(1, int(self.remaining()))))
                    print(json.dumps(dict(event='run-start', **item)), flush=True)
                    try:
                        row = harness.run_cell(args, self.manifests[item['source']],
                            self.manifests['parent']['binaries']['wire-driver']['path'],
                            (cell['surface'], cell['mode'], cell['workload']), item['role'],
                            item['block'], directory/cell_id)
                    except base.BudgetExpired:
                        raise
                    except Exception as error:
                        self.remaining()
                        failure = dict(**item, error=repr(error), traceback=traceback.format_exc(),
                            policy='Retain this attempt and stop the job; no later measurement may follow uncertain cleanup.')
                        failures[cell_id] = failure
                        self.state['cell_failures'].append(failure)
                        base.write_json(directory/cell_id/'execution-failure.json', failure)
                        raise
                    self.remaining()
                    row.update(cell_id=cell_id, phase=phase, source=item['source'])
                    self.rows[phase].append(row)
                    print(json.dumps(row), file=log, flush=True)
        finally:
            reports = []
            for cell in self.panel:
                cell_id = cell['id']
                selected = [row for row in self.rows[phase] if row['cell_id'] == cell_id]
                report = base.pair_report(selected, roles)
                report.update(cell=cell, roles=self.phases[phase],
                              calibration=None if decisions is None else decisions[cell_id])
                if cell_id not in allowed:
                    report['execution'] = 'not-run-aa-rejected'
                elif cell_id in failures:
                    report['execution'] = 'inconclusive-cell-exception'
                    report['failure'] = failures[cell_id]
                else:
                    report['execution'] = 'complete' if report['complete'] else 'incomplete'
                if phase.startswith('aa-'):
                    report['aa_reasons'] = base.aa_reasons(report)
                elif report['valid']:
                    report['review_alerts'] = [metric for metric, limit in base.AB_ALERTS.items()
                        if (1-report[metric]['paired_median'] if metric == 'commands_per_second'
                            else report[metric]['paired_median']-1) > limit]
                    report['review_alerts'] += [metric for metric in ('rss_kib', 'pss_kib')
                        if median(report[metric]['paired_deltas']) > max(1024, .05*report[metric]['baseline_median'])]
                reports.append(report)
                base.write_json(directory/cell_id/'execution.json', dict(
                    execution=report['execution'], observed_rows=report['observed_rows'],
                    complete=report['complete'], valid=report['valid'],
                    calibration=report['calibration'], failure=failures.get(cell_id)))
            self.reports[phase] = reports
            base.write_json(directory/'summary.json', reports)
            with (directory/'paired.csv').open('w', newline='') as stream:
                writer = csv.writer(stream)
                writer.writerow(['cell', 'metric', 'baseline_median', 'candidate_median',
                                 'paired_median', 'pair0', 'pair1', 'pair2', 'pair3',
                                 'improved_pairs', 'valid'])
                for report in reports:
                    if report['complete']:
                        for metric in base.METRICS:
                            value = report[metric]
                            writer.writerow([report['cell']['id'], metric, value['baseline_median'],
                                value['candidate_median'], value['paired_median'], *value['paired_ratios'],
                                value['improved_pairs'], report['valid']])
        return reports

    def measurements(self, harness):
        all_complete = True
        for contrast in self.design['contrasts']:
            aa = self.phase(contrast['calibration'], harness)
            decisions = calibration_decisions(aa, contrast)
            self.decisions[contrast['id']] = decisions
            base.write_json(self.output/'calibration-decisions.json', self.decisions)
            ab = self.phase(contrast['measurement'], harness, decisions)
            complete = [r['cell']['id'] for r in ab if r['valid']]
            self.state['contrasts'][contrast['id']] = dict(
                calibration=contrast['calibration'], baseline=contrast['baseline'],
                candidate=contrast['candidate'], complete_descriptive_cells=complete,
                not_run_aa_rejected=[key for key, decision in decisions.items() if not decision['eligible']],
                inconclusive_cells=[r['cell']['id'] for r in ab if not r['valid']],
                performance_accepted=False)
            all_complete &= len(complete) == len(self.panel)
            base.write_json(self.output/'status.json', self.state)
        return all_complete

    def run(self):
        self.preflight()
        for index, (role, sha) in enumerate(self.sources.items()):
            self.build(role, sha, index == 0)
        self.validate_builds()
        self.correctness()
        spec = importlib.util.spec_from_file_location('session_a_followup_harness', base.HARNESS/'run.py')
        harness = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(harness)
        os.environ.clear()
        os.environ.update(self.env)
        os.sched_setaffinity(0, self.topology['client_cpus'])
        complete = self.measurements(harness)
        self.validate_builds()
        self.state['status'] = 'complete-descriptive-only' if complete else 'complete-with-inconclusive-cells'
        return 0 if complete else 2

    def finish(self):
        self.state.update(finished_utc=base.utc(), elapsed_seconds=time.monotonic()-self.started,
                          observed_rows={phase: len(rows) for phase, rows in self.rows.items()})
        base.write_json(self.output/'status.json', self.state)
        (self.output/'REPORT.md').write_text(
            '# Session A per-cell follow-up\n\nStatus: **'+self.state['status']+'**.\n\n'
            'This is a separate preregistered experiment. The original 96-row study remains inconclusive-aa. '
            'Read plan.json, build manifests, calibration-decisions.json, every phase summary and every '
            'cell execution.json. Each A/B cell requires its own same-source AA; rejected cells remain '
            'explicitly not-run while other eligible cells continue. Neutral-to-view uses neutral AA. '
            'Any execution exception stops the job after partial evidence is retained; global termination '
            'remains sticky even if the original archiver preserves a prior local exception. '
            'No outlier removal, retries, threshold changes, drift subtraction, cross-cell substitution, '
            'cross-runner absolute comparison, cross-contrast ratio multiplication or global acceptance '
            'follows. All reported comparisons are descriptive, with whole-batch closed-loop latency.\n')
        files = {str(path.relative_to(self.output)): dict(bytes=path.stat().st_size, sha256=base.digest(path))
            for path in sorted(self.output.rglob('*')) if path.is_file() and path.name != 'files.sha256.json'}
        base.write_json(self.output/'files.sha256.json', files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mode', choices=['owner', 'clock', 'direct'], required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--work', type=Path, required=True)
    parser.add_argument('--budget-seconds', type=int, default=3120)
    args = parser.parse_args()
    if not 60 <= args.budget_seconds <= 3120:
        parser.error('budget must be 60..3120 seconds within a 60-minute runner job')
    if (args.output.resolve() == args.work.resolve() or args.work.resolve() in args.output.resolve().parents
            or args.output.resolve() in args.work.resolve().parents):
        parser.error('uploaded output must be separate from work/build/storage paths')
    if ROOT in args.output.resolve().parents or ROOT in args.work.resolve().parents:
        parser.error('keep output/work outside the repository')
    study = Followup(args)
    def expired(signum, frame):
        study.terminate('global deadline or termination; retain partial evidence')
    signal.signal(signal.SIGALRM, expired)
    signal.signal(signal.SIGTERM, expired)
    signal.setitimer(signal.ITIMER_REAL, args.budget_seconds)
    try:
        code = study.run()
    except BaseException as error:
        study.state.update(status='inconclusive-budget' if isinstance(error, base.BudgetExpired) else 'failed-stage',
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

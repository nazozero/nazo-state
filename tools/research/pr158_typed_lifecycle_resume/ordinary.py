"""Original 15-cell ordinary measurement with an explicit mixed-source loader."""
import os
from pathlib import Path
import signal
import sys
import time
from types import SimpleNamespace
import common as c
import verify

HERE, ROOT = c.HERE, c.ROOT
read, save, require = c.read, c.save, c.require
stock = c.stock
framework, contracts, measurement, owner_signals = stock.framework, stock.contracts, stock.measurement, stock.owner_signals
frozen, cells, measured_topology = stock.frozen, stock.cells, stock.measured_topology
validate_launch, retaining_directory = stock.validate_launch, stock.retaining_directory
start_ticks, directory_identity, DRIVER_OS_ENV = stock.start_ticks, stock.directory_identity, stock.DRIVER_OS_ENV


def measure_child(plan_path, expected_sha):
    require(framework.digest(plan_path) == expected_sha, 'measurement plan changed')
    plan = read(plan_path)
    config = frozen()
    require(plan['schema'] == 'pr158-typed-lifecycle-resume-ordinary-v1'
            and plan['performance_accepted'] is False, 'measurement scope changed')
    require(plan['config'] == config and plan['cells'] == cells()
            and plan['schedule'] == contracts.balanced_schedule(cells()), 'measurement schedule changed')
    require(plan['aa_limits'] == {k:list(v) for k,v in contracts.AA_LIMITS.items()}
            and plan['ab_review_alerts'] == contracts.AB_ALERTS
            and plan['pairs_per_phase'] == 4 and plan['maximum_windows'] == 240,
            'original qualification or review rules changed')
    validate_launch(plan, plan_path, expected_sha)
    require(framework.digest(plan['review_path']) == plan['review_sha256'], 'input review changed')
    config, receipt, manifests = verify.verified_payload(Path(plan['payload_path']), Path(plan['origin_path']), Path(plan['review_path']))
    require(plan['sources'] == receipt['sources'] and plan['receipt_sha256'] == framework.digest(Path(plan['payload_path'])/'receipt.json'), 'source/ELF binding changed')
    require(plan['binaries'] == {r:{k:v['sha256'] for k,v in m['binaries'].items()} for r,m in manifests.items()},
            'measurement binary ledger changed')
    require(measured_topology() == plan['topology'], 'topology changed after freeze')
    output = Path(plan['output'])
    study = SimpleNamespace(output=output, storage=Path(plan['storage']), args=SimpleNamespace(budget_seconds=plan['budget_seconds']),
        started=time.monotonic(), state=dict(status='running', performance_accepted=False), plan=plan, topology=plan['topology'],
        plan_sha256=expected_sha, manifests=manifests, rows={})
    study.remaining = lambda: framework.Study.remaining(study)
    os.environ.clear()
    os.environ.update(plan['driver_environment'])
    os.sched_setaffinity(0, study.topology['client_cpus'])
    measurement.cell_directory = retaining_directory
    for sig in (signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, lambda signum, frame: (_ for _ in ()).throw(InterruptedError(str(signum))))
    aa = framework.Study.phase(study, 'aa', measurement)
    eligible = {r['cell']['id'] for r in aa if not r['aa_reasons']}
    save(output/'aa-eligibility.json', dict(eligible=sorted(eligible), rejected={r['cell']['id']:r['aa_reasons'] for r in aa if r['aa_reasons']}, all_aa_before_ab=True, retry=False))
    ab = framework.Study.phase(study, 'ab', measurement, eligible)
    result = dict(status='COMPLETE_DESCRIPTIVE_ONLY' if len(eligible) == 15 and all(r['valid'] for r in ab) else 'HOLD_PARTIAL_OR_AA',
        performance_accepted=False, observed_rows={phase:len(rows) for phase,rows in study.rows.items()},
        original_ab_review_alerts={r['cell']['id']:r['review_alerts'] for r in ab},
        tail_insufficient=[r['cell']['id'] for r in ab if r['aa_eligible'] and not r['tail_sample_target_met']],
        note='Original AA gates and AB alerts only. No single-noise cancellation, AA subtraction, retries, replacements or automatic adoption.')
    save(output/'result.json', result)
    study.state.update(status=result['status'], stage='measure-complete', performance_accepted=False)
    save(output/'status.json', study.state)
    return 0


def measure(args):
    config, receipt, manifests = verify.verified_payload(args.payload, args.origin, args.review)
    topology = measured_topology()
    output, work = args.output.resolve(), args.work.resolve()
    require(not output.is_relative_to(work) and not work.is_relative_to(output), 'owned work/output paths overlap')
    output.mkdir(parents=True, exist_ok=False)
    work.mkdir(parents=True, exist_ok=False)
    storage = work/'storage'
    storage.mkdir()
    plan = dict(schema='pr158-typed-lifecycle-resume-ordinary-v1', config=config, sources=receipt['sources'],
        cells=cells(), schedule=contracts.balanced_schedule(cells()), aa_limits={k:list(v) for k,v in contracts.AA_LIMITS.items()},
        ab_review_alerts=contracts.AB_ALERTS, pairs_per_phase=4, maximum_windows=240,
        payload_path=str(args.payload.resolve()), origin_path=str(args.origin.resolve()), receipt_sha256=framework.digest(args.payload/'receipt.json'),
        review_path=str(args.review.resolve()), review_sha256=framework.digest(args.review), topology=topology,
        output=str(output), work=str(work), storage=str(storage), lock=args.lock_identity,
        directories={k:directory_identity(p) for k,p in [('output',output),('work',work),('storage',storage)]},
        owner=dict(pid=os.getpid(), start_ticks=start_ticks(os.getpid())),
        driver_environment={k:v for k,v in os.environ.items() if k in DRIVER_OS_ENV},
        budget_seconds=config['measurement_budget_seconds'],
        build_host=receipt['build_topology'], measured_host=dict(uname=list(os.uname()), resources=framework.memory_limits()),
        binaries={r:{k:v['sha256'] for k,v in m['binaries'].items()} for r,m in manifests.items()}, performance_accepted=False)
    save(output/'plan.json', plan)
    execution = dict(complete=False, performance_accepted=False, plan_sha256=framework.digest(output/'plan.json'))
    checkpoint = lambda: owner_signals.checkpoint(
        args.owner_signals, execution, lambda: save(output/'owned-execution.json', execution))
    checkpoint()
    try:
        owner_signals.run_owned(args.owner_signals, [sys.executable, '-B', str(HERE/'resume.py'), '_measure-child', '--plan', str(output/'plan.json'),
            '--expected-plan-sha256', execution['plan_sha256']], ROOT, output, checkpoint, execution,
            time.monotonic()+config['measurement_budget_seconds'])
        require(framework.digest(output/'plan.json') == execution['plan_sha256'], 'frozen plan changed')
        verify.verified_payload(args.payload, args.origin, args.review)
        execution['complete'] = True
    finally:
        quiet = owner_signals.group_absent(execution.get('runner', {}).get('owned_group'))
        execution['outer_group_absent'] = quiet
        execution['complete'] = execution['complete'] and quiet and not args.owner_signals.pending
        checkpoint()
        if quiet:
            for pointer in (output/'measurements').glob('*/*/retained-failures/*.json'):
                directory = Path(read(pointer)['path']).resolve()
                require(directory.is_relative_to(storage) and directory.is_dir(), 'failed evidence escaped owned storage')
                destination = output/'joined-failure-evidence'/pointer.relative_to(output/'measurements').with_suffix('')
                measurement.archive_cell(directory, destination, failed=True)
        require(quiet, 'owned measurement group is not quiescent')
    args.owner_signals.deliver()
    return 0

#!/usr/bin/env python3
"""Independent first short-key screen of one already-frozen Native ELF payload.

The old machine gate remains false. This verifier implements a new, explicit
root-reviewed inline-path qualification; it never calls or rewrites the old
verifier and has no product/driver build entry.
"""
import argparse
import contextlib
import fcntl
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import signal
import sys
import time
from types import SimpleNamespace
import owner_signals

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
OLD = HERE.with_name('pr158_native_put_entry')
WORKFLOW = ROOT/'.github/workflows/pr158-native-put-entry-inlined-measure.yml'
spec = importlib.util.spec_from_file_location('pr158_native_original', OLD/'study.py')
legacy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(legacy)
contracts, framework, measurement, owned = legacy.contracts, legacy.framework, legacy.measurement, legacy.owned

RUN_ID = '48969211634'
ARTIFACT_ID = 16616246841
ARTIFACT_NAME = 'native-put-entry-elf-'+RUN_ID
RECEIPT_SHA = 'ea0cc6b7baecd460ec272659b9fa7f22b45bd463b98146291bc14d5dc0fdcdbc'
PRODUCER = 'f0afb579e1f6cbc8f200f729de229ac10ab45716'
LOCAL_LOCK = Path('/workspace/scratch/nazo-state-pr158-heavy.lock')
REVIEW_SCHEMA = 'native-put-entry-inlined-first-screen-review-v1'
PLAN_SCHEMA = 'native-put-entry-inlined-first-screen-plan-v1'


def require(value, message):
    if not value:
        raise ValueError('HOLD: '+message)


def read(path):
    return json.loads(Path(path).read_text())


def save(path, value):
    framework.write_json(path, value)


def digest(path):
    return legacy.machine.sha(path)


def controller_inputs():
    files = sorted(p for p in HERE.rglob('*') if p.is_file())
    require(not any(p.is_symlink() or '__pycache__' in p.parts for p in files), 'unexpected new controller input')
    require(not WORKFLOW.is_symlink(), 'unexpected measurement workflow input')
    inputs = {p.relative_to(HERE).as_posix():dict(bytes=p.stat().st_size, sha256=digest(p)) for p in files}
    inputs[WORKFLOW.relative_to(ROOT).as_posix()] = dict(bytes=WORKFLOW.stat().st_size,sha256=digest(WORKFLOW))
    return inputs


def input_digest(inputs):
    return hashlib.sha256(json.dumps(inputs, sort_keys=True, separators=(',',':')).encode()).hexdigest()


def frozen():
    registration = read(HERE/'preregistration.json')
    require(registration['schema'] == 'pr158-native-put-entry-inlined-first-screen-v1', 'wrong independent protocol')
    require(registration['old_controller_commit'] == PRODUCER, 'different original producer')
    require(str(registration['build_run']['run_id']) == RUN_ID
            and registration['artifact']['id'] == ARTIFACT_ID
            and registration['artifact']['name'] == ARTIFACT_NAME, 'different first payload')
    require(registration['receipt_pins']['sha256'] == RECEIPT_SHA, 'different original receipt')
    require(registration['old_machine_gate_passed'] is False
            and registration['performance_accepted'] is False
            and registration['timing_windows_before_this_study'] == 0, 'old failure/history or adoption changed')
    require({p.relative_to(OLD).as_posix() for p in OLD.rglob('*') if p.is_file()} == set(registration['original_package']),
            'original helper file inventory changed')
    for name, pin in registration['original_package'].items():
        path = OLD/name
        require(not path.is_symlink() and path.stat().st_size == pin['bytes'] and digest(path) == pin['sha256'],
                'original helper bytes changed: '+name)
    require(legacy.input_identities() == registration['receipt_pins']['controller_inputs'],
            'original producer inputs do not match its own receipt ledger')
    require(digest(OLD/'frozen-study.json') == registration['original_frozen_study_sha256'], 'original frozen protocol changed')
    original = legacy.frozen()
    protocol = registration['protocol']
    require(protocol == {k:original[k] for k in protocol}, 'original performance rules changed')
    require(protocol['maximum_windows'] == 288 and protocol['pairs_per_phase'] == 4
            and len(protocol['cases']) == 18, 'the complete original panel is required')
    require(registration['sources'] == original['sources'], 'different product sources')
    require(protocol['cell_parameters']['key_bytes'] == 8 and protocol['cell_parameters']['keys'] == 64
            and protocol['cell_parameters']['value_bytes'] == 32 and protocol['cell_parameters']['pipeline'] == 16,
            'this qualification covers only the fixed original short-key panel')
    gate = registration['receipt_pins']['machine_gate_must_remain']
    require(gate['necessary_conditions_passed'] is False and gate['sufficient_for_measurement'] is False
            and len(gate['failures']) == 6, 'the original failed gate must remain intact')
    return registration


def validate_review(review, registration, inputs):
    require(review['schema'] == REVIEW_SCHEMA and review['decision'] == 'QUALIFIED_FOR_FIRST_SCREEN',
            'independent root inline-path qualification is not approved')
    require(review['first_screen_only'] is True and review['no_prior_measurement_of_this_study'] is True
            and review['performance_accepted'] is False, 'only the first descriptive screen is authorized')
    require(review['controller_input_sha256'] == input_digest(inputs), 'root reviewed different new controller inputs')
    require(review['binding_sha256'] == RECEIPT_SHA
            and review['qualification_sha256'] == registration['qualification_source']['sha256'], 'review evidence binding changed')
    artifact = review['artifact']
    require(str(artifact['run_id']) == RUN_ID and artifact['id'] == ARTIFACT_ID
            and artifact['name'] == ARTIFACT_NAME, 'review selected a different payload')
    require(review['old_gate_passed'] is False and review['old_gate_failures_acknowledged'] ==
            registration['receipt_pins']['machine_gate_must_remain']['failures'], 'old gate failure was omitted or relabeled')
    require('code_checks' not in review and review.get('caller_cost_not_transferred', False) is False,
            'the old no-cost-transfer claim is not part of this qualification')
    require(review['known_caller_cost_growth'] is True and review['static_counts_reviewed'] is True
            and review['known_risks_acknowledged'] == registration['risks_and_boundaries'], 'known caller/path risks remain unreviewed')
    require(review['scope'] == registration['scope'], 'qualification scope widened')
    require(review['reviewed_by'].strip() and review['reviewed_at'].strip(), 'named and dated root review required')
    for kind in ('server','commands-driver'):
        route = review['inline_paths'][kind]
        require(set(route) == {'none_direct_replace_one','some_out_of_line_helper','helper_bytes','evidence'}
                and route['none_direct_replace_one'] is True and route['some_out_of_line_helper'] is True
                and route['helper_bytes'] == 7611 and route['evidence'].strip(), kind+': actual inline routes are not qualified')
    for role, pin in registration['sources'].items():
        oracle = review['semantic_oracles'][role]
        require(oracle['sha'] == pin['sha'] and oracle['tree'] == pin['tree'] and oracle['passed'] is True
                and oracle['evidence'].strip(), role+': exact-source correctness remains unapproved')


def verify_payload(payload, review, registration, inputs):
    """Validate the unchanged old receipt under this new explicit review schema."""
    validate_review(review, registration, inputs)
    payload = payload.resolve()
    pins = registration['receipt_pins']
    require(digest(payload/'receipt.json') == pins['sha256'] == RECEIPT_SHA, 'original receipt bytes changed')
    receipt = read(payload/'receipt.json')
    require(receipt['schema'] == pins['schema'] and receipt['profile'] == pins['profile'] == contracts.PROFILE
            and receipt['performance_accepted'] is False, 'original default profile or schema changed')
    require(receipt['controller_inputs'] == pins['controller_inputs'] == legacy.input_identities(),
            'old producer ledger must not be replaced with the new controller ledger')
    require(receipt['github'] == pins['github'] and receipt['github']['GITHUB_SHA'] == PRODUCER
            and receipt['github']['GITHUB_RUN_ID'] == RUN_ID, 'payload belongs to another producing execution')
    require(receipt['machine_gate'] == pins['machine_gate_must_remain']
            and receipt['machine_dossier_sha256'] == pins['machine_dossier_sha256'], 'old machine failure/dossier was changed')
    require(receipt['compiler_elf']['sha256'] == pins['compiler_elf_sha256']
            and receipt['driver_source_sha256'] == pins['driver_source_sha256']
            and receipt['build_manifests'] == pins['build_manifests'], 'original build inputs changed')
    require(receipt['rustc'].startswith('rustc 1.100.0 '), 'different actual compiler')
    require({r:{k:s[k] for k in ('sha','tree')} for r,s in receipt['sources'].items()} == registration['sources'],
            'different product source pair')
    require(receipt['binaries'] == registration['frozen_binary_pins'], 'different first ELF ledger')
    anchors = receipt['build_anchors']
    require(all(len({anchors[r][key] for r in ('baseline','candidate')}) == 2
                for key in ('source_root','target_root')), 'arms shared source or target roots')
    for role, anchor in anchors.items():
        require(anchor['first_party_artifacts'] and all(a['fresh'] is False for a in anchor['first_party_artifacts']),
                role+': reused first-party artifact')
        source_root, target_root = Path(anchor['source_root']), Path(anchor['target_root'])
        require(source_root.is_absolute() and target_root.is_absolute(), 'original source/target roots are unresolved')
        for source in anchor['source_anchors']:
            require(Path(source['source']).is_relative_to(source_root) and Path(source['out_dir']).is_relative_to(target_root),
                    role+': original rustc input/out-dir escaped its arm')
    manifests = {}
    for role, source in receipt['sources'].items():
        records = {}
        for kind in legacy.KINDS:
            record = receipt['binaries'][role][kind]
            path = payload/record['path']
            require(not path.is_symlink() and path.resolve().is_relative_to(payload), 'ELF escaped its payload')
            require(path.stat().st_size == record['bytes'] and digest(path) == record['sha256'], role+'/'+kind+': ELF bytes changed')
            with path.open('rb') as stream:
                header = stream.read(20)
            require(header[:6] == b'\x7fELF\x02\x01' and int.from_bytes(header[16:18],'little') == 3
                    and int.from_bytes(header[18:20],'little') == 62, 'expected the original x86_64 PIE ELF')
            if not os.access(path, os.X_OK):
                path.chmod(path.stat().st_mode | 0o111)
            records[kind] = dict(record, path=str(path))
        manifests[role] = dict(source=dict(head=source['sha'],tree=source['tree'],dirty=False),binaries=records)
    require(os.path.samefile(manifests['baseline']['binaries']['wire-driver']['path'],
                            manifests['candidate']['binaries']['wire-driver']['path']), 'the wire driver must remain one file/inode')
    return receipt, manifests


@contextlib.contextmanager
def heavy_lock(path, expected_inode):
    path = path.resolve()
    if LOCAL_LOCK.exists():
        require(path.exists() and os.path.samefile(path, LOCAL_LOCK) and expected_inode == 265119,
                'this host requires its existing shared resource lock')
    with path.open('a+') as stream:
        stat = os.fstat(stream.fileno())
        require(expected_inode is None or stat.st_ino == expected_inode, 'resource lock incarnation changed')
        fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield dict(path=str(path),device=stat.st_dev,inode=stat.st_ino,exclusive=True)


def validate_held_lock(identity):
    path = Path(identity['path']).resolve()
    stat = path.stat()
    require(identity['exclusive'] is True and (stat.st_dev,stat.st_ino) == (identity['device'],identity['inode']),
            'resource lock incarnation changed')
    if LOCAL_LOCK.exists():
        require(os.path.samefile(path,LOCAL_LOCK) and stat.st_ino == 265119, 'shared resource lock bypassed')
    with path.open('r+') as probe:
        try:
            fcntl.flock(probe,fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return
    raise ValueError('HOLD: outer resource lock is not held')


def check_inputs(expected):
    require(controller_inputs() == expected, 'new controller changed after its initial pin')
    frozen()  # Separately recheck every old producer/package byte.


def final_input_witness(expected, registration):
    witness = dict(new_controller_inputs_unchanged=False, original_producer_inputs_unchanged=False,
                   original_package_unchanged=False)
    try:
        current = controller_inputs()
        old = legacy.input_identities()
        witness.update(new_controller_input_sha256_end=input_digest(current),
                       original_producer_input_sha256_end=input_digest(old),
                       new_controller_inputs_unchanged=current == expected,
                       original_producer_inputs_unchanged=old == registration['receipt_pins']['controller_inputs'],
                       original_package_unchanged=all((OLD/name).stat().st_size == pin['bytes']
                           and digest(OLD/name) == pin['sha256'] for name,pin in registration['original_package'].items()))
    except BaseException as error:
        witness['input_observation_error'] = repr(error)
    return witness


def measure_child(plan_path, expected_sha):
    require(digest(plan_path) == expected_sha, 'new measurement plan changed')
    plan, registration = read(plan_path), frozen()
    config = legacy.frozen()
    require(plan['schema'] == PLAN_SCHEMA and plan['registration_sha256'] == digest(HERE/'preregistration.json'), 'wrong new protocol binding')
    check_inputs(plan['new_controller_inputs'])
    require(plan['config'] == config and plan['cells'] == legacy.cells(config)
            and plan['schedule'] == contracts.balanced_schedule(legacy.cells(config)), 'original 18-case schedule changed')
    require(plan['aa_limits'] == {k:list(v) for k,v in contracts.AA_LIMITS.items()}
            and plan['ab_review_alerts'] == contracts.AB_ALERTS and plan['maximum_windows'] == 288,
            'original AA/AB limits changed')
    legacy.validate_launch(plan,plan_path,expected_sha)
    validate_held_lock(plan['lock'])
    require(digest(plan['review_path']) == plan['review_sha256'], 'new root review changed')
    receipt, manifests = verify_payload(Path(plan['payload_path']),read(plan['review_path']),registration,plan['new_controller_inputs'])
    require(plan['sources'] == receipt['sources'] and plan['receipt_sha256'] == RECEIPT_SHA
            and plan['original_producer_inputs'] == receipt['controller_inputs'], 'producer/source binding changed')
    require(plan['binaries'] == {r:{k:v['sha256'] for k,v in m['binaries'].items()} for r,m in manifests.items()}
            and plan['first_screen_only'] is True and plan['old_machine_gate_passed'] is False
            and plan['performance_accepted'] is False, 'new execution scope or ELF ledger changed')
    require(legacy.measured_topology() == plan['topology'], 'actual measurement topology changed')
    study = SimpleNamespace(output=Path(plan['output']),storage=Path(plan['storage']),
        args=SimpleNamespace(budget_seconds=plan['budget_seconds']),started=time.monotonic(),
        state=dict(status='running',performance_accepted=False,old_machine_gate_passed=False),plan=plan,
        topology=plan['topology'],plan_sha256=expected_sha,manifests=manifests,rows={})
    study.remaining = lambda:framework.Study.remaining(study)
    os.environ.clear()
    os.environ.update(plan['clean_driver_environment'])
    os.sched_setaffinity(0,study.topology['client_cpus'])
    measurement.cell_directory = legacy.retaining_cell_directory
    for sig in (signal.SIGINT,signal.SIGTERM):
        signal.signal(sig,lambda signum,frame:(_ for _ in ()).throw(InterruptedError(str(signum))))
    aa = framework.Study.phase(study,'aa',measurement)
    eligible = {r['cell']['id'] for r in aa if not r['aa_reasons']}
    save(study.output/'aa-eligibility.json',dict(eligible=sorted(eligible),
         rejected={r['cell']['id']:r['aa_reasons'] for r in aa if r['aa_reasons']},all_aa_before_ab=True,retry=False))
    ab = framework.Study.phase(study,'ab',measurement,eligible)
    capacity = legacy.headroom([row for rows in study.rows.values() for row in rows],study.topology,
                              config['client_capacity_policy']['maximum_observed_busy_fraction_per_client_pin'])
    save(study.output/'client-headroom.json',dict(records=capacity,threshold=config['client_capacity_policy'],not_a_bottleneck_proof=True))
    incomplete = [r['cell']['id'] for r in ab if r['aa_eligible'] and not r['valid']]
    hold = len(eligible) != len(aa) or bool(incomplete) or any(r['service_improvement_interpretation_hold'] for r in capacity)
    check_inputs(plan['new_controller_inputs'])
    save(study.output/'result.json',dict(schema='native-put-entry-inlined-first-screen-result-v1',
         status='HOLD_PARTIAL_OR_CLIENT_CAPACITY' if hold else 'COMPLETE_DESCRIPTIVE_ONLY',
         scope=registration['scope'],old_machine_gate_passed=False,old_gate_failures=receipt['machine_gate']['failures'],
         first_screen_only=True,performance_accepted=False,aa_eligible=len(eligible),aa_rejected=len(aa)-len(eligible),
         incomplete_ab=incomplete,observed_rows={p:len(rows) for p,rows in study.rows.items()},
         tail_insufficient=[r['cell']['id'] for r in ab if r['aa_eligible'] and not r['tail_sample_target_met']],
         original_ab_alerts={r['cell']['id']:r['review_alerts'] for r in ab},
         known_risks=registration['risks_and_boundaries'],new_controller_input_sha256=input_digest(plan['new_controller_inputs']),
         note='Original gate remains false. No retry, replacement, ratio multiplication, AA subtraction or automatic adoption.'))
    return 0


def measure(args):
    initial = controller_inputs()
    registration = frozen()
    review = read(args.review)
    receipt, manifests = verify_payload(args.payload,review,registration,initial)
    require(os.environ.get('GITHUB_RUN_ATTEMPT','1') == '1', 'a rerun cannot replace the first measurement attempt')
    topology = legacy.measured_topology()
    config = legacy.frozen()
    output, work = args.output.resolve(), args.work.resolve()
    require(not output.is_relative_to(work) and not work.is_relative_to(output), 'owned work/output paths overlap')
    output.mkdir(parents=True,exist_ok=False)
    work.mkdir(parents=True,exist_ok=False)
    storage = work/'storage'
    storage.mkdir()
    check_inputs(initial)
    plan = dict(schema=PLAN_SCHEMA,config=config,sources=receipt['sources'],registration_sha256=digest(HERE/'preregistration.json'),
        new_controller_inputs=initial,original_producer_inputs=receipt['controller_inputs'],cells=legacy.cells(config),
        schedule=contracts.balanced_schedule(legacy.cells(config)),aa_limits={k:list(v) for k,v in contracts.AA_LIMITS.items()},
        ab_review_alerts=contracts.AB_ALERTS,maximum_windows=288,payload_path=str(args.payload.resolve()),receipt_sha256=RECEIPT_SHA,
        review_path=str(args.review.resolve()),review_sha256=digest(args.review),topology=topology,
        output=str(output),work=str(work),storage=str(storage),lock=args.lock_identity,
        directories={k:legacy.directory_identity(p) for k,p in [('output',output),('work',work),('storage',storage)]},
        owner=dict(pid=os.getpid(),start_ticks=legacy.start_ticks(os.getpid())),
        clean_driver_environment={k:v for k,v in legacy.clean_environment(os.environ).items() if k in legacy.DRIVER_OS_ENV},
        budget_seconds=config['measurement_budget_seconds'],build_host=receipt['build_topology'],
        measured_host=dict(uname=list(os.uname()),resources=framework.memory_limits()),
        github={k:os.environ.get(k) for k in ('GITHUB_RUN_ID','GITHUB_RUN_ATTEMPT','GITHUB_SHA')},
        binaries={r:{k:v['sha256'] for k,v in m['binaries'].items()} for r,m in manifests.items()},
        first_screen_only=True,old_machine_gate_passed=False,performance_accepted=False)
    save(output/'plan.json',plan)
    execution = dict(complete=False,performance_accepted=False,old_machine_gate_passed=False,plan_sha256=digest(output/'plan.json'))
    checkpoint = lambda:owner_signals.checkpoint(args.owner_signals,execution,
                                               lambda:save(output/'owned-execution.json',execution))
    checkpoint()
    try:
        owner_signals.run_owned(args.owner_signals,[sys.executable,'-B',str(HERE/'study.py'),'_measure-child','--plan',str(output/'plan.json'),
                         '--expected-plan-sha256',execution['plan_sha256']],ROOT,output,checkpoint,execution,
                        time.monotonic()+config['measurement_budget_seconds'])
        require(digest(output/'plan.json') == execution['plan_sha256'], 'measurement plan changed')
        check_inputs(initial)
        verify_payload(args.payload,read(args.review),registration,initial)
        execution['complete'] = True
    finally:
        quiet = owner_signals.group_absent(execution.get('runner',{}).get('owned_group'))
        execution.update(final_input_witness(initial,registration),outer_group_absent=quiet)
        pins_unchanged = all(execution[k] for k in ('new_controller_inputs_unchanged',
                              'original_producer_inputs_unchanged','original_package_unchanged'))
        execution['complete'] = execution['complete'] and pins_unchanged and quiet and not args.owner_signals.pending
        checkpoint()
        if quiet:
            for pointer in (output/'measurements').glob('*/*/retained-failures/*.json'):
                directory = Path(read(pointer)['path']).resolve()
                require(directory.is_relative_to(storage) and directory.is_dir(), 'failed evidence escaped owned storage')
                measurement.archive_cell(directory,output/'joined-failure-evidence'/pointer.relative_to(output/'measurements').with_suffix(''),failed=True)
        require(pins_unchanged, 'new controller or old producer inputs changed during the attempt')
        require(quiet,'owned measurement group is not quiescent')
    args.owner_signals.deliver()
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='mode',required=True)
    sub.add_parser('describe')
    command = sub.add_parser('measure')
    for key in ('payload','review','output','work','lock-path'):
        command.add_argument('--'+key,type=Path,required=True)
    command.add_argument('--expected-lock-inode',type=int)
    command = sub.add_parser('_measure-child')
    command.add_argument('--plan',type=Path,required=True)
    command.add_argument('--expected-plan-sha256',required=True)
    args = parser.parse_args()
    if args.mode == 'describe':
        registration = frozen()
        print(json.dumps(dict(schema=registration['schema'],controller_input_sha256=input_digest(controller_inputs()),
            receipt_sha256=RECEIPT_SHA,artifact_id=ARTIFACT_ID,artifact_name=ARTIFACT_NAME,producing_run_id=RUN_ID,
            old_machine_gate_passed=False,historical_timing_windows=0,maximum_windows=288,performance_accepted=False)))
        return 0
    if args.mode == '_measure-child':
        return measure_child(args.plan.resolve(),args.expected_plan_sha256)
    with heavy_lock(args.lock_path,args.expected_lock_inode) as identity:
        args.lock_identity = identity
        with owner_signals.Guard() as guard:
            args.owner_signals = guard
            return measure(args)


if __name__ == '__main__':
    raise SystemExit(main())

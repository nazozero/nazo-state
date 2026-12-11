#!/usr/bin/env python3
"""One incremental 22-cell source-pair study; --plan-only never builds or executes products."""
import argparse
import copy
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import shutil
import signal
import statistics
import sys
import tarfile
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
REFS = {
    'baseline': {'commit': '5699fc94e7710cb2545d1ae94d2f4383583ff3f3',
                 'tree': 'd05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79'},
    'cosine': {'commit': '8aa3052c902ba23257fcc59b21bb217742c8c6cc',
               'tree': '5da5ff82ad607e01e3f4b5200bdfd93af3a2825f',
               'expected_parent': '5699fc94e7710cb2545d1ae94d2f4383583ff3f3'},
}


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    value = importlib.util.module_from_spec(spec)
    sys.modules[name] = value
    spec.loader.exec_module(value)
    return value


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def freeze(args):
    destination = args.output / 'harness'
    destination.mkdir()
    pins = json.loads((HERE / 'frozen-helper-receipts.json').read_text())
    records = []
    archive = HERE / pins['archive']['filename']
    if sha(archive) != pins['archive']['sha256']:
        raise RuntimeError('Frozen helper archive identity differs')
    with tarfile.open(archive, 'r:xz') as source_archive:
        members = source_archive.getmembers()
        if len(members) != len(pins['files']) or {member.name for member in members} != {
            row['destination'] for row in pins['files']} or not all(member.isfile() for member in members):
            raise RuntimeError('Unexpected member set in frozen helper archive')
        for row in pins['files']:
            if args.frozen_helpers is not None:
                source = (args.frozen_helpers / row['relative_source']).resolve()
                content, origin = source.read_bytes(), str(source)
            else:
                content = source_archive.extractfile(row['destination']).read()
                origin = str(archive) + '#' + row['destination']
            if hashlib.sha256(content).hexdigest() != row['sha256']:
                raise RuntimeError('Frozen helper differs before copying: ' + origin)
            target = destination / row['destination']
            if not target.resolve().is_relative_to(destination.resolve()):
                raise RuntimeError('Unexpected frozen helper destination')
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)
            target.chmod(0o444)
            records.append({**row, 'source_path': origin, 'path': str(target)})
    for name in ('cosine_study.py', 'cosine_plans.py', 'cosine_native_driver.rs',
                 'cosine_cluster.py', 'cosine_semantics.py', 'README.md',
                 'frozen-helper-receipts.json', 'frozen-helpers.tar.xz'):
        source, target = HERE / name, destination / name
        shutil.copyfile(source, target)
        target.chmod(0o444)
        records.append({'source_path': str(source), 'path': str(target), 'sha256': sha(target),
                        'bytes': target.stat().st_size, 'classification': 'new cosine source'})
    # Explicit role-slot mapping. No earlier file is modified or relabeled as
    # unchanged: old source is retained as legacy-native_driver.rs.
    target = destination / 'native_driver.rs'
    shutil.copyfile(destination / 'cosine_native_driver.rs', target)
    target.chmod(0o444)
    records.append({'source_path': str(destination / 'cosine_native_driver.rs'), 'path': str(target),
                    'sha256': sha(target), 'bytes': target.stat().st_size,
                    'classification': 'explicit new-native-source mapping for unchanged linker/runner'})
    (args.output / 'harness-manifest.json').write_text(json.dumps(records, indent=2) + '\n')
    return destination, records


def check_fence(records):
    for row in records:
        if sha(Path(row['path'])) != row['sha256']:
            raise RuntimeError('Frozen study source changed: ' + row['path'])


def verify_product_build(common, output, name, rustc):
    """Fence actual core/server production commands without editing old helpers.

    Both selected source roles change the core and must produce actual verbose
    commands for these three product targets. An absent/ambiguous command is a
    preflight-blocking evidence failure, never inferred from requested env vars.
    The original frozen build manifest remains immutable for Study.worktree().
    """
    output = Path(output)
    directory = output / 'builds' / name
    manifest = json.loads((directory / 'manifest.json').read_text())
    semantic = load_module('cosine_product_command_parser_' + name,
                           output / 'harness' / 'cosine_semantics.py')
    commands = semantic.verbose_commands((directory / 'cargo.stderr').read_bytes())
    checked = []

    def option(words, key):
        values = [words[i + 1] for i, word in enumerate(words[:-1]) if word == key]
        common.require(len(values) <= 1, 'Duplicate compiler option: ' + key)
        return values[0] if values else None

    for label, target_name, kind, features in (
        ('core', 'nazo_state', 'lib', common.CORE_FEATURES),
        ('server_library', 'nazo_state_server', 'lib', common.SERVER_FEATURES),
        ('server_binary', 'nazo-state-server', 'bin', common.SERVER_FEATURES),
    ):
        artifacts = [row for row in manifest['artifacts'] if row['target']['name'] == target_name
                     and row['target']['kind'] == [kind]]
        common.require(len(artifacts) == 1, 'Missing unique actual product artifact: ' + label)
        artifact = artifacts[0]
        profile = artifact['profile']
        common.require(profile['opt_level'] == '3' and profile['debuginfo'] == 0
                       and profile['debug_assertions'] is False and profile['overflow_checks'] is False
                       and profile['test'] is False, 'Actual product profile differs: ' + label)
        common.require(sorted(artifact['features']) == features, 'Actual product feature closure differs: ' + label)
        selected = [(raw, words) for raw, words in commands
                    if option(words, '--crate-name') == target_name.replace('-', '_')
                    and option(words, '--crate-type') == kind and '--test' not in words]
        common.require(len(selected) == 1, 'Missing unique actual product rustc command: ' + label)
        raw, words = selected[0]
        common.require(str(rustc) in words, 'Actual product compiler path differs: ' + label)
        target = option(words, '--target')
        common.require(target in (None, 'x86_64-unknown-linux-gnu'), 'Actual product target differs: ' + label)
        codegen = {}
        for i, word in enumerate(words[:-1]):
            if word == '-C':
                key, _, value = words[i + 1].partition('=')
                codegen.setdefault(key, []).append(value)
        for key, value in (('opt-level', '3'), ('lto', 'off'), ('codegen-units', '128')):
            common.require(codegen.get(key) == [value], 'Actual product rustc setting differs: ' + label + '/' + key)
        common.require(codegen.get('debuginfo', []) in ([], ['0']), 'Actual product rustc debug info differs')
        actual_features = [words[i + 1][9:-1] for i, word in enumerate(words[:-1])
                           if word == '--cfg' and words[i + 1].startswith('feature="')
                           and words[i + 1].endswith('"')]
        common.require(sorted(actual_features) == features, 'Actual product rustc feature flags differ: ' + label)
        checked.append({'component': label, 'target': artifact['target'], 'features': artifact['features'],
                        'profile': profile, 'rustc_command': raw, 'codegen': codegen,
                        'effective_target': target or 'x86_64-unknown-linux-gnu (verified compiler host)',
                        'cargo_fresh': artifact.get('fresh')})
    path = directory / 'actual-product-profile.json'
    common.save(path, {'passed': True, 'ref': manifest['ref'], 'profile': common.PROFILE,
                      'test_mode': False, 'components': checked,
                      'frozen_build_manifest': common.receipt(directory / 'manifest.json'),
                      'cargo_stderr': common.receipt(directory / 'cargo.stderr')})
    return common.receipt(path)


def prepare_plans(common, planner, output, catalog, specifications):
    directory = output / 'plans'
    directory.mkdir()
    receipts = {}
    for name, specification in specifications.items():
        generator = specification['generator']
        plan = (planner.original.kv() if generator == 'kv' else
                planner.cosine(*specification['arguments']))
        common.require(len(plan['queries']) == 8 and plan['oracle'], 'Unexpected query-cycle contract')
        for field in ('seed', 'queries', 'post'):
            for request, expected in plan[field]:
                common.require(bytes.fromhex(request).startswith(b'*') and bytes.fromhex(expected), 'Invalid RESP pair')
        path = directory / (name + '.json')
        common.save(path, plan)
        path.chmod(0o444)
        receipts[name] = {**common.receipt(path), 'generator': specification}
    for case in catalog.values():
        if 'plan_key' in case:
            case['plan'] = receipts[case['plan_key']]['path']
    common.save(output / 'plans-manifest.json', receipts)


def summary_with_total_cpu(common, rows, labels, roles, repetitions, aa=False):
    result = common.paired_summary(rows, labels, roles, repetitions, aa=aa)
    for case in result['cases']:
        selected = [row for row in rows if row['case']['label'] == case['label']]
        if case['label'] == 'control-update-native':
            for row in selected:
                done = [json.loads(line) for line in row['tail'].splitlines() if line.strip()]
                common.require(done and done[-1].get('event') == 'done' and done[-1].get('verified') is True
                               and done[-1].get('operations') == row['measured']['operations']
                               and done[-1].get('all_source_rows_verified') == 64,
                               'Missing complete post-update source/sequence verification')
        counts = {role: [row['measured'].get('ops', row['measured'].get('operations'))
                         for row in selected if row['role'] == role] for role in roles}
        common.require(all(isinstance(n, int) and n > 0 for group in counts.values() for n in group),
                       'Missing positive operation sample count')
        case['p99_sample_counts'], case['p99_sample_floor'] = counts, 10_000
        case['p99_sample_floor_met'] = all(n >= 10_000 for group in counts.values() for n in group)
        case['p99_sample_interpretation'] = ('Descriptive sample P99; floor is not a confidence guarantee'
            if case['p99_sample_floor_met'] else 'Below fixed floor; no stable tail-improvement claim')
        is_tcp = all(row['case'].get('surface') == 'tcp' for row in selected)
        total_ratios, components = [], []
        for repetition in range(repetitions):
            pair = {row['role']: row for row in selected if row['repetition'] == repetition}
            totals, costs = [], {}
            for role in roles:
                row = pair[role]
                client = row['client_cpu_ns_per_op'] if is_tcp else 0
                common.require(isinstance(client, (float, int)) and math.isfinite(client) and client >= 0,
                               'Invalid client CPU counter; do not impute')
                total = row['cpu_ns_per_op'] + client
                totals.append(total)
                costs[role] = {'primary_cpu_ns_per_op': row['cpu_ns_per_op'], 'client_cpu_ns_per_op': client,
                               'total_cpu_ns_per_op': total,
                               'combined_two_sample_resolution_ns_per_op':
                                   row['cpu_two_sample_resolution_ns_per_op'] * (2 if is_tcp else 1)}
            total_ratios.append(totals[1] / totals[0])
            components.append({'repetition': repetition, 'components': costs, 'ratio': total_ratios[-1]})
        ratio = statistics.median(total_ratios)
        case['combined_cpu'] = {'scope': 'server + client' if is_tcp else 'driver + engine',
                                'pairs': components, 'median_ratio': ratio}
        if aa and is_tcp:
            passed = 0.95 <= ratio <= 1.05
            case['gates']['combined_cpu_ns_per_op'] = {'median_ratio': ratio,
                                                      'inclusive_bounds': [0.95, 1.05], 'passed': passed}
            case['passed'] &= passed
            result['passed'] &= passed
    return result


def execute(common, args, harness, records, catalog, labels):
    class CosineStudy(common.Study):
        def build(self, name):
            roles = super().build(name)
            proof = verify_product_build(common, self.output, name, self.rustc)
            self.report.setdefault('actual_product_profiles', {})[name] = proof
            self.checkpoint()
            return roles

        def execute(self):
            self.toolchain()
            baseline = self.build('baseline')
            candidate = self.build('cosine')
            check_fence(records)
            for role, binary in (('baseline', baseline), ('cosine', candidate)):
                self.panel(role + '-preflight', labels,
                           {'same_binary_a': binary, 'same_binary_b': binary}, 1, 1, functional=True)
            directory = self.output / 'correctness' / 'cosine-three-primary'
            stage = {'name': 'cosine-three-primary', 'finite_correctness_only': True,
                     'output': str(directory), 'started': common.now(), 'complete': False}
            self.report['stages'].append(stage)
            self.checkpoint()
            self.commands.run('cosine-three-primary', [sys.executable, harness / 'cosine_cluster.py',
                '--legacy-oracle', harness / 'legacy/research/pr158-session-e/cluster_oracle.py',
                '--parent', baseline['server'], '--candidate', candidate['server'], '--output', directory],
                self.output, self.args.cluster_timeout)
            cross = json.loads((directory / 'result.json').read_text())
            common.require(cross['passed'] and cross['complete'] and cross['actual_observations'] == 64,
                           'Three-primary finite cosine correctness did not complete')
            stage.update(complete=True, passed=True, finished=common.now(), result=common.receipt(directory / 'result.json'))
            self.checkpoint()
            check_fence(records)
            common.require(self.commands.remaining() >= 1980,
                           'Less than declared 1,980 s reserve before A/A; preserve run, do not start timed panels')
            self.panel('cosine-aa', labels, {'baseline_a': baseline, 'baseline_b': baseline}, 4, 5000, gate=True)
            check_fence(records)
            common.require(self.commands.remaining() >= 1020,
                           'Less than declared 1,020 s reserve before A/B; preserve A/A, no automatic continuation')
            self.panel('cosine-ab', labels, {'baseline': baseline, 'candidate': candidate}, 4, 5000)
            check_fence(records)
            self.report.update(status='completed', performance_acceptance=None)
            return True

    return CosineStudy(args, args.output, harness, catalog, {'cosine': labels}, [], labels,
                       refs=copy.deepcopy(REFS), driver_names=('native', 'service'),
                       summary_fn=lambda *a, **kw: summary_with_total_cpu(common, *a, **kw))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--frozen-helpers', type=Path,
                        help='Optional original prior workspace for byte comparison; default uses the pinned archive')
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--cargo')
    parser.add_argument('--rustc')
    parser.add_argument('--remote', default='origin')
    parser.add_argument('--plan-only', action='store_true')
    parser.add_argument('--semantic-gate', type=Path,
                        help='Required for execution: successful exact candidate O3 Search gate receipt')
    args = parser.parse_args()
    args.started_monotonic = time.monotonic()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    if args.frozen_helpers is not None:
        args.frozen_helpers = args.frozen_helpers.resolve()
    args.budget_seconds, args.build_timeout, args.link_timeout, args.run_timeout = 3120, 660, 180, 1040
    args.cluster_timeout, args.candidate = 180, 'cosine'
    if sys.platform != 'linux' or args.output.is_relative_to(args.repo):
        raise RuntimeError('Requires Linux and a fresh output outside the product repository')
    args.output.mkdir(parents=True, exist_ok=False)
    initial = {'status': 'preparing', 'plan_only': args.plan_only}
    study = common = None
    try:
        harness, records = freeze(args)
        sys.path.insert(0, str(harness))
        common = load_module('cosine_frozen_common', harness / 'ci_study.py')
        load_module('plans', harness / 'plans.py')
        planner = load_module('cosine_plans', harness / 'cosine_plans.py')
        catalog, specifications, labels = planner.blueprint()
        common.save(args.output / 'declaration.json', {
            'schema': 'pr158-session-e-cosine-inplace-v1', 'declared_at': common.now(),
            'refs': REFS, 'profile': common.PROFILE, 'core_features_exact': common.CORE_FEATURES,
            'incremental_comparison': 'owned-buffer coordinate preparation beyond scalar query-norm caching',
            'protocol_origin_commit': '55bae966ce097f0d35f251edc27768e65172ee9f',
            'server_features_exact': common.SERVER_FEATURES, 'rust_version': '1.100.0',
            'cases': catalog, 'plan_generators': specifications, 'case_order': labels,
            'aa': {'pairs': 4, 'milliseconds': 5000, 'bounds': common.AA_BOUNDS,
                   'additional_tcp_combined_cpu_bounds': [0.95, 1.05], 'failure_policy': 'stop before AB; no retry'},
            'ab': {'pairs': 4, 'milliseconds': 5000, 'ratio': 'candidate/baseline',
                   'statistic': 'median of untrimmed balanced pair ratios', 'bias_subtraction': None},
            'nominal_timed_seconds': 1760, 'p99_sample_floor': 10000,
            'oracles': {'finite_queries': 'independent signed-coordinate integer disagreement count and exact dyadic distance',
                        'zero_queries': 'retained legacy FLOAT32 scalar reference for NaN total-order; runtime identities/order/is_nan; optimized unit tests enforce exact old/new bits'},
            'budget_seconds': {'study': 3120, 'build': 660, 'link': 180, 'panel': 1040, 'cluster': 180},
            'fixed_reserve_seconds': {'before_aa': 1980, 'before_ab': 1020},
            'plan_change_before_first_execution': 'Exact 22-cell protocol inherited from 55bae966, including its pre-execution 20-to-22 expansion; no control, window, threshold or ordering change in response to prior scalar A/A failure',
            'cross_node': '64 finite observations; 3 real primaries, memory only, RESP2/3, Hash/JSON; local distance/sequence/key then global distance/key',
            'unsupported_not_run': ['Embedded/TCP singleton, empty, L2/IP/update performance', 'cross-node performance',
                                   'durable cluster restart', 'other precision performance', 'high concurrency', 'graph performance'],
            'interpretation': 'No performance verdict automatically selected; all failures and partial records preserved',
        })
        prepare_plans(common, planner, args.output, catalog, specifications)
        common.save(args.output / 'resolved-cases.json', catalog)
        if args.plan_only:
            common.save(args.output / 'result.json', {**initial, 'status': 'planned_only',
                        'declaration': common.receipt(args.output / 'declaration.json')})
            return 0
        common.require(args.semantic_gate is not None, 'Exact optimized semantic gate receipt required before execution')
        gate = json.loads(args.semantic_gate.read_text())
        semantic = load_module('cosine_semantic_contract', harness / 'cosine_semantics.py')
        common.require(gate.get('passed') is True and gate.get('commit') == REFS['cosine']['commit']
                       and gate.get('tree') == REFS['cosine']['tree'] and gate.get('profile') == common.PROFILE
                       and gate.get('core_features') == common.CORE_FEATURES
                       and gate.get('test_mode') is True and gate.get('required_tests_ok') == semantic.REQUIRED,
                       'Semantic gate scope/identity/profile differs; no performance execution')
        common.save(args.output / 'semantic-gate-used.json', {'receipt': common.receipt(args.semantic_gate), 'result': gate})
        study = execute(common, args, harness, records, catalog, labels)
        study.checkpoint()
        return 0 if study.execute() else 1
    except BaseException as error:
        report = study.report if study else initial
        report.update(status='failed', failure={'type': type(error).__name__, 'message': str(error),
                                               'traceback': traceback.format_exc()})
        (args.output / 'result.json').write_text(json.dumps(report, indent=2) + '\n')
        return 1
    finally:
        if study:
            study.report.update(finished=common.now(), host_finish=common.host())
            study.checkpoint()


if __name__ == '__main__':
    def interrupted(signum, _frame):
        raise InterruptedError(f'Received signal {signum}; preserve output and stop owned children')
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())

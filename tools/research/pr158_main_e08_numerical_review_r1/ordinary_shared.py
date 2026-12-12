#!/usr/bin/env python3
"""SOURCE-ONLY proposal: offline revalidation of six original failed R1 panels.

No subprocess, compiler, product, perf, network, or source-kit import is used.
The exact pinned verify_ordinary.py is executed with four read-only I/O shims.
Its predicates are unchanged. Only a deep-copied plan's measurement_sources
receives the two already-pinned identities. Original input bytes stay untouched.
"""
import argparse
from collections import Counter
import copy
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import random
import re
import shlex
import sys
import types

VERIFY_SHA = '33aa68bc02c3b03f6057854d71366ede13988cdd33f8617810f47b23536398c5'
SOURCES = {
    'driver.rs': '3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6',
    'run.py': '14839c73c94808c2f09e996af147cce40e72ee17f8c3f8445f2459c0572033dd',
    'service_launch.py': '07d304a0ace2ddd105cc2278e218c694606b058859732f7c213c22f73674bcc5',
    'summary.py': 'c9fbd8a5c51bbaf4a742c55f23637b90ef0caef5bb1d1b5274d634b7d1a39ece',
}
STUDIES = {
    'admission': {
        'run_id': 48889534556,
        'helper': 'e6e3781c49d433de8d5238ec592ab940ea445cce',
        'source_pins': 'e43bc9a09bb13cb7eff3ba757528415cdd66733625d3c5aedafb4939bd7b2406',
        'binding': '42e9588142353a1e377e7f73c17d3cdf79db2412e493e50ffc88e1f38fd2a1e8',
        'parent': 'd504efec7a429511fa7094a7eac15f0ec21d88a9',
        'candidate': 'dff1b5af5e8619265f215ffd06c7012e63384b06',
        'candidate_role': 'admission',
        'artifacts': {
            'memory': [16576211608, 2885012, '301c050bf4a1049a6944cd18fb7c9fc647a0c6401b73d5582165585b7578a8e1'],
            'write': [16574884940, 3480612, '716f7867b283998aaa2bc9549a4c2a4ec29ac19101d3306a4f4124db10fa0bee'],
            'sync': [16579280760, 3144981, '3cbf184290fddd326f2f5b985a2782b0b1c4becde43fd2534b8b11e4f8c296d5'],
        },
    },
    'lua-key': {
        'run_id': 48889537444,
        'helper': 'a68eb42eace542200d6de8ce15279efbd013fa1a',
        'source_pins': 'a574e444f836c7770336b484ff3271357ab44cb8930a914a2c9f177c88e5b160',
        'binding': '87aa7cb1f05ce3819c4d554501b1bb04ca21b0cae373504e240f6430b581f0af',
        'parent': '327449d6b4a1966014c897ca0876494b349e7af4',
        'candidate': 'b32d5ce9f945f6544689d9c1a1a4482606b23478',
        'candidate_role': 'lru',
        'artifacts': {
            'memory': [16575623977, 2908850, '7d0ab6ee1b9ddeffd56b017aed6d6f1af76592aa3514bbcdc975170b50ab797d'],
            'write': [16577070733, 3565280, '9ff2cf2fc175220b7102fdf3cb3e0a70b9fcd9a86f1c787cc44c6499a42eaf8e'],
            'sync': [16578912321, 3346609, '1295efa904649fcfdc298871202f31f56837f7d8ff29e3e20bb3e6e7247bf222'],
        },
    },
}
CORE = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic',
        'replication', 'search', 'timeseries', 'vector']
SERVER = ['cluster', 'default', 'json', 'lua', 'probabilistic', 'replication',
          'search', 'sentinel', 'timeseries', 'vector']
WORK = ['push', 'mixed20', 'mixed50', 'queue8', 'queue8192', 'get', 'set', 'nx_fail', 'hash50']
METRICS = ['throughput', 'cpu_ns', 'p99_us', 'rss_kib', 'pss_kib']


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read(path):
    return json.loads(path.read_text())


def identity(path):
    return {'bytes': path.stat().st_size, 'sha256': digest(path.read_bytes())}


def save(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def safe_member(name):
    p = PurePosixPath(name)
    require(isinstance(name, str) and name and not p.is_absolute()
            and '..' not in p.parts and str(p) == name, 'unsafe archive/source member')
    return p


def verify_directory(folder):
    require(folder.is_dir() and not folder.is_symlink(), 'archive directory missing/symlink')
    inv = read(folder / 'inventory.json')
    require(inv['raw_quiescent'] is True, 'original package was not quiescent')
    entries = inv['files']
    require(isinstance(entries, dict), 'inventory file map required')
    actual = set()
    for p in folder.rglob('*'):
        require(not p.is_symlink(), 'archive contains a symlink')
        if p.is_file():
            actual.add(p.relative_to(folder).as_posix())
    require(actual == set(entries) | {'inventory.json'}, 'archive member roster differs')
    total = 0
    for name, item in entries.items():
        safe_member(name)
        got = identity(folder / name)
        require(got == {k: item[k] for k in ('bytes', 'sha256')}, 'member identity differs: ' + name)
        total += got['bytes']
    return {'members': len(actual), 'indexed_bytes': total, 'inventory': identity(folder / 'inventory.json'),
            'every_indexed_member_body_sha256_verified': True,
            'ZIP_body_rehashed_here': False,
            'ZIP_scope': 'Exact ID/digest are upstream download pins; this reads the Actions-extracted directory.'}


class ReadOnlyView:
    """Keep original absolute path strings while mapping reads to archived bodies."""
    def __init__(self, root, plan):
        self.root = root
        args = plan['command']
        require(args.count('--output') == 1, 'one original panel path required')
        self.panel = args[args.index('--output') + 1]
        require(PurePosixPath(self.panel).is_absolute()
                and '..' not in PurePosixPath(self.panel).parts
                and str(PurePosixPath(self.panel)) == self.panel, 'noncanonical original panel')
        self.exact = {}
        for role in ('p0', 'c0', 'p1'):
            logical = plan['localized_manifests'][role]
            require(PurePosixPath(logical).is_absolute() and '..' not in PurePosixPath(logical).parts,
                    'noncanonical original manifest path')
            require(logical not in self.exact, 'duplicate original manifest path')
            self.exact[logical] = 'ordinary-' + role + '.json'
        self.reads = set()

    def physical(self, logical):
        text = str(logical)
        require(PurePosixPath(text).is_absolute() and '..' not in PurePosixPath(text).parts,
                'nonabsolute or parent-traversing virtual path')
        if text in self.exact:
            member = self.exact[text]
        elif text == self.panel:
            member = 'raw/panel'
        elif text.startswith(self.panel + '/'):
            member = 'raw/panel/' + text[len(self.panel) + 1:]
        else:
            raise ValueError('unmapped original path: ' + text)
        safe_member(member)
        self.reads.add(member)
        return self.root / member

    def path_type(self):
        view = self

        class VirtualPath(PurePosixPath):
            def read_bytes(self):
                return view.physical(self).read_bytes()

            def read_text(self, encoding=None, errors=None):
                return self.read_bytes().decode(encoding or 'utf-8', errors or 'strict')

            def is_file(self):
                return view.physical(self).is_file()

            def is_dir(self):
                return view.physical(self).is_dir()

        return VirtualPath


def run_original_validator(source_bytes, view, patched_plan):
    require(len(source_bytes) == 12319 and digest(source_bytes) == VERIFY_SHA,
            'validator must be exact published R1 bytes')
    VPath = view.path_type()
    shim = types.ModuleType('artifact_import')
    shim.require = require
    shim.read = lambda path: json.loads(VPath(path).read_text())
    shim.sha = lambda path: digest(VPath(path).read_bytes())
    shim.identity = lambda path: {'path': str(VPath(path)), 'bytes': len(VPath(path).read_bytes()),
                                  'sha256': digest(VPath(path).read_bytes())}
    previous = sys.modules.get('artifact_import')
    module = types.ModuleType('frozen_r1_verify_ordinary')
    try:
        sys.modules['artifact_import'] = shim
        exec(compile(source_bytes, '<exact-published-R1-verify_ordinary.py>', 'exec'), module.__dict__)
    finally:
        if previous is None:
            del sys.modules['artifact_import']
        else:
            sys.modules['artifact_import'] = previous
    module.Path = VPath
    result = module.verify_panel(VPath(view.panel), patched_plan)
    return result, sorted(view.reads)


def source_and_contract(kit, root, cfg, mode):
    pins_path = kit / 'source-pins.json'
    require(digest(pins_path.read_bytes()) == cfg['source_pins'], 'wrong original source-pins bytes')
    pins = read(pins_path)
    for name, item in pins.items():
        safe_member(name)
        require(identity(kit / name) == item, 'frozen R1 source identity differs: ' + name)
    binding_path = kit / 'artifact-pins.json'
    require(digest(binding_path.read_bytes()) == cfg['binding'], 'wrong original artifact binding')
    binding, products = read(binding_path), read(kit / 'products.json')
    require(binding['complete'] and binding['source_pins_sha256'] == cfg['source_pins'], 'binding incomplete')
    original = read(root / 'execution.json')
    require(original['complete'] is False and original['failure'] ==
            {'type': 'ValueError', 'message': 'runner identity or original case exclusions differ'},
            'this script only diagnoses the exact original R1 identity failure')
    require(original['helper_head'] == cfg['helper'] and original['job'] == 'ordinary-' + mode
            and str(original['ci']['run_id']) == str(cfg['run_id'])
            and original['product_builds_executed'] == 0 and original['performance_accepted'] is False,
            'original execution source/job identity differs')
    require(original['source_pins']['sha256'] == cfg['source_pins']
            and original['artifact_binding']['sha256'] == cfg['binding'], 'actual R1 pins differ')
    runner = original['runner']
    require(runner['complete'] and runner['exit_code'] == 0 and runner['waited'] and runner['quiescent']
            and not runner['timed_out'] and runner['interruption'] is None and runner['signals'] == [],
            'original runner did not finish quiescent')
    require(original['archive_policy'] == 'quiescent_raw_and_receipts', 'unknown archive policy')
    roles = {'p0': 'parent', 'c0': cfg['candidate_role'], 'p1': 'parent'}
    require(set(products) == {'parent', cfg['candidate_role']}, 'wrong product roster')
    builds = {}
    for product, head in [('parent', cfg['parent']), (cfg['candidate_role'], cfg['candidate'])]:
        bound = original['bound_products'][product]
        require(bound == dict(products[product], **binding['products'][product]) and bound['source'] == head
                and bound['native_features'] == CORE and bound['server_features'] == SERVER, 'wrong product binding')
        base = root / 'originals' / product / 'build'
        normal, top, controls = (read(base / name) for name in
                                 ('normal-build.json', 'manifest.json', 'controls-manifest.json'))
        require(digest((base / 'manifest.json').read_bytes()) == bound['manifest_sha256']
                and digest((base / 'controls-manifest.json').read_bytes()) == bound['ordinary_manifest_sha256'],
                'original product manifest differs')
        require(normal['complete'] and normal['source']['head'] == head
                and normal['source']['head_tree'] == bound['tree'] and normal['source']['dirty'] is False
                and normal['profile'] == 'release' and normal['service_codegen_units'] == 1
                and normal['service_codegen_override_applied'] is False
                and normal['checked_in_release_profile'] == {'codegen-units': 1, 'debug': 1, 'lto': 'thin'},
                'normal default-CGU1 source/profile differs')
        stages = read(base / 'execution.json')
        require(stages['complete'] and stages['failure'] is None and len(stages['stages']) == 10
                and all(x['complete'] and x['returncode'] == 0 and x['error'] is None
                        and x['cleanup']['waited'] and x['cleanup']['group_absent'] for x in stages['stages']),
                'original build-stage contract differs')
        for role, selected in roles.items():
            if selected != product:
                continue
            manifest = read(root / ('ordinary-' + role + '.json'))
            for field in ('source', 'artifacts', 'profile', 'checked_in_release_profile', 'rustc',
                          'driver_source_sha256', 'wrapper_sha256', 'normal_rustc_contract'):
                require(manifest[field] == controls[field], 'localized product contract differs: ' + field)
            for name, value in manifest['binaries'].items():
                require(value['sha256'] == controls['binaries'][name]['sha256']
                        and value['bytes'] == controls['binaries'][name]['bytes'], 'localized ELF anchor differs')
        builds[product] = {'source': head, 'tree': bound['tree'],
                           'manifest_sha256': bound['manifest_sha256'],
                           'ordinary_manifest_sha256': bound['ordinary_manifest_sha256'],
                           'features': {'native': CORE, 'server': SERVER},
                           'ELF_body_scope': 'Original full-body acquisition proof is inherited, not repeated by this postprocessor.'}
    plan = read(root / 'plan.json')
    require(plan['roles'] == roles and plan['family'] == 'ordinary' and plan['modes'] == [mode]
            and plan['surfaces'] == ['tcp', 'tcp4', 'commands', 'request'] and plan['workloads'] == WORK,
            'original surface/workload contract differs')
    params = dict(blocks=3, key_bytes=8, keys=64, max_batches=10000000, max_ms=60000,
                  max_wal_mib=4096, min_batches=1000, ms=500, pipeline=16, seed=158,
                  tcp4_keys=64, tcp4_value_bytes=32, timeout=120, value_bytes=32)
    require(plan['parameters'] == params and plan['command'] == runner['command'], 'original argv/budget differs')
    cases = [[s, mode, w] for s in plan['surfaces'] for w in WORK
             if (w != 'queue8192' or mode == 'memory')
             and (s != 'tcp4' or w not in ('push', 'queue8', 'queue8192'))]
    rolling, order, rng = copy.deepcopy(cases), [], random.Random(158)
    for block in range(3):
        rng.shuffle(rolling)
        for case in rolling:
            order.extend([[block, role, *case] for role in rng.sample(['p0', 'c0', 'p1'], 3)])
    require(plan['cases'] == cases and plan['order'] == order
            and plan['expected_cells'] == len(cases) * 9, 'frozen exclusions/order differ')
    for name in plan['localized_binaries']['p0']:
        p0, p1 = (plan['localized_binaries'][r][name] for r in ('p0', 'p1'))
        require({k: v for k, v in p0.items() if k != 'path'} ==
                {k: v for k, v in p1.items() if k != 'path'}, 'parent A/A is not exact same ELF')
    old_map = {'run.py': SOURCES['run.py'], 'service_launch.py': SOURCES['service_launch.py']}
    require(plan['measurement_sources'] == old_map
            and read(kit / 'measurement-sources.json')['ordinary'] == old_map,
            'not the original R1 missing-key condition')
    for name, sha in SOURCES.items():
        require(pins['ordinary/' + name]['sha256'] == sha
                and digest((kit / 'ordinary' / name).read_bytes()) == sha, 'original ordinary source differs')
    metadata = read(root / 'raw/panel/metadata.json')
    require(metadata['harness_sha256'] == {k: v for k, v in SOURCES.items() if k != 'driver.rs'},
            'actual runtime hashes do not match all frozen R1 sources')
    patched = copy.deepcopy(plan)
    patched['measurement_sources'] = dict(SOURCES)
    reverse = copy.deepcopy(patched)
    reverse['measurement_sources'] = dict(old_map)
    require(reverse == plan, 'unexpected in-memory plan change')
    return original, plan, patched, builds


def quantile(hist, percent):
    remaining = (sum(hist.values()) * percent + 99) // 100
    for ns, count in sorted(hist.items()):
        remaining -= count
        if remaining <= 0:
            return Fraction(ns, 1000)
    raise ValueError('empty histogram')


def calculate(root, rows):
    measured, conditions, low, cap_hits = {}, set(), [], []
    for row in rows:
        key = (row['surface'], row['mode'], row['workload'])
        label = '%03d-%s-%s-%s-%s' % (row['block'], row['role'], *key)
        histogram = Counter()
        for index, sample in enumerate(row['samples']):
            for line in (root / 'raw/panel/histograms' / label / str(index)).read_text().splitlines():
                ns, count = map(int, line.split())
                histogram[ns] += count
            if sample['batches'] < 10000:
                low.append({'cell': label, 'client': index, 'batches': sample['batches']})
            if sample['batches'] == row['batch_cap_per_client']:
                cap_hits.append({'cell': label, 'client': index, 'cap': sample['batches']})
        require(sum(histogram.values()) == row['batches'], 'independent histogram denominator differs')
        values = {'throughput': Fraction(row['commands']) / Fraction(str(row['seconds'])),
                  'cpu_ns': Fraction(row['process_after']['cpu_ns'] - row['process_before']['cpu_ns'], row['commands']),
                  'p99_us': quantile(histogram, 99),
                  'rss_kib': Fraction(row['process_after']['rss_kib']),
                  'pss_kib': Fraction(row['process_after']['pss_kib'])}
        for metric, value in values.items():
            report_key = 'commands_per_second' if metric == 'throughput' else metric
            require(math.isfinite(row[report_key]) and math.isclose(row[report_key], float(value), rel_tol=2e-12, abs_tol=1e-9),
                    'independent numeric mismatch: ' + metric)
        idx = (*key, row['block'], row['role'])
        require(idx not in measured, 'duplicate measured cell')
        measured[idx] = values
        conditions.add(key)
    contrasts, all_adverse, consistent = [], [], []
    for case in sorted(conditions):
        for left, right in [('p0', 'c0'), ('p1', 'c0'), ('p0', 'p1')]:
            item = {'case': '/'.join(case), 'baseline': left, 'candidate': right, 'metrics': {}}
            for metric in METRICS:
                av = [measured[(*case, b, left)][metric] for b in range(3)]
                bv = [measured[(*case, b, right)][metric] for b in range(3)]
                require(all(a > 0 for a in av), 'zero comparison denominator')
                ratios = [b / a for a, b in zip(av, bv)]
                bad = [b for b, ratio in enumerate(ratios) if (ratio < 1 if metric == 'throughput' else ratio > 1)]
                value = {'baseline': list(map(float, av)), 'candidate': list(map(float, bv)),
                         'blocks_pct': [float(100 * (r - 1)) for r in ratios],
                         'median_pct': float(100 * (sorted(ratios)[1] - 1)), 'adverse_blocks': bad}
                item['metrics'][metric] = value
                if bad:
                    all_adverse.append({'case': item['case'], 'contrast': right + '/' + left, 'metric': metric, **value})
            contrasts.append(item)
    by = {(x['case'], x['baseline'], x['candidate']): x for x in contrasts}
    for case in sorted('/'.join(c) for c in conditions):
        for metric in METRICS:
            if all(len(by[case, left, 'c0']['metrics'][metric]['adverse_blocks']) == 3 for left in ('p0', 'p1')):
                consistent.append({'case': case, 'metric': metric,
                    'c0_p0': by[case, 'p0', 'c0']['metrics'][metric],
                    'c0_p1': by[case, 'p1', 'c0']['metrics'][metric]})
    return {'algorithm': 'Independent exact Fraction rates/ratios, integer cumulative whole-batch histogram rank, sorted three-ratio median',
            'conditions': len(conditions), 'rows': len(rows), 'comparisons': contrasts,
            'every_adverse_block': all_adverse, 'all_three_adverse_both_parents': consistent,
            'below_10000_client_diagnostic': low, 'cap_hits': cap_hits, 'performance_accepted': False}


def report_text(study, mode, result):
    rows = ['# Original R1 ' + study + ' ordinary ' + mode + ': offline revalidation', '',
            'Original CI remains failed at the identity predicate. This is a NEW postprocessing result.',
            'No product or workload ran. Only the copied in-memory plan gains summary.py and driver.rs identities.',
            'T / CPU / whole-batch P99 / RSS / PSS below are median paired percent changes within this job.',
            'P99 uses the original 1000 minimum; <10000 clients remain a separate diagnostic. No cross-job pooling.', '',
            '| Condition | c0/p0 | c0/p1 | exact ELF p1/p0 |',
            '|---|---|---|---|']
    pairs = {(r['case'], r['baseline'], r['candidate']): r for r in result['comparisons']}
    for case in sorted({r['case'] for r in result['comparisons']}):
        cells = []
        for left, right in [('p0', 'c0'), ('p1', 'c0'), ('p0', 'p1')]:
            p = pairs[case, left, right]
            cells.append(' / '.join('%+.3f' % p['metrics'][m]['median_pct'] for m in METRICS))
        rows.append('| ' + case + ' | ' + ' | '.join(cells) + ' |')
    rows += ['', '## Every metric adverse in all three blocks against both parents', '']
    for bad in result['all_three_adverse_both_parents']:
        rows.append('- %s %s: c0/p0 %s; c0/p1 %s' %
                    (bad['case'], bad['metric'], bad['c0_p0']['blocks_pct'], bad['c0_p1']['blocks_pct']))
    rows += ['', 'All other adverse blocks, sample-floor diagnostics and cap hits remain in metrics.json.',
             'CPU is the server process for TCP and the embedded driver process for Commands/request.',
             'Numeric before/after process samples do not observe constructor/first-use threads or post-exit balance.',
             'Write/Sync checks retain the original service SIGKILL or driver-normal-exit reopen boundary; no power-loss claim.',
             'Normal ELF-body validation is inherited from original acquisition; dependency rlib bodies are not scanned here.',
             'No performance adoption follows from this diagnostic result.']
    return '\n'.join(rows) + '\n'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--study', required=True, choices=STUDIES)
    parser.add_argument('--mode', required=True, choices=['memory', 'write', 'sync'])
    parser.add_argument('--source-kit', required=True, type=Path)
    parser.add_argument('--archive-dir', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    kit, root, output = args.source_kit.resolve(), args.archive_dir.resolve(), args.output.resolve()
    require(output != root and root not in output.parents and output != kit and kit not in output.parents,
            'output must be separate from immutable archive/source trees')
    output.mkdir(parents=True, exist_ok=False)
    cfg = STUDIES[args.study]
    receipt = {'schema': 'pr158-original-R1-offline-revalidation-r1', 'complete': False,
               'study': args.study, 'mode': args.mode, 'product_processes': 0, 'compiler_processes': 0,
               'original_input_modified': False, 'original_ci_failure_preserved': True,
               'performance_accepted': False, 'upstream_artifact_reference': cfg['artifacts'][args.mode],
               'original_run_id': cfg['run_id'], 'original_helper': cfg['helper']}
    try:
        receipt['archive'] = verify_directory(root)
        original, plan, patched, builds = source_and_contract(kit, root, cfg, args.mode)
        receipt['original_execution'] = {'identity': identity(root / 'execution.json'),
                                         'complete': original['complete'], 'failure': original['failure'],
                                         'runner': original['runner']}
        receipt['plan_before'] = identity(root / 'plan.json')
        receipt['in_memory_change'] = {'only_field': 'measurement_sources',
                                      'before': plan['measurement_sources'], 'after': patched['measurement_sources']}
        receipt['builds'] = builds
        verify_bytes = (kit / 'verify_ordinary.py').read_bytes()
        view = ReadOnlyView(root, patched)
        verdict, reads = run_original_validator(verify_bytes, view, patched)
        receipt['unaltered_validator'] = {'bytes': len(verify_bytes), 'sha256': digest(verify_bytes), 'verdict': verdict}
        receipt['virtual_mapping'] = {'panel': view.panel, 'panel_member': 'raw/panel',
                                      'exact_manifests': view.exact, 'members_read': reads,
                                      'original_path_strings_preserved': True}
        rows = [json.loads(line) for line in (root / 'raw/panel/runs.jsonl').read_text().splitlines()]
        metrics = calculate(root, rows)
        save(output / 'metrics.json', metrics)
        text = report_text(args.study, args.mode, metrics)
        (output / 'REPORT.md').write_text(text)
        receipt.update(complete=True, actual_rows=len(rows), metrics=identity(output / 'metrics.json'),
                       report=identity(output / 'REPORT.md'), script=identity(Path(__file__).resolve()))
        save(output / 'receipt.json', receipt)
        print(text, end='')
        print('OFFLINE_REVALIDATION_RESULT ' + json.dumps({
            'complete': True, 'study': args.study, 'mode': args.mode, 'rows': len(rows),
            'original_ci_still_failed': True, 'validator': verdict,
            'all_three_adverse_both_parents': metrics['all_three_adverse_both_parents'],
            'below_10000_clients': len(metrics['below_10000_client_diagnostic']),
            'cap_hits': metrics['cap_hits'], 'products_executed': 0, 'performance_accepted': False}, sort_keys=True),
            flush=True)
    except BaseException as error:
        receipt['failure'] = {'type': type(error).__name__, 'message': str(error)}
        save(output / 'receipt.json', receipt)
        print('OFFLINE_REVALIDATION_FAILURE ' + json.dumps(receipt['failure']), flush=True)
        raise


if __name__ == '__main__':
    main()

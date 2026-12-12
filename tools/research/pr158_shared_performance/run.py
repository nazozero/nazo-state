#!/usr/bin/env python3
"""Small adapter for the unchanged d8df4941 default-profile study."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import traceback

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
UPSTREAM = 'd8df4941aa7664b40768b5d2bd1c87f6d8d58676'
FILES = ('framework.py', 'contracts.py', 'measurement.py', 'process_metrics.py',
         'driver.rs', 'sync_group_recovery.rs', 'test_controls.py', 'test_framework.py',
         'global-performance.workflow.yml', 'frozen-runs.json')
PANELS = {'memory': ('paired-native-tcp', 'memory'), 'api': ('paired-commands-request', 'api')}


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def save(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def git(*args, cwd=ROOT):
    return subprocess.check_output(['git', *args], cwd=cwd).decode().strip()


def config():
    value = json.loads((HERE / 'pairs.json').read_text())
    if value['schema'] != 'pr158-shared-performance-v1' or value['upstream'] != UPSTREAM:
        raise ValueError('unknown schema or changed frozen framework')
    if value['build_jobs'] != 2 or value['budget_seconds'] != 14400:
        raise ValueError('retain the successful runner build/time configuration')
    if {p['id'] for p in value['pairs']} != {'stats-owner'} or len(value['pairs']) != 1:
        raise ValueError('exactly the independent Stats owner pair is required')
    for pair in value['pairs']:
        for sha in (value['integration_base'], pair['baseline'], pair['candidate']):
            if not isinstance(sha, str) or not re.fullmatch('[0-9a-f]{40}', sha):
                raise ValueError('complete frozen lowercase source SHA required')
        if pair['candidate'] == pair['baseline']:
            raise ValueError('A/B identities must differ; AA uses the baseline ELF')
        if (pair['oracle_count'] != 7 or pair['oracle_filter'] != 'diagnostics::context_owner_tests'
                or pair['oracle_source'] != 'crates/nazo-state-server/src/diagnostics/context_owner_tests.rs'
                or pair['baseline_failure'] is not None):
            raise ValueError('unexpected common oracle')
        if pair['product_files'] != ['crates/nazo-state-server/src/client.rs',
                                     'crates/nazo-state-server/src/diagnostics.rs']:
            raise ValueError('the Stats owner leaf must retain its exact two-file production boundary')
    return value


def matrix(value):
    return {'include': [dict(id=pair['id'] + '-' + panel, pair=pair['id'], panel=panel)
                        for pair in value['pairs'] for panel in PANELS]}


def resolve(value):
    if git('rev-parse', '--is-shallow-repository') == 'true':
        subprocess.run(['git', 'fetch', '--unshallow', '--filter=blob:none', '--no-tags', 'origin'],
                       cwd=ROOT, check=True)
    refs = {UPSTREAM, value['integration_base'], '6b95449d493b72690265a5ec23ec0c7dcad1bf8e'}
    refs.update(pair[role] for pair in value['pairs'] for role in ('baseline', 'candidate'))
    subprocess.run(['git', 'fetch', '--filter=blob:none', '--no-tags', 'origin', *sorted(refs)],
                   cwd=ROOT, check=True)


def sources(value):
    result = {}
    def parents(sha):
        # Read the actual commit header: shallow boundaries can hide SHA^ even
        # when the immutable parent object is available in the native store.
        header = git('cat-file', 'commit', sha).split('\n\n', 1)[0]
        return [line[7:] for line in header.splitlines() if line.startswith('parent ')]
    for pair in value['pairs']:
        left, right = pair['baseline'], pair['candidate']
        if parents(right) != [left] or parents(left) != [value['integration_base']]:
            raise ValueError('each leaf must have its independent common parent directly above e08')
        changed = git('diff', '--name-only', left, right).splitlines()
        if sorted(changed) != sorted(pair['product_files'] + ['docs/convergence/source-manifest.json']):
            raise ValueError('unexpected production delta: ' + repr(changed))
        oracle = [git('rev-parse', sha + ':' + pair['oracle_source']) for sha in (left, right)]
        if oracle[0] != oracle[1]:
            raise ValueError('the two arms must use identical common oracle bytes')
        result[pair['id']] = dict(oracle_blob=oracle[0], sources={role: dict(
            sha=pair[role], tree=git('rev-parse', pair[role] + '^{tree}'))
            for role in ('baseline', 'candidate')})
    return result


def helpers(destination):
    destination.mkdir(parents=True, exist_ok=False)
    identities = {}
    for name in FILES:
        source = UPSTREAM + ':tools/research/pr158_global_performance/' + name
        path = destination / name
        with path.open('wb') as output:
            subprocess.run(['git', 'show', source], cwd=ROOT, stdout=output, check=True)
        identities[name] = dict(blob=git('rev-parse', source), sha256=digest(path), bytes=path.stat().st_size)
    return identities


def report(output, label):
    def read(name, default):
        path = output / name
        return json.loads(path.read_text()) if path.exists() else default
    aa = {row['cell']['id']: row for row in read('measurements/aa/summary.json', [])}
    ab = {row['cell']['id']: row for row in read('measurements/ab/summary.json', [])}
    state = read('status.json', {'status': 'failed-before-framework-output'})
    lines = ['## ' + label, '', 'Status: ' + state['status'] + '. Descriptive evidence; no automatic adoption.', '',
             'CPU/PSS below use server+client totals for TCP, the complete driver process for Native/Commands/request. '
             'P99 is whole checked-batch latency; low tail counts remain explicit.', '',
             '| Cell | AA / AB | Parent → candidate cmd/s | Paired ΔT | P99 µs | CPU ns/cmd | PSS KiB | T adverse pairs | Tail ≥10k |',
             '|---|---|---:|---:|---:|---:|---:|---:|---|']
    def values(row, key, decimals=1):
        value = row[key]
        return f"{value['baseline_median']:.{decimals}f} → {value['candidate_median']:.{decimals}f}"
    for cell_id in sorted(set(aa) | set(ab)):
        check, row = aa.get(cell_id, {}), ab.get(cell_id, {})
        reasons = check.get('aa_reasons', ['AA incomplete'])
        if not row.get('complete'):
            lines.append(f"| {cell_id} | {'PASS' if not reasons else 'REJECT'} | no complete AB | — | — | — | — | — | — |")
            continue
        tcp = row['cell']['surface'].startswith('tcp')
        throughput = row['commands_per_second']
        status = ('PASS' if not reasons else 'REJECT') + ' / ' + ('valid' if row.get('valid') else 'INVALID')
        lines.append('| ' + ' | '.join((cell_id, status,
            values(row, 'commands_per_second', 0), f"{100 * (throughput['paired_median'] - 1):+.2f}%",
            values(row, 'p99_us', 3), values(row, 'total_cpu_ns' if tcp else 'cpu_ns'),
            values(row, 'total_pss_kib' if tcp else 'pss_kib', 0), str(len(throughput['adverse_pairs'])) + '/4',
            'yes' if row.get('tail_sample_target_met') else 'NO')) + ' |')
    for cell_id, row in aa.items():
        if row.get('aa_reasons'):
            lines.append('\nAA rejected ' + cell_id + ': ' + json.dumps(row['aa_reasons']))
    for name in ('failure.txt', 'adapter-failure.txt'):
        failure = output / name
        if failure.exists():
            lines.extend(['', '```text', '\n'.join(failure.read_text().splitlines()[-18:]), '```'])
    text = '\n'.join(lines) + '\n'
    print(text, flush=True)
    if os.environ.get('GITHUB_STEP_SUMMARY'):
        with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as stream:
            stream.write(text)
    return text


def export(output, destination, metadata):
    """Export original compact records once; transient ELF/rlib bodies stay out."""
    destination.mkdir(parents=True, exist_ok=False)
    omitted, copied = {}, {}
    original_inventory = output / 'files.sha256.json'
    inventory = json.loads(original_inventory.read_text()) if original_inventory.exists() else {}
    if output.exists():
        for path in sorted(output.rglob('*')):
            if not path.is_file():
                continue
            relative = path.relative_to(output)
            with path.open('rb') as stream:
                magic = stream.read(8)
            if magic.startswith(b'\x7fELF') or magic == b'!<arch>\n':
                omitted[str(relative)] = dict(bytes=path.stat().st_size,
                    sha256=inventory.get(str(relative), {}).get('sha256'),
                    hash_source='original files.sha256.json; no additional ELF rehash')
                continue
            target = destination / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
            copied[str(relative)] = dict(bytes=target.stat().st_size, sha256=digest(target))
    save(destination / 'EXPORT.json', dict(metadata=metadata, files=copied, omitted_build_payloads=omitted,
         note='Original build manifests describe payloads retained and verified during this job only. '
              'They are excluded from this uploaded artifact. The original files.sha256.json includes those '
              'transient files; this EXPORT.json is the authoritative uploaded inventory. '
              'No independent ELF-body rehash is claimed from this artifact. Raw observations are unchanged.'))


def performance(args, value):
    if os.environ.get('ORACLE_CONFIG_SHA256') != digest(HERE / 'pairs.json'):
        raise ValueError('the successful prerequisite oracle must bind this exact pairs.json')
    gate = os.environ.get('ORACLE_RECEIPT_SHA256', '')
    if not re.fullmatch('[0-9a-f]{64}', gate):
        raise ValueError('the successful prerequisite oracle receipt hash is missing')
    resolve(value)
    identity = sources(value)
    pair = next(pair for pair in value['pairs'] if pair['id'] == args.pair)
    upstream = args.work.parent / ('helpers-' + args.pair + '-' + args.panel)
    helper_identity = helpers(upstream)
    sys.path.insert(0, str(upstream))
    spec = importlib.util.spec_from_file_location('shared_frozen_framework', upstream / 'framework.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.ROOT = ROOT  # The unchanged helpers were materialized outside the clean infrastructure checkout.
    comparison, segment = PANELS[args.panel]
    sys.argv = [str(upstream / 'framework.py'), '--candidate', pair['candidate'], '--paired-baseline', pair['baseline'],
                '--comparison', comparison, '--segment', segment, '--output', str(args.output), '--work', str(args.work),
                '--budget-seconds', str(value['budget_seconds']), '--build-jobs', str(value['build_jobs'])]
    metadata = dict(pair=pair, panel=args.panel, integration_base=value['integration_base'], sources=identity,
                    framework_commit=UPSTREAM, helpers=helper_identity, oracle_receipt_sha256=gate,
                    pairs_sha256=digest(HERE / 'pairs.json'), adapter_sha256=digest(Path(__file__)),
                    workflow_sha256=digest(ROOT / '.github/workflows/pr158-shared-performance.yml'),
                    counters_oracles_schedule_thresholds_changed=False)
    code = 2
    try:
        code = module.main()
    except BaseException:
        args.output.mkdir(parents=True, exist_ok=True)
        (args.output / 'adapter-failure.txt').write_text(traceback.format_exc())
        raise
    finally:
        text = report(args.output, args.pair + ' / ' + args.panel)
        (args.output / 'NUMBERS.md').write_text(text)
        export(args.output, args.export, metadata)
    return code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=('matrix', 'resolve', 'sources', 'performance'))
    parser.add_argument('--pair', choices=('stats-owner',))
    parser.add_argument('--panel', choices=tuple(PANELS))
    parser.add_argument('--output', type=Path)
    parser.add_argument('--work', type=Path)
    parser.add_argument('--export', type=Path)
    args = parser.parse_args()
    value = config()
    if args.action == 'matrix':
        print(json.dumps(matrix(value), separators=(',', ':')))
        return 0
    if args.action == 'resolve':
        resolve(value)
    if args.action in ('resolve', 'sources'):
        print(json.dumps(sources(value), sort_keys=True))
        return 0
    if not all((args.pair, args.panel, args.output, args.work, args.export)):
        parser.error('performance requires pair, panel, output, work and export')
    try:
        return performance(args, value)
    except BaseException:
        args.output.mkdir(parents=True, exist_ok=True)
        (args.output / 'adapter-failure.txt').write_text(traceback.format_exc())
        if not args.export.exists():
            text = report(args.output, args.pair + ' / ' + args.panel)
            (args.output / 'NUMBERS.md').write_text(text)
            export(args.output, args.export, dict(stage='pre-framework failure',
                pairs_sha256=digest(HERE / 'pairs.json'), adapter_sha256=digest(Path(__file__))))
        print(traceback.format_exc(), flush=True)
        return 2


if __name__ == '__main__':
    raise SystemExit(main())

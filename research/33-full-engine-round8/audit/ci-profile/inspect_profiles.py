#!/usr/bin/env python3
"""Retain small CI evidence and summarize existing samples; never run a workload.

Usage: python3 inspect_profiles.py /absolute/path/to/extracted/run.XXXXXX
The source-binding.json beside this script contains independently fetched GitHub
tree identities. Outputs stay beside this script. No perf.data or samples.txt
is copied. Raw counts are counts, not perf's period-weighted percentages.
"""
import hashlib
import json
import re
import shutil
import sys
from collections import Counter
from pathlib import Path

SOURCE = Path(sys.argv[1]).resolve()
DEST = Path(__file__).resolve().parent
REPO = DEST.parents[3]
REGISTRY = Path('/workspace/scratch/f24e11454917/toolchain/cargo/registry/src/index.crates.io-1949cf8c6b5b557f')


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_json(name, data):
    (DEST / name).write_text(json.dumps(data, indent=2) + '\n')


def has(frames, text):
    return any(text in f['symbol'] for f in frames)


def clock_leaf(frames):
    first = frames[0]
    if first['dso'] == '[vdso]':
        assert has(frames, 'clock_gettime') or has(frames, 'Timespec>::now')
        return True
    return first['symbol'] in ('clock_gettime', '<std::sys::pal::unix::time::Timespec>::now')


def owner(frames):
    return next((f['symbol'] for f in frames[1:]
                 if any(x in f['symbol'] for x in ('nazo_state::', 'kevy_', 'nazo_state_bench::'))), 'unresolved')


binding = json.loads((DEST / 'source-binding.json').read_text())
checks = []
for item in binding['expected_local_sources']:
    data = (REPO / item['path']).read_bytes()
    blob = hashlib.sha1(b'blob ' + str(len(data)).encode() + b'\0' + data).hexdigest()
    assert blob == item['blob_sha1'], item['path']
    checks.append({**item, 'sha256': digest(data), 'local_matches_immutable_merge_tree': True})
for item in binding['kevy_primary_sources']:
    data = (REGISTRY / item['local_package_path']).read_bytes()
    blob = hashlib.sha1(b'blob ' + str(len(data)).encode() + b'\0' + data).hexdigest()
    assert blob == item['blob_sha1'], item['local_package_path']
    item['sha256'] = digest(data)
    item['local_matches_pinned_upstream'] = True
binding['verified_local_sources'] = checks
binding['all_source_checks_match'] = True
zip_path = SOURCE.parent.parent / 'ci-profile.zip'
assert digest(zip_path.read_bytes()) == binding['artifact_zip_sha256']
binding['zip_hash_rechecked'] = True
write_json('source-binding.json', binding)

for name in ('status.json', 'environment.txt', 'commands.txt', 'build.txt', 'binary-notes.txt'):
    shutil.copyfile(SOURCE / name, DEST / name)

summary = {'definitions': {
    'exclusive_report_rows': 'Verbatim report overhead and sample count; 0.5% display cutoff. Overhead is sample-period weighted.',
    'raw_groups': 'Counts from perf script --no-inline. Inclusive any-frame groups overlap; never add them to exclusive groups.',
    'clock_leaf': 'Leaf is [vdso] with a clock caller, clock_gettime, or Timespec::now. Excludes time arithmetic and most call-site code.',
    'owner': 'First non-inline Nazo/Kevy/benchmark-containing ancestor after the leaf; compiler inlining can place work in the runner symbol.',
    'scope': 'Entire spawned process and own threads, including preload/warmup; user CPU only, not off-CPU latency or cache traffic.',
}, 'cases': {}}
examples = []
omitted = []
for selection in sorted(SOURCE.glob('*/selected-attempt.txt')):
    case = selection.parent.name
    selected = Path(selection.read_text().strip()).name
    path = selection.parent / selected
    out = DEST / case
    out.mkdir(exist_ok=True)
    shutil.copyfile(selection, out / 'selected-attempt.txt')
    for name in ('status.json', 'commands.txt', 'benchmark.jsonl', 'report.txt', 'record.stderr', 'script.stderr', 'report.stderr'):
        shutil.copyfile(path / name, out / name)
    (out / 'user').mkdir(exist_ok=True)
    for name in ('status.json', 'record.stderr'):
        shutil.copyfile(selection.parent / 'user' / name, out / 'user' / name)
    records = []
    for block in (path / 'samples.txt').read_text().strip().split('\n\n'):
        assert block.startswith('cpu-clock:u:')
        frames = []
        for line in block.splitlines()[1:]:
            m = re.match(r'\s*([0-9a-f]+) (.*) \((.*)\)$', line)
            assert m, line
            frames.append(dict(zip(('ip', 'symbol', 'dso'), m.groups())))
        assert len(frames) >= 2
        records.append((frames, block))
    status = json.loads((path / 'status.json').read_text())
    assert len(records) == status['samples'] == status['samples_with_two_or_more_frames']
    rows = []
    for line in (path / 'report.txt').read_text().splitlines():
        m = re.match(r'^\s*(\d+\.\d+)%\s+(\d+)\s+(\S+)\s+\[.\]\s+(.*?)\s+-\s+-\s*$', line)
        if m:
            pct, count, dso, symbol = m.groups()
            rows.append({'period_percent': float(pct), 'samples': int(count), 'dso': dso, 'symbol': symbol})
    predicates = {
        'clock_leaf': clock_leaf,
        'named_heap_leaf': lambda f: f[0]['symbol'] in ('malloc', 'cfree', 'realloc'),
        'libc_lock_leaf': lambda f: f[0]['symbol'].startswith('__lll_lock'),
        'deadline_frame_anywhere': lambda f: has(f, 'kevy_verbs::aof::deadline_frame'),
        'deadline_unix_ms_anywhere': lambda f: has(f, '<kevy_store::Store>::deadline_unix_ms'),
        'note_expired_anywhere': lambda f: has(f, '<kevy_store::Store>::note_expired'),
        'maintenance_anywhere': lambda f: has(f, 'nazo_state_bench::runner::run<'),
    }
    groups = {}
    for label, pred in predicates.items():
        selected_frames = [f for f, _ in records if pred(f)]
        contexts = Counter((f[0]['symbol'], owner(f)) for f in selected_frames)
        groups[label] = {'count': len(selected_frames), 'raw_count_percent': 100 * len(selected_frames) / len(records),
                         'leaf_and_owner': [{'leaf': a, 'owner': b, 'count': n} for (a, b), n in contexts.most_common()]}
    benchmark = json.loads((path / 'benchmark.jsonl').read_text())
    assert benchmark['source_revision'] == binding['profile_checkout']['sha']
    assert benchmark['source_dirty'] is False
    case_summary = {'samples': len(records), 'selected_attempt': selected,
                    'exclusive_report_rows': rows, 'raw_groups': groups}
    if case.endswith('-churn'):
        # main.rs uses [b'x'; payload]; byte_job and KevyWorker inspect only
        # successful GETDEL values. No possible wrap at these operation counts.
        measurement = benchmark['measurement']
        contribution = benchmark['config']['payload'] + 2 * ord('x')
        operations = measurement['successful_operations']
        assert operations * contribution < 2**64
        hit_returns, remainder = divmod(measurement['checksum'], contribution)
        assert remainder == 0 and hit_returns <= operations
        case_summary['derived_live_take_returns'] = {
            'formula': 'checksum / (payload_length + 2 * ASCII_x)',
            'contribution_per_live_return': contribution,
            'checksum': measurement['checksum'], 'successful_operations': operations,
            'live_returns': hit_returns, 'fraction': hit_returns / operations,
            'limit': 'A missing take may reflect expiry or interleaving; this is not an expiry-reason counter.',
        }
    summary['cases'][case] = case_summary
    selectors = []
    if case == 'nazo-churn':
        selectors = [('clock under remove', lambda f: clock_leaf(f) and has(f, '>::remove::')),
                     ('clock under byte-job owner', lambda f: clock_leaf(f) and 'NazoWorker' in owner(f))]
    if case in ('nazo-write', 'kevy-write'):
        selectors = [('synchronous free caller', lambda f: f[0]['symbol'] == 'cfree')]
    if case == 'kevy-churn':
        selectors = [('deadline realloc', lambda f: f[0]['symbol'] == 'realloc' and has(f, 'deadline_frame')),
                     ('deadline clock', lambda f: clock_leaf(f) and has(f, 'deadline_frame')),
                     ('deadline repeated lookup', lambda f: 'find_by_borrow' in f[0]['symbol'] and has(f, 'deadline_frame')),
                     ('maintenance libc lock wake', lambda f: f[0]['symbol'] == '__lll_lock_wake_private' and has(f, 'runner::run<')),
                     ('lazy expired free', lambda f: f[0]['symbol'] == 'cfree' and has(f, '>::live_entry'))]
    for title, pred in selectors:
        index, block = next((i, b) for i, (f, b) in enumerate(records, 1) if pred(f))
        examples.append(f'### {case}: {title}; original sample ordinal {index}\n{block}')
    for name in ('perf.data', 'samples.txt'):
        data = (path / name).read_bytes()
        omitted.append({'source': f'{case}/{selected}/{name}', 'bytes': len(data), 'sha256': digest(data), 'copied': False})
write_json('derived-summary.json', summary)
(DEST / 'selected-stacks.txt').write_text('Selected original stacks; not a random subsample. Sample ordinals are 1-based.\n\n' + '\n\n'.join(examples) + '\n')
write_json('omitted-raw-files.json', omitted)
print(json.dumps({'cases': len(summary['cases']), 'source_checks': len(checks),
                  'zip_hash_matches': True, 'retained_bytes': sum(p.stat().st_size for p in DEST.rglob('*') if p.is_file())}))

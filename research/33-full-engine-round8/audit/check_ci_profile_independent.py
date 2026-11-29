#!/usr/bin/env python3
"""Independent static/numeric review of existing CI artifacts; no perf or benchmark."""
import collections
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import zipfile

ROOT = Path(__file__).resolve().parents[3]
REVIEW = ROOT / 'research/33-full-engine-round8/audit'
RETAINED = REVIEW / 'ci-profile'
ORIGINAL = ROOT.parent / 'ci-profile/run.PTzsBI'


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read_json(path):
    return json.loads(path.read_bytes())


def parse_samples(text):
    events = []
    for block in text.strip().split('\n\n'):
        lines = block.splitlines()
        require(lines[0].strip() == 'cpu-clock:u:', 'unexpected decoded sample label')
        frames = []
        for line in lines[1:]:
            match = re.fullmatch(r'\s*[0-9a-fA-F]+ (.*) \((.*)\)', line)
            require(match is not None, 'unrecognized frame line')
            frames.append((match[1], match[2]))
        require(len(frames) >= 2, 'less than two stack frames')
        events.append(frames)
    return events


def raw_groups(events):
    groups = collections.Counter()
    clock_owners = collections.Counter()
    details = collections.Counter()
    for frames in events:
        names = [name for name, _ in frames]
        leaf, dso = frames[0]
        deadline = any('kevy_verbs::aof::deadline_frame' in name for name in names)
        deadline_ms = any('::deadline_unix_ms' in name for name in names)
        maintenance = any('nazo_state_bench::runner::run<' in name and 'closure#0' in name for name in names)
        clock = ('clock_gettime' == leaf or 'Timespec>::now' in leaf or
                 (dso == '[vdso]' and any('clock_gettime' == name or 'Timespec>::now' in name for name in names[1:])))
        for group, condition in (
                ('clock_leaf', clock), ('named_heap_leaf', leaf in ('malloc', 'cfree', 'realloc')),
                ('libc_lock_leaf', leaf in ('__lll_lock_wait_private', '__lll_lock_wake_private')),
                ('deadline_frame_anywhere', deadline), ('deadline_unix_ms_anywhere', deadline_ms),
                ('note_expired_anywhere', any('::note_expired' in name for name in names)),
                ('maintenance_anywhere', maintenance)):
            groups[group] += bool(condition)
        if clock:
            owner = next((name for name in names[1:] if 'nazo_state' in name or 'kevy_' in name), '<none>')
            clock_owners[owner] += 1
        details['deadline_unix_ms_not_under_frame'] += deadline_ms and not deadline
        details['deadline_realloc_leaf'] += deadline and leaf == 'realloc'
        details['deadline_reserve_leaf'] += deadline and 'reserve::do_reserve_and_handle' in leaf
        details['deadline_grow_leaf'] += deadline and 'finish_grow' in leaf
        details['libc_lock_maintenance_leaf'] += maintenance and leaf in ('__lll_lock_wait_private', '__lll_lock_wake_private')
        details['libc_wake_maintenance_leaf'] += maintenance and leaf == '__lll_lock_wake_private'
        details['cfree_live_entry_leaf'] += leaf == 'cfree' and any('::live_entry' in name for name in names)
        details['write_contended_leaf'] += '::write_contended' in leaf
    return dict(groups), dict(clock_owners), dict(details)


def report_rows(text):
    rows = []
    for line in text.splitlines():
        match = re.match(r'^\s*([0-9]+\.[0-9]+)%\s+([0-9]+)\s+(\S+)\s+\[\.\]\s+(.*)', line)
        if match:
            symbol = re.sub(r'\s+-\s+-\s*$', '', match[4]).rstrip()
            rows.append(dict(period_percent=float(match[1]), samples=int(match[2]), dso=match[3], symbol=symbol))
    return rows


def main():
    os.sched_setaffinity(0, {0})
    lock_path = Path('/tmp/nazo-state-round5-timing.lock')
    with lock_path.open('a+b') as lock:
        print('waiting common lock for static CI artifact audit', flush=True)
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        fd, named = os.fstat(lock.fileno()), lock_path.stat()
        require((fd.st_dev, fd.st_ino) == (named.st_dev, named.st_ino), 'lock inode differs')
        derived = read_json(RETAINED / 'derived-summary.json')
        binding = read_json(RETAINED / 'source-binding.json')
        primary = read_json(REVIEW / 'ci-profile-independent-source.json')
        remote_blobs = {row['path']: row for row in primary['blobs']}
        source_checks = []
        for entry in binding['verified_local_sources']:
            data = (ROOT / entry['path']).read_bytes()
            blob = hashlib.sha1(b'blob ' + str(len(data)).encode() + b'\0' + data).hexdigest()
            remote = remote_blobs[entry['path']]
            require(blob == entry['blob_sha1'] == remote['sha'] and len(data) == entry['size'] == remote['size'] and
                    sha(data) == entry['sha256'], 'immutable source mismatch: ' + entry['path'])
            source_checks.append(dict(path=entry['path'], sha256=sha(data), git_blob_sha1=blob))
        require(len(source_checks) == 22 and primary['tree_truncated'] is False, 'source tree coverage differs')
        require(primary['commit']['sha'] == binding['profile_checkout']['sha'] and
                primary['commit']['tree'] == binding['profile_checkout']['tree'] and
                primary['commit']['parents'] == binding['profile_checkout']['parents'], 'independent commit metadata differs')
        zip_path = RETAINED / 'original-artifact.zip'
        require(sha(zip_path.read_bytes()) == binding['artifact_zip_sha256'], 'original artifact ZIP SHA differs')
        omitted = {entry['source']: entry for entry in read_json(RETAINED / 'omitted-raw-files.json')}
        cases = {}
        with zipfile.ZipFile(zip_path) as original_zip:
            require(not any(name.endswith('/nazo-state-bench') for name in original_zip.namelist()), 'unexpected archived ELF')
            for case in sorted(derived['cases']):
                zip_name = next(name for name in original_zip.namelist() if name.endswith('/' + case + '/sudo/samples.txt'))
                raw = original_zip.read(zip_name)
                require(sha(raw) == omitted[case + '/sudo/samples.txt']['sha256'], 'decoded source SHA differs')
                for name in ('report.txt', 'benchmark.jsonl', 'commands.txt', 'status.json'):
                    member = next(n for n in original_zip.namelist() if n.endswith('/' + case + '/sudo/' + name))
                    require((RETAINED / case / name).read_bytes() == original_zip.read(member),
                            'retained evidence differs: ' + case + '/' + name)
                events = parse_samples(raw.decode())
                status = read_json(RETAINED / case / 'status.json')
                require(len(events) == status['samples'] == status['samples_with_two_or_more_frames'] == derived['cases'][case]['samples'],
                        'sample-count mismatch: ' + case)
                groups, owners, details = raw_groups(events)
                for key, value in groups.items():
                    require(value == derived['cases'][case]['raw_groups'][key]['count'], 'raw category mismatch: ' + case + '/' + key)
                reports = report_rows((RETAINED / case / 'report.txt').read_text())
                require(reports == derived['cases'][case]['exclusive_report_rows'], 'exclusive report transcription differs: ' + case)
                benchmark = read_json(RETAINED / case / 'benchmark.jsonl')
                require(benchmark['source_revision'] == primary['commit']['sha'] and benchmark['source_dirty'] is False and
                        benchmark['measurement']['errors'] == 0, 'benchmark identity/errors differ')
                measure, config = benchmark['measurement'], benchmark['config']
                require(measure['attempted_operations'] == measure['successful_operations'], 'failed measured operations')
                require(config['payload'] == 64 and config['threads'] == 2 and config['shards'] == 256 and config['keys'] == 65536 and
                        config['seconds'] == 5 and config['warmup'] == 1 and config['repetitions'] == 1,
                        'unexpected common CI input')
                result = dict(samples=len(events), sample_file_sha256=sha(raw), minimum_frames=min(map(len, events)),
                              raw_groups=groups, clock_owners=owners, details=details, exclusive_rows_checked=len(reports))
                if case.endswith('-churn'):
                    checksum, operations = measure['checksum'], measure['successful_operations']
                    require(operations * 304 < 1 << 64 and checksum % 304 == 0, 'checksum overflow/divisibility concern')
                    live = checksum // 304
                    require(live <= operations, 'more live returns than successful operations')
                    expected = derived['cases'][case]['derived_live_take_returns']
                    require(live == expected['live_returns'] and live / operations == expected['fraction'], 'TTL live-return calculation differs')
                    result['ttl'] = dict(checksum=checksum, contribution=304, operations=operations, live_returns=live,
                                         live_return_percent=100 * live / operations, not_an_expiry_reason_counter=True)
                if case.endswith('-read'):
                    require(measure['checksum'] == measure['successful_operations'] * 304, 'read checksum is not a full live-hit count')
                cases[case] = result
        summary = dict(status='numeric_and_source_checks_passed', independent=True, benchmark_executed=False,
                       imported_original_analysis=False, source_checks=source_checks, artifact_zip_sha256=sha(zip_path.read_bytes()),
                       primary_source_receipt_sha256=sha((REVIEW / 'ci-profile-independent-source.json').read_bytes()),
                       reviewed_report_sha256=sha((REVIEW / 'CI_PROFILE_REVIEW.md').read_bytes()), cases=cases,
                       script_sha256=sha(Path(__file__).read_bytes()))
        (REVIEW / 'ci-profile-independent-checks.json').write_text(json.dumps(summary, indent=2, sort_keys=True) + '\n')
        named = lock_path.stat()
        require((fd.st_dev, fd.st_ino) == (named.st_dev, named.st_ino), 'lock changed during static audit')
        fcntl.flock(lock.fileno(), fcntl.LOCK_UN)
    print(json.dumps({name: dict(samples=row['samples'], groups=row['raw_groups'], details=row['details'], ttl=row.get('ttl'))
                      for name, row in cases.items()}, indent=2))


if __name__ == '__main__':
    main()

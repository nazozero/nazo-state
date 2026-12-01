#!/usr/bin/env python3
"""Verify retained archives and replay hot-result arithmetic without old paths or ELF execution."""
import argparse
import fcntl
import hashlib
import json
from pathlib import Path
import tarfile

from adjacent import check_config, paired
from verify import summarize, validate

HERE = Path(__file__).resolve().parent
COUNTS = {'screen-v2': 96, 'adjacent-screen': 105, 'qualified-tail': 57}
BUILDS = ('candidate-v2', 's3-final', 's4', 'baseline-final',
          'acceptance-baseline', 'acceptance-s3', 'cold-base', 'cold-s3')


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def inspect_archive(path, receipt, retained, identities):
    with path.open('rb') as stream:
        require(hashlib.file_digest(stream, 'sha256').hexdigest() == receipt['sha256'],
                'compressed hash: ' + path.name)
    require(path.stat().st_size == receipt['bytes'], 'compressed size: ' + path.name)
    with tarfile.open(path, 'r:xz') as archive:
        expected = json.load(archive.extractfile('CONTENT_MANIFEST.json'))
        expected = {row['path']: row for row in expected}
        require(len(expected) == receipt['files'], 'member count: ' + path.name)
        seen = set()
        for member in archive:
            require(member.isfile(), 'unexpected non-file archive member')
            if member.name == 'CONTENT_MANIFEST.json':
                continue
            require(member.name not in seen and member.name in expected, 'duplicate/unknown member')
            seen.add(member.name)
            content = archive.extractfile(member).read()
            actual = dict(path=member.name, bytes=len(content), sha256=digest(content))
            require(actual == expected[member.name], 'member hash/size: ' + member.name)
            identities[member.name] = actual
            if member.name.endswith('.json') and member.name.startswith('builds/'):
                retained[member.name] = content
            if any(member.name.startswith('results/' + name + '/') for name in COUNTS):
                retained[member.name] = content
        require(seen == set(expected), 'incomplete archive')
        require(sum(row['bytes'] for row in expected.values()) == receipt['uncompressed_bytes'],
                'uncompressed byte count')


def replay(name, retained, elf_hashes, archived_builds):
    prefix = 'results/' + name + '/'
    read = lambda leaf: json.loads(retained[prefix + leaf])
    plan = read('plan.json')
    rows = [json.loads(line) for line in retained[prefix + 'rows.jsonl'].splitlines()]
    require(len(rows) == len(plan['specs']) == COUNTS[name], 'process count: ' + name)
    require(digest((HERE / 'verify.py').read_bytes()) == plan['source_sha256']['verify.py'],
            'replay validator differs from frozen source')
    if name != 'screen-v2':
        require(digest((HERE / 'adjacent.py').read_bytes()) == plan['source_sha256']['adjacent.py'],
                'paired arithmetic differs from frozen source')
        require(read('execution-start.json')['plan_sha256'] == digest(retained[prefix + 'plan.json']),
                'exclusive attempt marker differs')
        builds, build_receipts = read('builds.json'), read('build-receipt-hashes.json')
        for label, build_label in {'base': 'baseline-final', 'kevy': 'baseline-final',
                                  's3': 's3-final', 's4': 's4'}.items():
            expected = archived_builds[build_label]
            require(builds[label] == expected['record'] and
                    build_receipts[label]['sha256'] == expected['sha256'],
                    'cohort/top-level build receipt differs')
    else:
        require(read('build.json') == archived_builds['candidate-v2']['record'],
                'initial cohort/top-level build receipt differs')
    reviews = []
    rank_count = 0
    for row, spec in zip(rows, plan['specs']):
        require(all(row[key] == value for key, value in spec.items()), 'planned row differs')
        receipt = read(row['id'] + '.json')
        require(receipt['status'] == 'ok' and receipt['returncode'] == 0 and receipt['spec'] == spec,
                'failed or mismatched original receipt')
        raw = json.loads(receipt['stdout'])
        require(all(row[key] == value for key, value in raw.items()), 'raw stdout differs')
        require(receipt['binary_sha256'] in elf_hashes, 'measured executable is not archived')
        argv = receipt['argv']
        require(raw['config']['directory'] == argv[argv.index('--directory') + 1],
                'recorded directory differs from original argv')
        check_config(raw, spec, plan['options'], Path(raw['config']['directory']))
        review = dict(id=row['id'])
        if name != 'screen-v2':
            label = row['variant']
            review['variant'] = label
            require(receipt['binary_sha256'] == builds[label]['binary_sha256'] and
                    receipt['variant_build_receipt'] == build_receipts[label], 'variant build binding')
        else:
            require(receipt['binary_sha256'] == archived_builds['candidate-v2']['record']['binary_sha256'],
                    'initial cohort selected the wrong ELF')
        review.update(validate(raw))
        reviews.append(review)
        # Integer-rank check is independent of float percentile multiplication.
        for role in raw['roles'].values():
            for boundary in ('request', 'api'):
                hist = role[boundary]
                if name == 'qualified-tail' and role['operations']:
                    require(hist['samples'] >= plan['options']['minimum_samples'] >= 100000 and
                            hist['p999_ns'] is not None, 'active role lacks its own qualified population')
                for field, numerator, denominator in (('p95_ns', 95, 100),
                        ('p99_ns', 99, 100), ('p999_ns', 999, 1000)):
                    if hist[field] is None:
                        continue
                    rank = (hist['samples'] * numerator + denominator - 1) // denominator
                    before = 0
                    for upper, count in hist['buckets']:
                        if before + count >= rank:
                            require(before < rank and hist[field] == upper, 'integer quantile rank')
                            break
                        before += count
                    else:
                        raise ValueError('quantile rank absent from raw buckets')
                    rank_count += 1
    require(reviews == read('verification.json'), 'structural/count/resource replay differs')
    pairs = summarize(rows) if name == 'screen-v2' else paired(rows, plan['options']['repetitions'])
    require(pairs == read('pairs.json'), 'paired metric replay differs')
    if name == 'qualified-tail':
        require(sum(r['qualified_populations'] for r in reviews) == 198 and rank_count == 594,
                'qualified population/rank coverage differs')
    return dict(cohort=name, processes=len(rows), operations=sum(r['operations'] for r in reviews),
                qualified_populations=sum(r['qualified_populations'] for r in reviews),
                integer_quantile_ranks=rank_count, paired_cells=len(pairs))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--artifacts', type=Path, default=HERE / 'artifacts')
    parser.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = parser.parse_args()
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        manifest = json.loads((args.artifacts / 'manifest.json').read_text())
        retained, identities = {}, {}
        for receipt in manifest['archives']:
            inspect_archive(args.artifacts / receipt['file'], receipt, retained, identities)
        elf_hashes, archived_builds = set(), {}
        for label in BUILDS:
            filename = 'memory-build.json' if label.startswith('acceptance-') else 'build.json'
            build = json.loads(retained['builds/' + label + '/' + filename])
            archived_builds[label] = dict(record=build,
                sha256=digest(retained['builds/' + label + '/' + filename]))
            identity = identities['binaries/' + label + '/' + Path(build['binary']).name]
            require(identity['sha256'] == build['binary_sha256'], 'build/ELF mismatch: ' + label)
            require(build['rustc'].startswith('rustc 1.100.0 '), 'performance compiler mismatch')
            for relative, expected in build['source_files'].items():
                source = identities['source-by-build/' + label + '/' + relative]
                require(source['sha256'] == expected, 'build/source mismatch: ' + label + '/' + relative)
            elf_hashes.add(identity['sha256'])
        results = [replay(name, retained, elf_hashes, archived_builds) for name in COUNTS]
        print(json.dumps(dict(passed=True, archives=len(manifest['archives']),
            verified_members=len(identities), exact_performance_builds=len(BUILDS), replay=results,
            scope='all member hashes; hot arithmetic above; other independent audit receipts retained; no binary executed'),
            ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()

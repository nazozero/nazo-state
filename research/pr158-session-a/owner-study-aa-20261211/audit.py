#!/usr/bin/env python3
"""Independent read-only review of an already collected Session A artifact."""
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
from statistics import median
import sys


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text())


def main(directory):
    out = {'issues': [], 'artifact': str(directory.resolve()), 'builds': {},
           'recovery': {}, 'phases': {}, 'performance_accepted': False}
    def require(condition, description):
        if not condition:
            out['issues'].append(description)

    out['status'] = read(directory/'status.json')
    plan = read(directory/'plan.json')
    out['plan'] = {key: plan[key] for key in ('profile', 'sources', 'owner_sources',
                                           'environment', 'topology', 'github')}
    inventory = read(directory/'files.sha256.json')
    for relative, expected in inventory.items():
        path = directory/relative
        require(path.is_file(), 'missing artifact file: '+relative)
        if path.is_file():
            require(path.stat().st_size == expected['bytes'] and sha(path) == expected['sha256'],
                    'artifact identity mismatch: '+relative)
    out['inventory_count'] = len(inventory)
    core = {'fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic',
            'search', 'timeseries', 'vector'}
    service = {'default', 'probabilistic', 'sentinel', 'timeseries', 'vector'}
    manifests = {}
    for path in sorted((directory/'builds').glob('*/manifest.json')):
        role = path.parent.name
        m = read(path)
        manifests[role] = m
        report = {'complete': m['complete'], 'source': m['source'], 'profile': m['profile'],
                  'binaries': m['binaries']}
        require(m['source']['head'] == plan['sources'][role], role+': wrong source')
        require(m['profile'] == 'full-o3-off-cgu128', role+': wrong profile')
        if m['complete']:
            require(set(m['core_features']) == core and set(m['server_features']) == service,
                    role+': incomplete full features')
            command_path = path.parent/'first-party-rustc.txt'
            commands = command_path.read_text().splitlines()
            require(len(commands) == 3, role+': expected three compiler commands')
            require(sum('--crate-name nazo_state ' in s for s in commands) == 1,
                    role+': missing unique core compilation')
            require(sum('--crate-name nazo_state_server ' in s for s in commands) == 2,
                    role+': missing lib/bin service compilation')
            for command in commands:
                require(all(flag in command for flag in ('-C opt-level=3', '-C codegen-units=128',
                                                         '-C lto=off')), role+': codegen mismatch')
                require(m['compiler_elf']['path'] in command, role+': compiler path mismatch')
            report.update(core_features=m['core_features'], server_features=m['server_features'],
                          native_shards=m['native_shards'])
        out['builds'][role] = report
    complete = [m for m in manifests.values() if m['complete']]
    if complete:
        require(len({m['repository'] for m in complete}) == 1, 'different measured paths')
        require(len({m['binaries']['wire-driver']['sha256'] for m in complete}) == 1,
                'wire ELF identity differs')
        require(len({m['native_shards'] for m in complete}) == 1, 'native shard count differs')

    recovery = directory/'recovery-oracle.json'
    if recovery.exists():
        out['recovery'] = read(recovery)
        expected = {(mode, disabled, barrier, shared, str(width))
            for mode, disabled in [('sync', 'false'), ('sync', 'true'), ('sync-group', 'false')]
            for barrier in ('false', 'true') for shared in ('false', 'true')
            for width in (4096, 16384, 65536, 65537)}
        for role, evidence in out['recovery']['cases'].items():
            logs = list((directory/'commands').glob('*-recovery-oracle-'+role+'.stdout'))
            require(len(logs) == 1, role+': missing recovery stdout')
            if len(logs) != 1:
                continue
            raw = logs[0].read_text()
            rows = re.findall(r'mode=(sync(?:-group)?) disable_group=(true|false) '
                r'explicit_barrier=(true|false) shared=(true|false) width=(\d+) '
                r'recovered_keys=(\d+) writers=(\d+) waves=(\d+)', raw)
            require(len(rows) == 48 and {row[:5] for row in rows} == expected,
                    role+': recovery combinations differ')
            require(all(row[5:] == ('1' if row[3] == 'true' else '4', '4', '3') for row in rows),
                    role+': recovery key/writer/wave contract differs')
            require('test result: ok.' in raw and sha(logs[0]) == evidence['log_sha256'],
                    role+': recovery success/identity differs')
            require(evidence['server_sha256'] == manifests[role]['binaries']['server']['sha256'],
                    role+': recovery used wrong ELF')

    for path in sorted((directory/'measurements').glob('*/summary.json')):
        phase = path.parent.name
        rows = [json.loads(line) for line in (path.parent/'runs.jsonl').read_text().splitlines()]
        cells = read(path)
        report = {'observations': len(rows), 'cells': []}
        for cell in cells:
            selected = [row for row in rows if row['cell_id'] == cell['cell']['id']]
            identities = [(row['block'], row['role']) for row in selected]
            require(len(identities) == len(set(identities)), phase+': duplicated cell observation')
            roles = list(plan['phases'][phase])
            expected = {(block, role) for block in range(4) for role in roles}
            actual_complete = set(identities) == expected
            require(actual_complete == cell['complete'], phase+': completeness summary differs')
            item = {'cell': cell['cell'], 'observed': len(selected), 'complete': actual_complete}
            if actual_complete:
                valid = all(row['minimum_batches_met'] and row['time_target_met']
                    and row['final_state_verified'] and (row['mode'] == 'memory' or row['reopen_verified'])
                    and all(sample['batches'] >= 1000 for sample in row['samples']) for row in selected)
                require(valid == cell['valid'], phase+': validity summary differs')
                paired = [[next(row for row in selected if row['block'] == block and row['role'] == role)
                           for role in roles] for block in range(4)]
                ratios = {metric: [right[metric]/left[metric] for left, right in paired]
                    for metric in ('commands_per_second', 'p99_us', 'cpu_ns', 'rss_kib', 'pss_kib')}
                item.update(valid=valid, ratios=ratios,
                    minimum_batches=min(sample['batches'] for row in selected for sample in row['samples']),
                    minimum_seconds=min(sample['seconds'] for row in selected for sample in row['samples']))
                for metric, values in ratios.items():
                    require(values == cell[metric]['paired_ratios'], phase+': paired ratios differ')
                if phase.startswith('aa'):
                    rejected = not valid
                    for metric, (center, maximum) in plan['aa_limits'].items():
                        values = ratios[metric]
                        rejected |= abs(median(values)-1) > center+1e-12
                        rejected |= any(abs(value-1) > maximum+1e-12 for value in values)
                    for metric in ('rss_kib', 'pss_kib'):
                        rejected |= any(abs(right[metric]-left[metric]) > max(4096, .05*left[metric])
                                        for left, right in paired)
                    require(rejected == bool(cell['aa_reasons']), phase+': AA decision differs')
                    item.update(aa_rejected=rejected, aa_reasons=cell['aa_reasons'])
            report['cells'].append(item)
        out['phases'][phase] = report

    if 'aa' in out['phases']:
        aa_rejected = any(not cell['complete'] or cell.get('aa_rejected', False)
                          for cell in out['phases']['aa']['cells'])
        require(not aa_rejected or set(out['phases']) == {'aa'}, 'A/B ran despite rejected owner AA')
    raw_review = dict(histogram_files=0, pooled_rows_checked=0, compact_hashes_checked=0)
    for path in sorted((directory/'measurements').glob('*/runs.jsonl')):
        for row in (json.loads(line) for line in path.read_text().splitlines()):
            label = f"{row['block']}-{row['role']}-{row['surface']}-{row['mode']}-{row['workload']}"
            raw = path.parent/row['cell_id']/'raw'/label
            pooled = Counter()
            for index, sample in enumerate(row['samples']):
                bins = Counter()
                for line in (raw/'hist'/str(index)).read_text().splitlines():
                    ns, count = map(int, line.split())
                    require(ns >= 0 and count > 0, 'invalid histogram entry: '+str(raw))
                    bins[ns] += count
                require(sum(bins.values()) == sample['batches'], 'histogram sample count: '+str(raw))
                pooled.update(bins)
                raw_review['histogram_files'] += 1
            rank = (sum(pooled.values())*99+99)//100
            percentile = None
            for ns, count in sorted(pooled.items()):
                rank -= count
                if rank <= 0:
                    percentile = ns/1000
                    break
            require(percentile == row['p99_us'], 'pooled P99 differs: '+str(raw))
            receipt = read(raw/'files.json')
            require(receipt['complete'] and not receipt['failed'] and not receipt['retention_errors'],
                    'incomplete raw retention: '+str(raw))
            for relative, expected in receipt['files'].items():
                if expected['payload_retained']:
                    require(sha(raw/relative) == expected['sha256'], 'raw file identity: '+str(raw/relative))
                    raw_review['compact_hashes_checked'] += 1
            raw_review['pooled_rows_checked'] += 1
    out['raw_review'] = raw_review
    for path in sorted((directory/'commands').glob('*.json')):
        r = read(path)
        if r.get('exit') not in (0, None):
            out.setdefault('failed_commands', []).append({'path':str(path.relative_to(directory)),
                'command':r['command'], 'exit':r['exit'], 'seconds':r['seconds']})
    print(json.dumps(out, indent=2))
    return bool(out['issues'])


if __name__ == '__main__':
    sys.exit(main(Path(sys.argv[1])))

#!/usr/bin/env python3
"""Join actual independent reader outcomes against one fully retained input.

This gate verifies the provenance and receipt agreement. It does not import a
producer, rerun numerical calculations, execute an ELF, or imply adoption.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import sys

import fetch_demand_reuse_artifact as fetch

RAW_PROTOCOL = 'b248c1a354380931abbd4c493304e2a1c096cbe5689443d630c066315f700719'
CANONICAL_PROTOCOL = '36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd'
READER_SCHEMAS = {
    'source': 'pr158.independent-demand-reuse-source-audit.v1',
    'metrics': 'pr158.independent-demand-metrics-audit.v1',
}
CONTROL_NAMES = ('harness', 'source', 'metrics')
STEP_NAMES = ('case', 'controls', 'git', 'download', 'source', 'metrics')
MAX_JSON_BYTES = 16 * 1024**2


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_json(path):
    path = Path(path)
    with path.open('rb') as source:
        raw = source.read(MAX_JSON_BYTES + 1)
    require(len(raw) <= MAX_JSON_BYTES, 'bounded audit JSON exceeded: ' + path.name)
    return json.loads(raw)


def reference(root, item, expected):
    require(isinstance(item, dict) and item.get('path') == expected, 'unexpected provenance reference: ' + expected)
    identity = fetch.file_identity(root / expected)
    require(type(item.get('bytes')) is int and item['bytes'] == identity['bytes']
        and item.get('sha256') == identity['sha256'], 'provenance reference bytes differ: ' + expected)
    return identity


def controls_proof(directory):
    """Require real positive unittest counts; a zero-test exit 0 is insufficient."""
    results = {}
    for name in CONTROL_NAMES:
        path = Path(directory) / (name + '-controls.stderr')
        with path.open('rb') as stream:
            raw = stream.read(16 * 1024**2 + 1)
        require(len(raw) <= 16 * 1024**2, 'control log unexpectedly large: ' + name)
        text = raw.decode('utf-8')
        counts = re.findall(r'^Ran (\d+) tests? in ', text, re.M)
        require(len(counts) == 1 and int(counts[0]) > 0
            and re.search(r'^OK\s*$', text, re.M) is not None,
            name + ' controls did not actually complete a positive test count')
        results[name] = {'tests': int(counts[0]), 'stderr': fetch.file_identity(path)}
        stdout = path.with_suffix('.stdout')
        require(stdout.is_file(), name + ' raw control stdout is absent')
        results[name]['stdout'] = fetch.file_identity(stdout)
    return results


def download_proof(source_case, provenance, evidence):
    case = fetch.load_case(source_case)
    provenance = Path(provenance).resolve()
    root = provenance.parent
    data = read_json(provenance)
    require(data.get('schema') == 'pr158.independent-evidence-download.v1'
        and data.get('status') == 'verified', 'complete isolated download did not verify')
    require(all(data.get(key) == case[key] for key in fetch.IDENTITY_FIELDS), 'download differs from frozen source case')
    require(data.get('no_retry') is True and data.get('archive_download_attempts') == 1,
        'download did not retain its single-attempt scope')
    require(data.get('archive_whole_sha256_verified') is True
        and data.get('all_regular_members_sha256') is True and data.get('member_index_complete') is True,
        'whole archive or complete member inventory was not verified')
    require(data.get('extraction_limits') == fetch.LIMITS, 'extraction admission limits differ')
    source_ref = reference(root, data.get('source_case'), 'source-case.json')
    require(source_ref == fetch.file_identity(source_case), 'download was admitted by different frozen source-case bytes')
    index_ref = reference(root, data.get('member_index'), 'archive-members.jsonl')
    require(Path(evidence).resolve() == root / 'unpacked' / 'demand-reuse-evidence', 'reader evidence root differs from verified extraction')
    require(data.get('unpacked_path') == str(root / 'unpacked'), 'download extraction path differs')
    actual_run = read_json(root / 'source-run.json')
    actual_artifact = read_json(root / 'source-artifact.json')
    for name in ('source-run.json', 'source-artifact.json'):
        require(fetch.file_identity(root / name)['sha256'] == data.get(name + '_sha256'), 'raw API metadata differs: ' + name)
    fetch.validate_metadata(case, actual_run, actual_artifact)
    count = expanded = 0
    names = set()
    # The independent source reader separately rehashes each extracted body.
    # Here the complete index is bounded and checked against download totals.
    with (root / 'archive-members.jsonl').open() as stream:
        for raw in stream:
            require(len(raw) <= 65536, 'archive member index row is unexpectedly large')
            row = json.loads(raw)
            name = row.get('path')
            require(isinstance(name, str) and name not in names, 'member index path is absent or duplicated')
            require(type(row.get('bytes')) is int and row['bytes'] >= 0
                and isinstance(row.get('sha256'), str) and re.fullmatch(r'[0-9a-f]{64}', row['sha256']) is not None,
                'member index byte identity is invalid')
            names.add(name); count += 1; expanded += row['bytes']
            require(count <= fetch.MAX_MEMBERS and expanded <= fetch.MAX_EXPANDED, 'member index exceeds admitted limits')
    directories = data.get('archive_directory_members')
    require(count > 0 and data.get('archive_regular_members') == count and data.get('expanded_bytes') == expanded
        and type(directories) is int and directories >= 0 and data.get('archive_members') == count + directories
        and count + directories <= fetch.MAX_MEMBERS, 'archive member counts or complete expanded bytes differ')
    disk = data.get('extraction_disk', {})
    require(all(type(disk.get(key)) is int and disk[key] >= 0 for key in ('total_bytes', 'used_bytes', 'free_bytes'))
        and disk['free_bytes'] >= expanded + fetch.FREE_MARGIN, 'full extraction capacity admission is absent')
    return case, {'provenance': fetch.file_identity(provenance), 'source_case': source_ref,
        'member_index': index_ref, 'archive_bytes': data['archive_bytes'], 'archive_sha256': data['archive_sha256'],
        'regular_members': count, 'directory_members': directories, 'expanded_bytes': expanded}


def join(args):
    global require
    output = Path(args.output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    require(not output.exists(), 'previous joint receipt cannot be overwritten')
    receipt = {'schema': 'pr158.independent-demand-reuse-dual-gate.v1', 'status': 'failed',
        'checked_utc': datetime.now(timezone.utc).isoformat(), 'findings': [], 'checks': 0,
        'step_outcomes': args.outcomes, 'receipts': {},
        'tool_sources': {name: fetch.file_identity(Path(__file__).with_name(name)) for name in
            ('fetch_demand_reuse_artifact.py', 'finish_demand_reuse_audit.py')},
        'scope': 'Agreement of two actual independent evidence readers; no product run, performance improvement or adoption is implied.'}
    original_require = require
    def counted(condition, message):
        receipt['checks'] += 1
        return original_require(condition, message)
    require = counted
    try:
        # Preserve both receipt identities even when one workflow step failed.
        readers = {}
        for name, path in (('source', args.source_receipt), ('metrics', args.metrics_receipt)):
            if Path(path).is_file():
                receipt['receipts'][name] = fetch.file_identity(path)
                readers[name] = read_json(path)
        require(set(args.outcomes) == set(STEP_NAMES)
            and all(value == 'success' for value in args.outcomes.values()),
            'one or more required workflow steps failed or were skipped')
        receipt['controls'] = controls_proof(args.controls)
        case, proof = download_proof(args.source_case, args.provenance, args.evidence)
        receipt.update(download=proof, study_head=case['head_sha'], run_id=case['run_id'])
        evidence = Path(args.evidence)
        manifest_path = evidence / 'manifest.json'
        protocol_path = evidence / 'common' / 'demand_protocol.json'
        manifest = read_json(manifest_path)
        protocol = read_json(protocol_path)
        manifest_sha = fetch.file_identity(manifest_path)['sha256']
        raw_sha = fetch.file_identity(protocol_path)['sha256']
        canonical_sha = hashlib.sha256(json.dumps(protocol, sort_keys=True, separators=(',', ':'), allow_nan=False).encode()).hexdigest()
        require(raw_sha == RAW_PROTOCOL and canonical_sha == CANONICAL_PROTOCOL, 'actual protocol is not the frozen demand protocol')
        receipt.update(manifest_sha256=manifest_sha, protocol_raw_sha256=raw_sha, protocol_canonical_sha256=canonical_sha)
        common = {'manifest_sha256': manifest_sha, 'protocol_raw_sha256': raw_sha,
            'protocol_canonical_sha256': canonical_sha, 'study_head': case['head_sha'], 'run_id': case['run_id']}
        for name, schema in READER_SCHEMAS.items():
            require(name in readers, name + ' receipt is absent')
            data = readers[name]
            require(data.get('schema') == schema and data.get('status') == 'verified'
                and type(data.get('checks')) is int and data['checks'] > 0 and data.get('findings') == [],
                name + ' did not actually verify its complete evidence scope')
            require(all(data.get(key) == value for key, value in common.items()), name + ' verified different input identities')
            if name == 'source':
                require(data.get('download', {}).get('provenance') == proof['provenance'], 'source reader used different download provenance')
            else:
                require(data.get('download_provenance_sha256') == proof['provenance']['sha256'], 'metric reader used different download provenance')
            receipt['receipts'][name].update(status=data['status'], checks=data['checks'])
        observed = readers['source'].get('observed_outcome')
        require(observed == readers['metrics'].get('observed_outcome')
            and observed in ('complete-AA-AB', 'AA-quality-inconclusive'), 'readers disagree or only partial evidence is available')
        require(manifest.get('schema') == 'pr158.lua-demand-ci.v1', 'actual manifest schema differs')
        if observed == 'complete-AA-AB':
            require(manifest.get('status') == 'complete' and manifest.get('demand_ab_started') is True,
                'complete audit outcome disagrees with actual study terminal state')
        else:
            require(manifest.get('status') == 'inconclusive' and manifest.get('demand_ab_started') is False
                and not (evidence / 'demand-ab').exists(), 'AA-quality rejection is not a complete AA-only outcome')
        receipt.update(status='verified', observed_outcome=observed, no_automatic_adoption=True)
    except Exception as error:
        receipt['findings'].append({'type': type(error).__name__, 'message': str(error)})
    finally:
        require = original_require
        output.write_text(json.dumps(receipt, sort_keys=True, indent=2, allow_nan=False) + '\n')
    print(json.dumps({key: receipt.get(key) for key in ('status', 'observed_outcome', 'checks', 'findings')}))
    return 0 if receipt['status'] == 'verified' else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('source-case', 'provenance', 'evidence', 'source-receipt', 'metrics-receipt', 'controls', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    for name in STEP_NAMES:
        parser.add_argument('--' + name + '-outcome', required=True)
    args = parser.parse_args()
    args.outcomes = {name: getattr(args, name + '_outcome') for name in STEP_NAMES}
    return join(args)


if __name__ == '__main__':
    sys.exit(main())

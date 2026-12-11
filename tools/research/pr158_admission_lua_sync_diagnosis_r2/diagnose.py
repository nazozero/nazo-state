#!/usr/bin/env python3
"""Read-only diagnosis of the original Admission R1 Lua Sync failed predicate.

This is a newly reconstructed revision after executor/store loss. It does not
import or run the old helper, product, compiler, benchmark, or original verifier.
The original failed execution and every raw byte remain unchanged.
"""
import argparse
import ast
from collections import Counter
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import re

SCHEMA = 'pr158-admission-lua-sync-readonly-diagnosis-r2'
SOURCE_HEAD = 'e6e3781c49d433de8d5238ec592ab940ea445cce'
SOURCE_PINS_SHA = 'e43bc9a09bb13cb7eff3ba757528415cdd66733625d3c5aedafb4939bd7b2406'
BINDING_SHA = '42e9588142353a1e377e7f73c17d3cdf79db2412e493e50ffc88e1f38fd2a1e8'
VERIFIER_SHA = 'cb84e5cb6758d19859fc2b7092291e72a16515ac510447a67c1ee5d4ba0ba2fe'
RUNNER_SHA = '35ee05a45ca8c8e7e9b97045d45380e20b06bce7b368120089ab5865f8029092'
DRIVER_SHA = '9ec8f36dd7d9a2afc2b126ee5a8bb0745189a5ec392c2033f5c82e7afbb93f66'
MESSAGE = 'Lua semantic, sample, time or persistence contract failed'
ARTIFACT = dict(repository='nazozero/nazo-state', run_id=48889534556,
                job_id=150352166565, artifact_id=16578199603,
                name='pr158-admission-default-r1-lua-sync-48889534556',
                zip_bytes=3749733,
                zip_sha256='ff6907633bc607f49d33cf239e7016b186f49b99cdf4a0daa776de88c02804b6',
                helper_head=SOURCE_HEAD)
HEADS = {'parent': 'd504efec7a429511fa7094a7eac15f0ec21d88a9',
         'admission': 'dff1b5af5e8619265f215ffd06c7012e63384b06'}
PHASES = ['prepare_ready', 'prepared', 'first_measured', 'ready', 'measured']
EXPRESSIONS = [
    "row['clients'] == clients", "row['effective_mode'] == effective",
    "row['smoke'] is False", "row['minimum_batches_met'] is True",
    "row['time_target_met'] is True", "row['p99_reportable'] is True",
    "row['final_state_verified'] is True", "row['reopen_verified'] is durable",
]


def need(value, message):
    if not value:
        raise ValueError(message)


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def ident(path):
    path = Path(path)
    return dict(bytes=path.stat().st_size, sha256=sha(path))


def reject_constant(value):
    raise ValueError('non-finite JSON constant: ' + value)


def read(path):
    return json.loads(Path(path).read_text(), parse_constant=reject_constant)


def jsonl(path):
    return [json.loads(line, parse_constant=reject_constant)
            for line in Path(path).read_text().splitlines()]


def save(path, value):
    with Path(path).open('x') as stream:
        json.dump(value, stream, sort_keys=True, indent=2, allow_nan=False)
        stream.write('\n')


def relative(name):
    p = PurePosixPath(name)
    need(isinstance(name, str) and name and not p.is_absolute()
         and p.as_posix() == name and '..' not in p.parts and '\\' not in name,
         'unsafe or noncanonical relative path: ' + str(name))
    return p


def verify_inventory(root):
    inventory = read(root / 'inventory.json')
    need(inventory['raw_quiescent'] is True, 'original archive was not quiescent')
    files = inventory['files']
    need(isinstance(files, dict) and files, 'missing original member inventory')
    actual = set()
    for path in root.rglob('*'):
        need(not path.is_symlink(), 'symlink in downloaded evidence')
        if path.is_file():
            actual.add(path.relative_to(root).as_posix())
        else:
            need(path.is_dir(), 'non-regular evidence member')
    need(actual == set(files) | {'inventory.json'}, 'downloaded member set differs')
    total = 0
    for name, expected in files.items():
        path = root.joinpath(*relative(name).parts)
        observed = ident(path)
        need(observed == {key: expected[key] for key in ('bytes', 'sha256')},
             'original inventory identity differs: ' + name)
        total += observed['bytes']
    return dict(members=len(files), bytes=total, inventory=ident(root / 'inventory.json'))


def verify_sources(kit):
    need(sha(kit / 'source-pins.json') == SOURCE_PINS_SHA, 'wrong R1 source pins')
    pins = read(kit / 'source-pins.json')
    need(len(pins) == 60, 'wrong original source inventory')
    for name, expected in pins.items():
        path = kit.joinpath(*relative(name).parts)
        need(path.is_file() and not path.is_symlink()
             and ident(path) == {key: expected[key] for key in ('bytes', 'sha256')},
             'frozen original source differs: ' + name)
    need(sha(kit / 'artifact-pins.json') == BINDING_SHA, 'wrong original product binding')
    need(sha(kit / 'verify_lua.py') == VERIFIER_SHA
         and sha(kit / 'lua/run.py') == RUNNER_SHA
         and sha(kit / 'builder/driver.rs') == DRIVER_SHA, 'wrong predicate/runner/driver')
    products = read(kit / 'products.json')
    need({key: row['source'] for key, row in products.items()} == HEADS, 'wrong product pair')
    source = (kit / 'verify_lua.py').read_text()
    tree = ast.parse(source, filename='original-verify_lua.py')
    calls = [node for node in ast.walk(tree) if isinstance(node, ast.Call)
             and isinstance(node.func, ast.Name) and node.func.id == 'require'
             and len(node.args) == 2 and isinstance(node.args[1], ast.Constant)
             and node.args[1].value == MESSAGE]
    need(len(calls) == 1 and isinstance(calls[0].args[0], ast.BoolOp)
         and isinstance(calls[0].args[0].op, ast.And), 'failed predicate shape differs')
    terms = calls[0].args[0].values
    need([ast.unparse(term) for term in terms] == EXPRESSIONS, 'failed predicate terms differ')
    for term in terms:
        need(all(isinstance(node, (ast.Compare, ast.Subscript, ast.Name, ast.Constant,
                                   ast.Load, ast.Eq, ast.Is)) for node in ast.walk(term)),
             'unexpected executable node in the original comparison')
    # No eval/exec and no module import: only the pinned AST above is inspected.
    return dict(files=len(pins), source_pins=ident(kit / 'source-pins.json'),
                artifact_binding=ident(kit / 'artifact-pins.json'),
                verifier=ident(kit / 'verify_lua.py'), predicate_line=calls[0].lineno,
                runner=ident(kit / 'lua/run.py'), driver=ident(kit / 'builder/driver.rs'),
                expressions=EXPRESSIONS)


def split_predicate(row):
    clients = 4 if row['case']['surface'] == 'tcp4' else 1
    durable = row['case']['mode'] != 'memory'
    effective = row['case']['mode'] + '-group' if durable and clients == 4 else row['case']['mode']
    fields = ['clients', 'effective_mode', 'smoke', 'minimum_batches_met',
              'time_target_met', 'p99_reportable', 'final_state_verified', 'reopen_verified']
    expected = [clients, effective, False, True, True, True, True, durable]
    passed = [row['clients'] == clients, row['effective_mode'] == effective,
              row['smoke'] is False, row['minimum_batches_met'] is True,
              row['time_target_met'] is True, row['p99_reportable'] is True,
              row['final_state_verified'] is True, row['reopen_verified'] is durable]
    return [dict(expression=expression, observed=row[field], expected=value, passed=ok)
            for expression, field, value, ok in zip(EXPRESSIONS, fields, expected, passed)]


def percentile(histogram, percent):
    count = sum(histogram.values())
    need(count > 0, 'empty raw histogram')
    rank = (count * percent + 99) // 100
    seen = 0
    for ns, n in sorted(histogram.items()):
        seen += n
        if seen >= rank:
            return ns / 1000
    raise AssertionError('unreachable histogram rank')


def close(left, right):
    return math.isclose(left, right, rel_tol=1e-9, abs_tol=1e-6)


def inspect_row(root, plan, row, index, logical_panel):
    case = row['case']
    need(case in plan['cases'] and case['mode'] == 'sync', 'unexpected case')
    need(row['role'] in ('p0', 'c0', 'p1') and type(row['block']) is int, 'invalid cell key')
    need(re.fullmatch(r'[A-Za-z0-9_-]+', case['id']) is not None, 'invalid case id')
    label = f'{row["block"]:04d}-{row["role"]}-{case["id"]}'
    expected_path = logical_panel / 'cells' / label
    need(row['evidence_directory'] == str(expected_path), 'unexpected original absolute evidence path')
    directory = root / 'raw/panel/cells' / label
    need(read(directory / 'result.json') == row, 'result.json differs from runs.jsonl')
    samples = row['samples']
    resources = read(directory / 'resources.json')
    need(read(directory / 'samples.json') == samples and resources == row['resources'],
         'sample/resource duplicate differs')
    clients = 4 if case['surface'] == 'tcp4' else 1
    need(len(samples) == clients, 'missing client samples')
    request = read(directory / 'request.json')
    declared = plan['case_budgets'][case['id']]
    limits = declared['limits']
    need(request['case'] == case and request['role'] == row['role']
         and request['block'] == row['block'] and request['limits'] == row['limits'] == limits,
         'original request or budget identity differs')
    protocol = jsonl(directory / 'protocol.jsonl')
    expected_protocol = [dict(client=i, value={'phase': phase})
                         for phase in PHASES for i in range(clients)]
    expected_protocol += [dict(client=i, value=s) for i, s in enumerate(samples)]
    exits = read(directory / 'driver-exits.json')
    terms = split_predicate(row)
    observations, pooled = [], Counter()
    params = plan['parameters']
    for i, sample in enumerate(samples):
        hpath = directory / 'hist' / str(i)
        histogram = Counter()
        for line in hpath.read_text().splitlines():
            ns, count = map(int, line.split())
            need(ns >= 0 and count > 0, 'invalid histogram bin')
            histogram[ns] += count
        pooled.update(histogram)
        reopen = read(directory / f'reopen-{i}.json')
        need((directory / f'reopen-{i}.log').is_file()
             and (directory / f'driver-{i}.log').is_file(), 'stderr/reopen evidence missing')
        b, seconds = sample['batches'], sample['seconds']
        observations.append(dict(
            client=i, raw_sample=sample, histogram=ident(hpath),
            histogram_batches=sum(histogram.values()), count_matches=sum(histogram.values()) == b,
            recomputed_p50_us=percentile(histogram, 50), recomputed_p99_us=percentile(histogram, 99),
            p50_matches=close(sample['p50_us'], percentile(histogram, 50)),
            p99_matches=close(sample['p99_us'], percentile(histogram, 99)),
            minimum_1000_by_count=b >= params['min_batches'],
            target_500ms_by_seconds=seconds >= params['ms'] / 1000,
            below_10000_diagnostic=b < 10000,
            minimum_flag_matches=sample['minimum_batches_met'] is (b >= params['min_batches']),
            target_flag_matches=sample['time_target_met'] is (seconds >= params['ms'] / 1000),
            batch_cap_flag_matches=sample['batch_cap_hit'] is (b >= limits['batch_cap_per_client']),
            hard_time_flag_matches=sample['hard_time_hit'] is (seconds >= params['max_ms'] / 1000),
            batch_cap=limits['batch_cap_per_client'], batch_cap_reached=b >= limits['batch_cap_per_client'],
            request_cap_bytes=params['max_request_mib'] * 1024 * 1024,
            request_headroom_bytes=params['max_request_mib'] * 1024 * 1024 - sample['request_bytes'],
            declared_request_bytes_per_batch=declared['prepared_request_bytes_per_batch'],
            actual_request_equals_declared_width=sample['request_bytes'] == b * declared['prepared_request_bytes_per_batch'],
            request_cap_hit_recorded=sample['request_cap_hit'],
            request_cap_note='Recorded Rust flag includes the next request. Headroom alone does not reconstruct a varying next request.',
            environment=request['knobs'][i], reopen_result=reopen,
            reopen_matches=reopen == {'reopen_verified': True}))
    recomputed_flags = dict(
        minimum_batches_met=all(s['minimum_batches_met'] for s in samples),
        time_target_met=all(s['time_target_met'] for s in samples),
        p99_reportable=not row['smoke'] and all(s['batches'] >= 1000 and s['minimum_batches_met'] for s in samples))
    failed = [term['expression'] for term in terms if not term['passed']]
    result = dict(sequence=index, block=row['block'], role=row['role'], case=case,
                  original_evidence_directory=row['evidence_directory'],
                  mapped_relative_directory='raw/panel/cells/' + label,
                  original_predicate_passed=not failed, terms=terms, failed_terms=failed,
                  reported_aggregate_flags={key: row[key] for key in recomputed_flags},
                  independently_recomputed_flags=recomputed_flags,
                  aggregate_flags_match=all(row[key] is value for key, value in recomputed_flags.items()),
                  raw_aggregate_seconds=row['seconds'], raw_warm_wall_ns=row['phase_wall_ns']['warm'],
                  raw_phase_wall_ns=row['phase_wall_ns'], raw_resources=resources,
                  pooled_histogram_batches=sum(pooled.values()), raw_aggregate_batches=row['batches'],
                  pooled_p99_us=percentile(pooled, 99), raw_aggregate_p99_us=row['p99_us'],
                  pooled_p99_matches=close(row['p99_us'], percentile(pooled, 99)),
                  wal_file_bytes=row['wal_file_bytes'], wal_budget_bytes=limits['wal_budget_bytes'],
                  wal_within_declared_cap=(type(row['wal_file_bytes']) is int
                                           and 0 <= row['wal_file_bytes'] <= limits['wal_budget_bytes']),
                  limits=limits, budget_declaration=declared, clients=observations,
                  protocol_matches=protocol == expected_protocol, driver_exits=exits,
                  exit_records_match=(len(exits) == clients
                      and [e['client'] for e in exits] == list(range(clients))
                      and all(e['waited'] is True and e['exit_code_before_cleanup'] == 0
                              and e['exit_code_after_wait'] == 0 and e['kill_requested'] is False for e in exits)),
                  raw_reopen_kind=row['reopen_kind'],
                  raw_function_definition_reopen_checked=row['function_definition_reopen_checked'])
    if failed:
        result['raw_protocol'] = protocol
        result['raw_commands'] = read(directory / 'commands.json')
        if case['surface'].startswith('tcp'):
            result['server_initial'] = read(directory / 'server-initial.json')
            result['server_reopen'] = read(directory / 'server-reopen.json')
    return result


def diagnose(args):
    archive, kit = args.archive_dir.resolve(), args.source_kit.resolve()
    expected_zip = dict(bytes=ARTIFACT['zip_bytes'], sha256=ARTIFACT['zip_sha256'])
    need(ident(args.artifact_zip) == expected_zip, 'original artifact ZIP identity differs')
    inventory_proof = verify_inventory(archive)
    sources = verify_sources(kit)
    execution = read(archive / 'execution.json')
    need(execution['schema'] == 'pr158-admission-default-measure-execution-r1'
         and execution['job'] == 'lua-sync' and execution['helper_head'] == SOURCE_HEAD
         and int(execution['ci']['run_id']) == ARTIFACT['run_id'],
         'wrong original execution identity')
    need(execution['complete'] is False
         and execution['failure'] == {'type': 'ValueError', 'message': MESSAGE},
         'original failed result differs; do not rewrite it')
    need(execution.get('preservation_failure') is None
         and execution['archive_policy'] == 'quiescent_raw_and_receipts', 'unproven original preservation')
    stage = execution['runner']
    need(stage['complete'] is True and stage['exit_code'] == 0 and stage['waited'] is True
         and stage['quiescent'] is True and stage['timed_out'] is False
         and stage['interruption'] is None and not stage['signals'], 'original runner did not complete cleanly')
    need(execution['source_pins']['sha256'] == SOURCE_PINS_SHA
         and execution['artifact_binding']['sha256'] == BINDING_SHA, 'execution inputs differ')
    need({name: product['source'] for name, product in execution['bound_products'].items()} == HEADS,
         'execution product source pair differs')
    plan = read(archive / 'plan.json')
    specification = read(kit / 'plan.json')['jobs']['lua-sync']
    need(plan['schema'] == 'pr158-admission-default-job-plan-r1' and plan['family'] == 'lua'
         and plan['job'] == 'lua-sync' and plan['cases'] == specification['cases']
         and plan['parameters'] == specification['parameters']
         and plan['case_budgets'] == read(kit / 'case-budgets.json')['lua-sync']
         and plan['order'] == read(kit / 'expected-orders.json')['lua-sync']
         and plan['roles'] == {'p0': 'parent', 'c0': 'admission', 'p1': 'parent'},
         'frozen original plan differs')
    need(plan['expected_cells'] == specification['expected_cells'] == 180, 'wrong cell count')
    command = plan['command']
    need(command.count('--output') == 1, 'ambiguous original panel path')
    logical_panel = PurePosixPath(command[command.index('--output') + 1])
    need(logical_panel.is_absolute() and '..' not in logical_panel.parts, 'invalid original panel root')
    panel = archive / 'raw/panel'
    metadata, rows = read(panel / 'metadata.json'), jsonl(panel / 'runs.jsonl')
    need(metadata['complete'] is True and len(rows) == 180
         and [[r['block'], r['role'], r['case']['id']] for r in rows] == plan['order'],
         'partial, reordered or stitched original panel')
    need(metadata['cases'] == plan['cases']
         and all(metadata['arguments'][key] == value for key, value in plan['parameters'].items())
         and metadata['arguments']['smoke'] is False and metadata['arguments']['case'] is None,
         'original runtime case/parameter contract differs')
    need(metadata['source_hashes'] == read(kit / 'builder-sources.json')
         and plan['measurement_sources'] == read(kit / 'measurement-sources.json')['lua']
         and metadata['measurement_adapter']['sources'] == plan['measurement_sources']
         and metadata['measurement_adapter']['schema'] == 'pr158-admission-default-lua-explicit-connection-runner-r1',
         'original measurement source identity differs')
    observations = [inspect_row(archive, plan, row, i, logical_panel) for i, row in enumerate(rows)]
    failed = [row for row in observations if not row['original_predicate_passed']]
    need(failed, 'combined predicate failure not reproduced by original rows; investigate before any conclusion')
    terms = Counter(term for row in failed for term in row['failed_terms'])
    # Recheck the original member bytes; writing is only to a new, separate output.
    need(verify_inventory(archive) == inventory_proof, 'raw evidence changed during diagnosis')
    need(verify_sources(kit) == sources, 'source bytes changed during diagnosis')
    return dict(schema=SCHEMA, diagnostic_complete=True, performance_accepted=False,
                original_gate_passed=False, original_failure=execution['failure'],
                original_execution_complete=False, original_runner=stage,
                artifact=ARTIFACT, artifact_zip_verified=expected_zip,
                source_proof=sources, inventory_proof=inventory_proof,
                raw_plan_identity=ident(archive / 'plan.json'), original_host=plan['host'],
                logical_panel_root=str(logical_panel), source_heads=HEADS,
                row_count=len(rows), failed_rows=len(failed), failed_terms=dict(terms),
                first_failed_sequence=failed[0]['sequence'],
                first_failed_cell={key: failed[0][key] for key in ('block', 'role', 'case')},
                observations=observations,
                scope=[
                    'Exact original eight-term predicate decomposed without importing or executing its module.',
                    'No metadata correction is applied to this Lua panel. The ordinary metadata defect is separate.',
                    'All 180 original rows are observed. No exclusion, retry stitching, new timing or changed budget.',
                    'This diagnoses the failed predicate; other original validator gates are not certified by this diagnostic.',
                    'Histograms, protocol, phases, exits and reopen records are checked or reported from raw inputs.',
                    'At least 1000 batches is the original reporting floor; below 10000 is a separate diagnostic.',
                    'P99 is whole-batch, not individual command latency. TCP4 first use is one concurrent cold wave.',
                    'Stage measured precedes full process exit; resources are not a post-destruction balance.',
                    'Normal ELF and library body verification remains the original archived import evidence; no new ELF scan.',
                    'No conclusion on product cause or performance acceptance follows from a green diagnostic job.'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--artifact-zip', required=True, type=Path)
    parser.add_argument('--archive-dir', required=True, type=Path)
    parser.add_argument('--source-kit', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    for original in (args.archive_dir.resolve(), args.source_kit.resolve()):
        need(output != original and not output.is_relative_to(original)
             and not original.is_relative_to(output), 'output overlaps original evidence or source')
    need(not output.exists(), 'diagnostic output already exists')
    output.mkdir(parents=True)
    receipt = dict(schema=SCHEMA + '-execution', diagnostic_complete=False,
                   original_gate_passed=False, performance_accepted=False, artifact=ARTIFACT,
                   helper=ident(__file__), product_or_compiler_executed=False)
    try:
        result = diagnose(args)
        save(output / 'diagnosis.json', result)
        failed = [row for row in result['observations'] if not row['original_predicate_passed']]
        report = [
            '# Admission R1 Lua Sync: original failure diagnosis',
            '',
            'Original CI remains failed. This is a read-only decomposition, not a new product run or acceptance.',
            '',
            f'Observed {result["row_count"]} rows; {result["failed_rows"]} fail the exact original eight-term predicate.',
            'Failed-term counts: ' + json.dumps(result['failed_terms'], sort_keys=True),
            '',
            '| Sequence | Block | Role | Case | Failed expressions |',
            '|---:|---:|---|---|---|',
        ]
        for row in failed:
            report.append('| ' + ' | '.join(map(str, [row['sequence'], row['block'], row['role'],
                          row['case']['id'], '; '.join(row['failed_terms'])])) + ' |')
        report += ['', '## Scope', ''] + ['- ' + line for line in result['scope']]
        (output / 'REPORT.md').write_text('\n'.join(report) + '\n')
        receipt.update(diagnostic_complete=True, rows=result['row_count'],
                       failed_rows=result['failed_rows'], failed_terms=result['failed_terms'],
                       diagnosis=ident(output / 'diagnosis.json'), report=ident(output / 'REPORT.md'))
        print('DIAGNOSIS_SUMMARY ' + json.dumps({key: result[key] for key in
              ('schema', 'diagnostic_complete', 'original_gate_passed', 'row_count', 'failed_rows',
               'failed_terms', 'first_failed_sequence', 'first_failed_cell')}, sort_keys=True), flush=True)
        for row in failed:
            print('FAILED_ROW ' + json.dumps(row, sort_keys=True, allow_nan=False), flush=True)
    except BaseException as error:
        receipt['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        save(output / 'receipt.json', receipt)


if __name__ == '__main__':
    main()

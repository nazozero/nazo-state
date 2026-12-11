"""Independent panel reconstruction and paired quality gates.

Only local numeric helpers are imported. Neither the experiment's runner nor
its analyzer is an input to any computation in this module.
"""
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import statistics

import metrics as m

HERE = Path(__file__).resolve().parent
RAW_PROTOCOL = 'b248c1a354380931abbd4c493304e2a1c096cbe5689443d630c066315f700719'
CANONICAL_PROTOCOL = '36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd'
ORIGIN_MANIFEST = '882b2168fb53caf93a1bccc842fcae7c1bf6e4f25ac8a257a5b467ede8884a9c'
ORIGIN_ARCHIVE = '97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365'


def canonical(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',', ':'), ensure_ascii=True).encode()).hexdigest()


def frozen(a):
    protocol = m.read_json(HERE / 'protocol.json')
    inputs = m.read_json(HERE / 'frozen-inputs.json')
    a.require(m.digest(HERE / 'protocol.json') == RAW_PROTOCOL == inputs['raw_protocol_sha256']
              and canonical(protocol) == CANONICAL_PROTOCOL == inputs['canonical_protocol_sha256'],
              'auditor compact frozen protocol differs')
    a.require(len(m.case_inventory()) == 54 and sum(1 for _ in m.schedule('AA')) == 1728,
              'independent case inventory is incomplete')
    for family, bounds in m.BOUNDS.items():
        a.require(protocol['families'][family]['primary_AA_gates'] == bounds, 'independent gate bounds differ from frozen protocol')
    return protocol, inputs


def topology(a, root, manifest):
    record = m.read_json(root / 'cpu-topology.json')
    a.require(record == manifest['cpu_topology'], 'retained topology differs from actual coordinator')
    allowed = manifest['affinity']
    a.require(isinstance(allowed, list) and all(type(x) is int and x >= 0 for x in allowed)
              and allowed == sorted(set(allowed)) and record['allowed_cpus'] == allowed,
              'allowed CPU inventory is not unique/canonical')
    groups = defaultdict(list)
    a.require(set(record['cpus']) == {str(cpu) for cpu in allowed}, 'topology CPU coverage differs')
    for cpu in allowed:
        item = record['cpus'][str(cpu)]
        ids = []
        for name in ('physical_package_id', 'core_id'):
            raw = item['files'][name]; text = raw['text'].encode('ascii')
            a.require(len(text) == raw['bytes'] and hashlib.sha256(text).hexdigest() == raw['sha256'], 'topology raw identifier differs')
            parsed = int(text)
            a.require(parsed >= 0 and item[name] == parsed, 'topology parsed identifier differs')
            ids.append(parsed)
        groups[tuple(ids)].append(cpu)
    ordered = [{'package_id': package, 'core_id': core, 'cpus': cpus} for (package, core), cpus in sorted(groups.items())]
    a.require(len(ordered) >= 2 and record['groups'] == ordered, 'insufficient or changed guest core groups')
    for role, cpus in (('server', [cpu for group in ordered[:-1] for cpu in group['cpus']]), ('driver', ordered[-1]['cpus'])):
        a.require(record[role + '_cpus'] == cpus and manifest[role + '_cpus'] == ','.join(map(str, cpus)),
                  'CPU roles split an observed guest core group')
    return m.digest(root / 'cpu-topology.json')


def bindings(a, root, manifest, protocol, inputs):
    """Numeric metadata binding; complete source/body proof remains separate."""
    a.require(manifest['protocol'] == protocol and manifest['no_retry'] is True
              and manifest['native_profile_overrides'] == {}, 'coordinator changed protocol/retry/profile')
    start = a.integer(manifest['started_ns'], 'new study start')
    deadline = a.integer(manifest['global_deadline_ns'], 'new study deadline', start)
    a.require(deadline - start == 16200 * m.NS, 'new study global budget changed')
    a.require(set(manifest['builds']) == {'parent', 'candidate'}, 'missing actual compiled arm')
    for role, identity in manifest['builds'].items():
        a.require(identity['commit'] == protocol[role + '_commit'] and identity['tree'] == protocol[role + '_tree'],
                  'compiled arm source differs')
        a.require(identity['common_driver_sources'] == inputs['common_driver_sources'], 'measured driver source is not original 7e98')
        a.require(set(identity['executables']) == {'driver', 'server'}, 'measured executable inventory differs')
        for item in identity['executables'].values():
            a.integer(item['bytes'], 'measured ELF bytes', 1)
            a.require(isinstance(item['sha256'], str) and len(item['sha256']) == 64, 'measured ELF fingerprint malformed')
    a.require(manifest['builds']['parent']['full_feature_verification'] == manifest['builds']['candidate']['full_feature_verification'],
              'arms use different feature/dependency profiles')
    gate = protocol['required_correctness_gate']
    receipts = {}
    for name, key in (('private-correctness-receipt.json', 'receipt_sha256'), ('private-independent-audit.json', 'audit_receipt_sha256')):
        receipts[key] = m.digest(root / name)
        a.require(receipts[key] == gate[key], 'private correctness receipt fingerprint differs')
    original = {'scope': 'original build host'}
    if 'artifact_reuse' in manifest:
        reused = manifest['artifact_reuse']; origin = reused['origin']
        a.require(reused['schema'] == 'pr158.lua-demand-artifact-reuse.v1' and origin['study_commit'] == inputs['study_head']
                  and origin['run_id'] == 48839008374 and origin['artifact_id'] == 16555642139
                  and origin['archive_sha256'] == ORIGIN_ARCHIVE, 'reuse origin changed')
        a.require(origin['manifest']['sha256'] == ORIGIN_MANIFEST, 'original compiled manifest changed')
        old = m.referenced(a, root, origin['manifest'], 'origin/manifest.json')
        a.require(old['status'] == 'partial' and old['demand_ab_started'] is False, 'original failure boundary changed')
        a.require('artifact_reuse' not in old, 'recursive reuse is not declared')
        for role in ('parent', 'candidate'):
            new, prior = manifest['builds'][role], old['builds'][role]
            a.require({k: v for k, v in new.items() if k != 'executables'} ==
                      {k: v for k, v in prior.items() if k != 'executables'}, 'reuse modified compiled provenance')
            for kind, item in new['executables'].items():
                a.require(all(item[k] == prior['executables'][kind][k] for k in ('bytes', 'sha256')), 'reuse modified measured ELF identity')
        actual_gate = m.referenced(a, root, origin['source_audit'], 'origin/source-audit.json')
        a.require(actual_gate['schema'] == 'pr158.independent-demand-compiled-input-gate.v1'
                  and actual_gate['status'] == 'verified-compiled-inputs' and actual_gate['findings'] == [], 'reuse compiled-input gate failed')
        compiled = m.referenced(a, root, origin['compiled_identities'], 'origin/compiled-identities.json')
        a.require(actual_gate['compiled_identities'] == {k: origin['compiled_identities'][k] for k in ('bytes', 'sha256')}
                  and set(compiled) == {'parent', 'candidate'}, 'reuse compiled identity sidecar differs')
        a.require(actual_gate['accepted_measurement_cells'] == 0 and actual_gate['candidate_AB_executed'] is False,
                  'old failed performance was reused')
        verified = a.integer(reused['verified_ns'], 'new-host reuse verification', start)
        names = {entry['name']: entry for entry in manifest['commands']}
        a.require(len(names) == len(manifest['commands']), 'coordinator retried a named command')
        actual = names['origin-compiled-gate']
        a.require(actual['exit_code'] == 0 and start <= actual['started_ns'] <= actual['finished_ns'] <= verified,
                  'new-host original-input audit does not precede reuse verification')
        smoke = m.read_json(root / 'demand-smoke/metadata.json')
        a.require(smoke['comparison'] == 'SMOKE' and smoke['scope'] == 'contract-only-no-adoption'
                  and verified <= smoke['started_ns'], 'new-host verification does not precede contract smoke')
        original = {'scope': 'old clocks retained only as provenance; not added to new metrics',
                    'manifest_sha256': origin['manifest']['sha256'], 'source_audit_sha256': origin['source_audit']['sha256'],
                    'compiled_identities_sha256': origin['compiled_identities']['sha256'], 'verified_ns': verified,
                    'smoke_excluded_from_all_metrics': True}
    return {'start_ns': start, 'deadline_ns': deadline, 'private_receipts': receipts,
            'topology_sha256': topology(a, root, manifest), 'reuse': original}


def command(a, folder, reference, report, row, identity, cpus, reopening=False):
    path = folder / reference['path']
    value = m.read_json(path.with_name('command.json'))
    a.require(type(value['exit_code']) is int and value['exit_code'] == 0 and 'error' not in value
              and not value.get('timed_out', False), 'actual driver process failed/timed out')
    start, end = (a.integer(value[key], key) for key in ('started_ns', 'finished_ns'))
    a.require(row['cell_lifecycle']['start_ns'] <= start <= report['lifecycle']['start_ns']
              <= report['lifecycle']['end_ns'] <= end <= row['cell_lifecycle']['end_ns'], 'driver process work escapes cell')
    argv = value['command']
    a.require(argv[:3] == ['taskset', '-c', cpus] and argv[3] == identity['executables']['driver']['path'],
              'actual driver CPU role/executable differs')
    a.require((len(argv) - 4) % 2 == 0, 'actual driver flags malformed')
    flags = {}
    for key, item in zip(argv[4::2], argv[5::2]):
        a.require(key not in flags, 'duplicate driver option'); flags[key] = item
    wanted = {'--path': row['path'], '--mode': row['mode'], '--workload': 'demand_reopen' if reopening else row['workload']}
    if reopening:
        wanted.update({'--demand-reopen-case': row['workload'], '--demand-expected-counter': str(report['terminal']['counter'])})
    else:
        wanted.update({'--seconds': '5', '--min-samples': '10000', '--warmup-samples': '32', '--shards': '4', '--label': row['role']})
        data = Path(flags['--data-root'])
        a.require(data.name == f"cell-{row['cell']:04d}" and data.parent.name == 'data-' + row['comparison'].lower(), 'driver reused another cell store')
    if row['path'] == 'tcp':
        server = row['reopen']['server'] if reopening else row['server']
        wanted.update({'--pid': str(server['pid']), '--addr': '127.0.0.1:' + str(server['port'])})
    a.require(all(flags.get(key) == item for key, item in wanted.items())
              and set(flags) == set(wanted) | (set() if reopening else {'--data-root'}), 'driver command differs from frozen request')
    for name in ('driver.stdout', 'driver.stderr'):
        raw = path.with_name(name); entry = value[name]
        a.require(raw.stat().st_size == entry['bytes'] and m.digest(raw) == entry['sha256'], 'actual command log differs')
    a.require(all(value['driver.stdout'][key] == reference[key] for key in ('bytes', 'sha256')), 'command/report body binding differs')


def ratio_summary(values):
    available = [value for value in values if value is not None]
    complete = len(available) == len(values) and bool(values)
    return {'count': len(values), 'computable': len(available),
            'median': statistics.median(available) if complete else None,
            'min': min(available) if available else None, 'max': max(available) if available else None}


def pairs(case, observed, comparison):
    """Use every declared pair, preserving undefined zero-denominator ratios."""
    repetitions = 1 if case['family'] == 'steady' else 4
    expected = [(block, rep) for block in range(6) for rep in range(repetitions)]
    records, complete = [], True
    columns = set()
    for block, rep in expected:
        parent = observed.get((block, rep, 'parent')); peer = observed.get((block, rep, 'peer'))
        if parent is None or peer is None:
            complete = False
        else:
            columns.update(parent[1]); columns.update(peer[1])
        records.append((block, rep, parent, peer))
    output = {'case': case, 'comparison': comparison, 'complete': complete, 'expected_pairs': len(expected),
              'pairs': [], 'metrics': {}, 'aa_passed': None}
    for block, rep, parent, peer in records:
        output['pairs'].append({'block': block, 'rep': rep, 'pair_index': block * repetitions + rep,
            'parent_cell': parent[0]['cell'] if parent else None, 'peer_cell': peer[0]['cell'] if peer else None,
            'first_role': ('parent' if parent[0]['order'] == 0 else 'peer') if parent and peer else None})
    for name in sorted(columns | set(m.BOUNDS[case['family']])):
        left, right, ratios = [], [], []
        for _, _, parent, peer in records:
            x = parent[1].get(name) if parent else None; y = peer[1].get(name) if peer else None
            left.append(x); right.append(y)
            ratios.append(None if x is None or y is None or x == 0 else y / x)
        result = {'parent': left, 'peer': right, 'ratios': ratios, **ratio_summary(ratios),
                  'block_medians': [ratio_summary(ratios[block * repetitions:(block + 1) * repetitions])['median'] for block in range(6)]}
        strata = {}
        for first in ('parent', 'peer'):
            selected = [value for value, pair in zip(ratios, output['pairs']) if pair['first_role'] == first]
            strata[first + '_first'] = ratio_summary(selected)
        result['order_strata'] = strata
        bound = m.BOUNDS[case['family']].get(name)
        if bound is not None and comparison == 'AA' and complete:
            values = [result, *strata.values()]
            sizes = [len(expected), len(expected) // 2, len(expected) // 2]
            result['aa_passed'] = all(item['count'] == size and item['median'] is not None
                                      and 1 - bound <= item['median'] <= 1 + bound for item, size in zip(values, sizes))
            result['aa_bound'] = bound
        else:
            result['aa_passed'] = None
        output['metrics'][name] = result
    if complete and comparison == 'AA':
        output['aa_passed'] = all(output['metrics'][name]['aa_passed'] is True for name in m.BOUNDS[case['family']])
    return output


def read_panel(a, root, comparison, protocol, manifest, envelope, sink):
    a.require(comparison in ('AA', 'AB'), 'SMOKE/original-prefix is not a performance panel')
    folder = root / ('demand-' + comparison.lower())
    meta = m.read_json(folder / 'metadata.json')
    a.require(meta['schema'] == 'pr158.lua-demand-panel.v1' and meta['protocol'] == protocol
              and meta['comparison'] == comparison, 'top-level panel identity differs')
    start = a.integer(meta['started_ns'], 'panel start', envelope['start_ns'])
    a.require(start < envelope['deadline_ns'] == meta['global_deadline_ns'], 'panel time/budget differs')
    a.require(set(meta['identities']) == {'parent', 'peer'}, 'panel role inventory differs')
    for role, identity in meta['identities'].items():
        arm = 'parent' if role == 'parent' or comparison == 'AA' else 'candidate'
        a.require(identity == manifest['builds'][arm], 'panel role not bound to actual compiled input')
    expected = list(m.schedule(comparison))
    a.require(m.read_json(folder / 'plan.json') == expected, 'prospective plan/order changed')
    if 'artifact_reuse' in manifest:
        smoke = m.read_json(root / 'demand-smoke/complete.json')
        a.require(smoke['status'] == 'complete' and smoke['cells'] == 108 and smoke['no_retry'] is True
                  and smoke['scope'] == 'contract-only-no-adoption', 'new study lacks its separate complete contract smoke')
        names = {item['name']: item for item in manifest['commands']}
        gate = names['demand-smoke-analysis']
        a.require(gate['exit_code'] == 0 and smoke['finished_ns'] <= gate['started_ns'] <= gate['finished_ns'] <= start,
                  'contract smoke did not precede performance; smoke is excluded regardless')
    errors, count, accepted, complete_driver_reports = [], 0, 0, 0
    groups = defaultdict(dict)
    previous_end, previous_ledger = start, None
    body_chain = hashlib.sha256()
    source = folder / 'runs.jsonl'
    if (folder / 'partial.json').exists(): errors.append('original partial marker exists; panel is not resumable')
    if source.exists():
        with source.open('rb') as stream:
            for index, line in enumerate(iter(lambda: stream.readline(m.LIMIT + 1), b'')):
                count += 1
                if index >= 1728 or len(line) > m.LIMIT:
                    errors.append('unexpected extra/oversized row; remaining original file retained'); break
                try:
                    row = m.decode(line)
                    a.require(all(row[key] == value for key, value in expected[index].items()), 'row identity/order differs')
                    for key in ('cell', 'block', 'rep', 'pair_index', 'order'): a.integer(row[key], 'planned ' + key)
                    a.require(row['cell_lifecycle']['start_ns'] >= previous_end
                              and row['cell_lifecycle']['end_ns'] <= envelope['deadline_ns'], 'rows overlap or escape global budget')
                    report = m.referenced(a, folder, row['driver_report'], f'cell-{index:04d}/driver.stdout')
                    if report.get('status') == 'ok': complete_driver_reports += 1
                    identity = meta['identities'][row['role']]
                    command(a, folder, row['driver_report'], report, row, identity,
                            manifest['server_cpus'] if row['path'] == 'embedded' else manifest['driver_cpus'])
                    reopened = None
                    if row['reopen'] is not None:
                        ref = row['reopen']['driver_report']
                        reopened = m.referenced(a, folder, ref, f'cell-{index:04d}/reopen-driver/driver.stdout')
                        command(a, folder, ref, reopened, row, identity, manifest['driver_cpus'], True)
                    value = m.cell(a, row, report, protocol, reopened)
                    m.continuity(a, previous_ledger, row['cell_lifecycle'])
                    previous_end, previous_ledger = row['cell_lifecycle']['end_ns'], row['cell_lifecycle']
                    for item in value['metrics'].values():
                        a.require(type(item) in (int, float) and math.isfinite(item), 'nonfinite/nonnumeric derived metric')
                    key = tuple(row[field] for field in m.FIELDS)
                    group_key = row['block'], row['rep'], row['role']
                    a.require(group_key not in groups[key], 'duplicate paired observation')
                    groups[key][group_key] = (expected[index], value['metrics'])
                    body_chain.update(json.dumps({'cell': index, 'driver': row['driver_report'],
                        'reopen': row['reopen']['driver_report'] if row['reopen'] else None}, sort_keys=True).encode() + b'\n')
                    sink.cell(comparison, expected[index], value)
                    accepted += 1
                    del report, reopened, value
                except (OSError, ValueError, KeyError, TypeError, OverflowError, AttributeError, IndexError, RecursionError) as error:
                    errors.append(f'cell {index}: {type(error).__name__}: {error}')
                    sink.error(comparison, index, str(error))
    if count != 1728: errors.append(f'expected 1728 rows; observed {count}')
    finished = None
    try:
        marker = m.read_json(folder / 'complete.json')
        a.require(marker['status'] == 'complete' and marker['cells'] == 1728 and marker['no_retry'] is True, 'completion marker differs')
        finished = a.integer(marker['finished_ns'], 'panel completion', previous_end)
        a.require(finished <= envelope['deadline_ns'], 'panel completed after global budget')
    except (OSError, ValueError, KeyError, TypeError) as error:
        errors.append('completion: ' + str(error))
    summaries = []
    for case in m.case_inventory():
        result = pairs(case, groups[tuple(case[key] for key in m.FIELDS)], comparison)
        sink.case(result); summaries.append({key: result[key] for key in ('case', 'complete', 'expected_pairs', 'aa_passed')})
    valid = not errors and accepted == 1728 and all(item['complete'] for item in summaries)
    return {'comparison': comparison, 'numerically_complete': valid, 'errors': errors,
            'observed_rows': count, 'accepted_cells': accepted, 'complete_driver_reports': complete_driver_reports,
            'started_ns': start, 'finished_ns': finished, 'cases': summaries,
            'all_AA_gates_passed': all(item['aa_passed'] is True for item in summaries) if valid and comparison == 'AA' else None,
            'runs_sha256': m.digest(source) if source.exists() else None, 'accepted_body_bindings_sha256': body_chain.hexdigest(),
            'smoke_and_old_prefix_excluded': True,
            'executables': {role: {kind: {key: item[key] for key in ('bytes', 'sha256')} for kind, item in identity['executables'].items()}
                            for role, identity in meta['identities'].items()}}

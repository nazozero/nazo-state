"""Only identity/subset/path adapters around the original streaming readers.

validate_result, CPU/lifecycle/reopen checks, metrics, paired ratios and every
AA threshold are imported unchanged from the fixed original D analyzer.
"""
import json
from pathlib import Path
import common as c
import qualification
from lua_demand_analyze import *


def audit_smoke(folder, p):
    """Re-read all actual contract reports with full unchanged sample floors."""
    folder = Path(folder)
    meta = read_json(folder / 'metadata.json')
    require(meta['schema'] == c.PANEL_SCHEMA and meta['protocol'] == p
            and meta['comparison'] == 'SMOKE' and meta['scope'] == 'contract-only-no-adoption',
            'contract smoke identity/scope differs')
    envelope = qualification.execution_envelope(folder, meta, p)
    expected = c.schedule(p, 'SMOKE')
    require(len(expected) == 24, 'contract smoke inventory differs')
    errors, observations = [], []
    started = integer(meta['started_ns'], 'contract smoke start', envelope['started_ns'])
    require(started < envelope['deadline_ns'], 'contract smoke started after global budget')
    if read_json(folder / 'plan.json') != expected:
        errors.append('contract smoke plan/order differs')
    if (folder / 'partial.json').exists():
        errors.append('partial contract smoke cannot be accepted or resumed')
    previous_end, previous_ledger = started, None
    source = folder / 'runs.jsonl'
    if source.exists():
        with source.open() as stream:
            for index, line in enumerate(stream):
                cell_id = expected[index]['cell'] if index < len(expected) else index
                try:
                    row = loads(line)
                    require(index < len(expected) and all(row[key] == value for key, value in expected[index].items()),
                            'contract smoke row identity/order differs')
                    for key in ('cell', 'block', 'rep', 'pair_index', 'order'):
                        integer(row[key], 'contract planned ' + key)
                    require(row['cell_lifecycle']['start_ns'] >= previous_end
                            and row['cell_lifecycle']['end_ns'] <= envelope['deadline_ns'],
                            'contract smoke cell overlaps or escapes global budget')
                    report, path = referenced_report(folder, row['driver_report'], f'cell-{cell_id:04d}/driver.stdout')
                    reopened = None
                    if row['reopen'] is not None:
                        reopened, reopened_path = referenced_report(folder, row['reopen']['driver_report'],
                                                                     f'cell-{cell_id:04d}/reopen-driver/driver.stdout')
                        command_receipt(reopened_path, row['reopen']['driver_report'], reopened, row,
                                        meta['identities'][row['role']], True, envelope['driver_cpus'])
                    command_receipt(path, row['driver_report'], report, row, meta['identities'][row['role']],
                                    cpus=envelope['server_cpus'] if row['path'] == 'embedded' else envelope['driver_cpus'])
                    if row['path'] == 'tcp':
                        server_command(row['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                        if row['reopen'] is not None:
                            server_command(row['reopen']['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                            require(row['server']['command'][-2] == row['reopen']['server']['command'][-2],
                                    'contract smoke reopen changed its storage directory')
                    value = validate_result(row, report, p, reopened)
                    ledger_continuity(previous_ledger, row['cell_lifecycle'])
                    previous_ledger = row['cell_lifecycle']
                    previous_end = row['cell_lifecycle']['end_ns']
                    observations.append({'cell': cell_id, 'valid': True})
                    # No metrics, ratios or quality gates are exported from this
                    # contract pass. Full raw observations remain in their files.
                    del value, report, reopened
                except (OSError, ValueError, KeyError, TypeError, OverflowError, StopIteration) as error:
                    errors.append(f'contract cell {cell_id}: {error}')
                    observations.append({'cell': cell_id, 'valid': False, 'error': repr(error)})
    if len(observations) != len(expected):
        errors.append(f'expected {len(expected)} contract rows, observed {len(observations)}')
    try:
        complete = read_json(folder / 'complete.json')
        require(complete['status'] == 'complete' and complete['cells'] == len(expected)
                and complete['no_retry'] is True and complete['scope'] == 'contract-only-no-adoption',
                'contract smoke completion receipt differs')
        finished = integer(complete['finished_ns'], 'contract smoke finish', previous_end)
        require(finished <= envelope['deadline_ns'], 'contract smoke exceeded global budget')
    except (OSError, ValueError, KeyError, TypeError) as error:
        finished = None
        errors.append('contract completion: ' + repr(error))
    return {'schema': 'pr158-typed-demand-r4-smoke-analysis-v1', 'valid': not errors,
            'comparison': 'SMOKE', 'scope': 'contract-only-no-adoption', 'no_adoption': True,
            'cells': len(observations), 'expected_cells': len(expected), 'errors': errors,
            'started_ns': started, 'finished_ns': finished, 'observations': observations,
            'runs_sha256': file_digest(source) if source.is_file() else None,
            'protocol_canonical_sha256': PROTOCOL_SHA256,
            'binary_sha256': {role: {kind: item['sha256'] for kind, item in identity['executables'].items()}
                              for role, identity in meta['identities'].items()},
            'global_deadline_ns': envelope['deadline_ns'],
            'source_qualification_sha256': envelope['source_qualification_sha256'],
            'cpu_topology_sha256': envelope['cpu_topology_sha256'],
            'source_scope': 'stock R2 receipt v2 and actual same-runtime optimized cache exacts'}


def _audit_panel(folder, p, derived_output=None):
    folder = Path(folder)
    meta = read_json(folder / 'metadata.json')
    require(meta['schema'] == c.PANEL_SCHEMA and meta['protocol'] == p
            and meta['comparison'] in ('AA', 'AB'), 'panel protocol differs')
    envelope = qualification.execution_envelope(folder, meta, p)
    expected = c.schedule(p, meta['comparison'])
    errors = []
    started = integer(meta['started_ns'], 'panel start', envelope['started_ns'])
    require(started < envelope['deadline_ns'], 'panel started after global budget')
    if read_json(folder / 'plan.json') != expected:
        errors.append('frozen plan/order differs')
    if (folder / 'partial.json').exists():
        errors.append('partial receipt retained; panel cannot be accepted or resumed')
    rows, values, observations = [], [], []
    previous_end = started
    previous_ledger = None
    source = folder / 'runs.jsonl'
    if source.exists():
        with source.open() as stream:
            for index, line in enumerate(stream):
                cell_id = expected[index]['cell'] if index < len(expected) else index
                try:
                    row = loads(line)
                    require(index < len(expected) and all(row[key] == value for key, value in expected[index].items()),
                            'chronological row identity/order differs')
                    for key in ('cell', 'block', 'rep', 'pair_index', 'order'):
                        integer(row[key], 'planned ' + key)
                    require(row['cell_lifecycle']['start_ns'] >= previous_end,
                            'cells overlap or run out of chronological order')
                    require(row['cell_lifecycle']['end_ns'] <= envelope['deadline_ns'], 'cell exceeded global budget')
                    report, path = referenced_report(folder, row['driver_report'], f'cell-{cell_id:04d}/driver.stdout')
                    reopened = None
                    if row['reopen'] is not None:
                        reopened, reopened_path = referenced_report(folder, row['reopen']['driver_report'],
                                                                     f'cell-{cell_id:04d}/reopen-driver/driver.stdout')
                        command_receipt(reopened_path, row['reopen']['driver_report'], reopened, row,
                                        meta['identities'][row['role']], True, envelope['driver_cpus'])
                    command_receipt(path, row['driver_report'], report, row, meta['identities'][row['role']],
                                    cpus=envelope['server_cpus'] if row['path'] == 'embedded' else envelope['driver_cpus'])
                    if row['path'] == 'tcp':
                        server_command(row['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                        if row['reopen'] is not None:
                            server_command(row['reopen']['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                            require(row['server']['command'][-2] == row['reopen']['server']['command'][-2],
                                    'TCP reopen used another native storage directory')
                    value = validate_result(row, report, p, reopened)
                    ledger_continuity(previous_ledger, row['cell_lifecycle'])
                    previous_ledger = row['cell_lifecycle']
                    previous_end = row['cell_lifecycle']['end_ns']
                    if value['pulse'] is not None:
                        if derived_output is not None:
                            derived_output.write(json.dumps({'cell': cell_id, 'comparison': meta['comparison'],
                                'windows': value['pulse']['windows']}, separators=(',', ':')) + '\n')
                        for window in value['pulse']['windows']:
                            for scope in ('schedule', 'service'):
                                del window[scope]['histogram_ns']
                    rows.append({key: row[key] for key in PLAN_FIELDS})
                    values.append({'metrics': value['metrics']})
                    observations.append({**expected[index], 'valid': True, **value})
                    # Only this one report/raw arrival table is resident. The
                    # pairing and observation arrays contain scalar summaries.
                    del report, reopened
                except (OSError, ValueError, KeyError, TypeError, OverflowError, StopIteration) as error:
                    errors.append(f'cell {cell_id}: {error}')
                    if index < len(expected):
                        rows.append(expected[index]); values.append(None)
                    observations.append({'cell': cell_id, 'valid': False, 'error': repr(error)})
    if len(observations) != len(expected):
        errors.append(f'expected {len(expected)} rows, observed {len(observations)}')
    try:
        complete = read_json(folder / 'complete.json')
        require(complete['status'] == 'complete' and complete['cells'] == len(expected)
                and complete['no_retry'] is True, 'panel completion receipt differs')
        finished = integer(complete['finished_ns'], 'panel finish', previous_end)
        require(finished <= envelope['deadline_ns'], 'panel completion exceeded global budget')
    except (OSError, ValueError, KeyError, TypeError) as error:
        finished = None
        errors.append('completion receipt: ' + repr(error))
    summaries = paired(rows, values, p, meta['comparison'], inventory=c.inventory(p))
    failures = [item['case'] for item in summaries if item['aa_passed'] is False]
    valid = not errors and all(item['complete'] for item in summaries)
    return {'schema': 'pr158-typed-demand-r4-analysis-v1', 'directory': str(folder), 'comparison': meta['comparison'],
            'valid': valid, 'errors': errors, 'expected_rows': len(expected), 'observed_rows': len(observations),
            'started_ns': started, 'finished_ns': finished, 'global_deadline_ns': envelope['deadline_ns'],
            'source_qualification_sha256': envelope['source_qualification_sha256'],
            'cpu_topology_sha256': envelope['cpu_topology_sha256'],
            'source_scope': 'stock R2 receipt v2 and actual same-runtime optimized cache exacts',
            'binary_sha256': {role: {name: item['sha256'] for name, item in identity['executables'].items()}
                              for role, identity in meta['identities'].items()},
            'cases': summaries, 'observations': observations,
            'aa_gate': {'ab_allowed': valid and not failures, 'failed_cases': failures,
                        'policy': 'All selected 12 cases/all six blocks before any AB; overall and both execution-order strata medians must pass unchanged bounds; original same-ELF pairs; no retries.'}
                       if meta['comparison'] == 'AA' else None,
            'methods': {'quantile': 'nearest rank ceil(N*p/100); all exact integer-ns frequencies retained or reconstructible from raw arrivals',
                        'pair_summary': 'all 6/24 within-pair ratios, six block medians, median/min/max; no IID assumption or bootstrap',
                        'cpu': 'Cold and activation complete-child family; steady measured unique PID CPU; alternate ledgers never added',
                        'tail': 'No cold P99; overlap and Lua event samples below 10000 descriptive only',
                        'binary_scope': 'Actual build/oracle identity receipts checked; this measurement auditor does not claim to rehash ELF bodies',
                        'decision_scope': 'No automatic Pareto adoption claim; fixed offered rate is not a throughput improvement'}}


def compare(root, comparisons, audit_name):
    require(comparisons in (['AA'], ['AA','AB']), 'D12 audit requires AA, or AA then AB in one invocation')
    require(audit_name in ('aa-analysis','aa-pre-ab-reaudit','comparison'), 'unknown D12 audit receipt')
    root, p = Path(root), c.protocol()
    smoke = audit_smoke(root/'demand-smoke', p)
    require(smoke['valid'] and smoke['cells'] == 24, 'D12 full-contract smoke is incomplete')
    panels = []
    for phase in comparisons:
        with (root/(audit_name+'-derived-'+phase.lower()+'-pulse-windows.jsonl')).open('x') as derived:
            panels.append(_audit_panel(root/c.panel_name(phase), p, derived))
    valid = all(panel['valid'] for panel in panels)
    if valid:
        require(smoke['finished_ns'] <= panels[0]['started_ns'], 'AA began before all smoke contracts finished')
        require(all(panel['source_qualification_sha256'] == smoke['source_qualification_sha256']
                    and panel['global_deadline_ns'] == smoke['global_deadline_ns']
                    and panel['cpu_topology_sha256'] == smoke['cpu_topology_sha256'] for panel in panels),
                'D12 phases do not share one experiment/source/topology')
        if len(panels) == 2:
            require(panels[0]['aa_gate']['ab_allowed'] is True, 'AB exists despite failed AA')
            require(panels[0]['finished_ns'] <= panels[1]['started_ns'], 'AB began before all AA finished')
            require(panels[0]['binary_sha256']['parent'] == panels[1]['binary_sha256']['parent'],
                    'parent ELF changed between AA and AB')
    return dict(schema='pr158-typed-demand-r4-comparison-v1', valid=valid,
        aa_gate=panels[0]['aa_gate'], panel_order=comparisons, panels=panels,
        smoke=smoke, performance_accepted=False, scope='D12 descriptive screen; not the original 54-case acceptance')

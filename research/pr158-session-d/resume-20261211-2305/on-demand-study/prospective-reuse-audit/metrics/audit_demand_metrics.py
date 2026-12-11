#!/usr/bin/env python3
"""Reconstruct frozen demand metrics without importing producer analysis code."""
import argparse
import csv
from datetime import datetime, timezone
import json
from pathlib import Path
import subprocess
import traceback

import metrics as m
import panel

IDENTITY = ('comparison', 'cell', *m.FIELDS, 'block', 'rep', 'pair_index', 'order', 'role')
STATS = ('count', 'sum_ns', 'min_ns', 'max_ns', 'p50_ns', 'p99_ns')
CELL_METRICS = (
    'first_use_cost_ns', 'first_request_ns', 'business_first_request_ns', 'constructor_to_first_ack_ns',
    'throughput_ops_s', 'measure_p99_ns', 'measure_actual_acks', 'measure_unique_cpu_ns_per_ack',
    'measure_driver_cpu_ns_per_ack', 'measure_target_cpu_ns_per_ack', 'driver_lifecycle_wall_ns',
    'driver_lifecycle_unique_cpu_ns', 'complete_cell_wall_ns', 'complete_cell_children_cpu_ns',
    'complete_cell_parent_cpu_ns', 'complete_cell_all_cpu_ns', 'all_phase_public_acks', 'all_phase_business_lua_acks',
    'pulse_actual_workload_acks', 'pulse_unique_cpu_ns_per_workload_ack', 'complete_cell_children_cpu_ns_per_workload_ack',
    'pulse_first_event_ns', 'pulse_hot_event_ns', 'pulse_first_spill', 'pulse_hot_start_late_ns',
    'pulse_schedule_to_last_ack_ns', 'pulse_drain_after_last_schedule_ns', 'server_whole_wall_ns',
    'reopen_driver_lifecycle_wall_ns', 'reopen_driver_lifecycle_unique_cpu_ns', 'reopen_server_whole_wall_ns')
MEMORY = tuple(stage + '.' + owner + '.' + field for stage in ('memory_before', 'memory_after')
               for owner in ('driver', 'server') for field in ('rss_kib', 'pss_kib', 'threads'))


class Sink:
    def __init__(self, root):
        self.root = Path(root); self.files = []; self.writers = {}
        layouts = {
            'cells': (*IDENTITY, 'terminal_counter', *CELL_METRICS),
            'phases': (*IDENTITY, 'phase', 'start_ns', 'end_ns', 'wall_ns', 'driver_cpu_ns', 'server_cpu_ns',
                       'unique_cpu_ns', 'commands', 'business_lua_commands', 'retained_samples_bytes', *STATS, *MEMORY),
            'kinds': (*IDENTITY, 'phase', 'kind', *STATS),
            'windows': (*IDENTITY, 'window', 'latency', *STATS, 'late_sends', 'sends_at_or_after_window_end', 'acks_at_or_after_window_end'),
            'overlaps': (*IDENTITY, 'event', 'interval', *STATS),
            'paired_primary': ('comparison', *m.FIELDS, 'metric', 'block', 'rep', 'pair_index', 'parent_cell', 'peer_cell',
                               'first_role', 'parent', 'peer', 'ratio'),
            'errors': ('comparison', 'cell', 'error'),
        }
        for name, fields in layouts.items():
            stream = (self.root / (name + '.csv')).open('w', newline=''); self.files.append(stream)
            writer = csv.DictWriter(stream, fieldnames=fields, extrasaction='raise'); writer.writeheader()
            self.writers[name] = writer
        self.cases = (self.root / 'cases.jsonl').open('w'); self.files.append(self.cases)

    def cell(self, comparison, planned, value):
        common = {key: planned[key] for key in IDENTITY}; common['comparison'] = comparison
        self.writers['cells'].writerow({**common, 'terminal_counter': value['terminal_counter'],
            **{key: value['metrics'].get(key) for key in CELL_METRICS}})
        for stage in value['phases']:
            row = {key: item for key, item in stage.items() if key not in ('kind_summaries', 'memory_before', 'memory_after')}
            for observation in ('memory_before', 'memory_after'):
                row.update(m.memory_values(observation, stage[observation]))
            self.writers['phases'].writerow({**common, **row})
            for kind, summary in stage['kind_summaries'].items():
                self.writers['kinds'].writerow({**common, 'phase': stage['phase'], 'kind': kind, **summary})
        for name in ('windows', 'overlaps'):
            for item in value[name]: self.writers[name].writerow({**common, **item})

    def case(self, value):
        self.cases.write(json.dumps(value, separators=(',', ':'), allow_nan=False) + '\n')
        for name in m.BOUNDS[value['case']['family']]:
            metric = value['metrics'][name]
            for index, pair in enumerate(value['pairs']):
                self.writers['paired_primary'].writerow({'comparison': value['comparison'], **value['case'], 'metric': name,
                    **pair, 'parent': metric['parent'][index], 'peer': metric['peer'][index], 'ratio': metric['ratios'][index]})

    def error(self, comparison, cell, error):
        self.writers['errors'].writerow({'comparison': comparison, 'cell': cell, 'error': error})

    def close(self):
        for stream in self.files: stream.close()


def outcome(a, panels, manifest):
    """Incomplete prefixes never become a fabricated full-panel AA rejection."""
    aa = panels.get('AA'); ab = panels.get('AB')
    if aa is None or not aa.get('numerically_complete'):
        a.require(ab is None and manifest.get('demand_ab_started') is not True, 'AB attempted before complete valid AA')
        return 'incomplete-AA'
    if aa['all_AA_gates_passed'] is not True:
        a.require(ab is None and manifest.get('demand_ab_started') is False, 'AB attempted despite an independent AA quality failure')
        return 'verified-AA-quality-inconclusive' if manifest['status'] == 'inconclusive' else 'incomplete-after-AA-quality-failure'
    if ab is None or not ab.get('numerically_complete'):
        return 'incomplete-after-valid-AA'
    a.require(aa['finished_ns'] <= ab['started_ns'], 'AB overlaps or precedes complete AA')
    a.require(aa['executables']['parent'] == ab['executables']['parent'], 'measured parent ELF changed between panels')
    a.require(manifest['status'] == 'complete' and manifest['demand_ab_started'] is True, 'complete AA/AB disagrees with coordinator outcome')
    return 'verified-complete-AA-AB'


def provenance_binding(a, path):
    downloaded = m.read_json(path)
    a.require(downloaded['schema'] == 'pr158.independent-evidence-download.v1'
              and downloaded['status'] == 'verified' and type(downloaded['run_id']) is int
              and downloaded['run_id'] == 48854468538
              and downloaded['head_sha'] == '2738c1de0b52c206a9b7ccc928464f9f62fbaa47',
              'actual new download provenance is not the frozen reuse study')
    for field in ('artifact_id', 'archive_bytes'):
        a.integer(downloaded[field], 'actual new ' + field, 1)
    fingerprint = downloaded['archive_sha256']
    a.require(isinstance(fingerprint, str) and len(fingerprint) == 64
              and all(letter in '0123456789abcdef' for letter in fingerprint), 'actual new ZIP fingerprint malformed')
    return {'download_provenance_sha256': m.digest(path), 'run_id': downloaded['run_id'],
            'study_head': downloaded['head_sha'], 'actual_new_archive': {key: downloaded[key]
                for key in ('artifact_id', 'archive_bytes', 'archive_sha256')}}


def run(evidence, output, repository, provenance=None):
    evidence, output = Path(evidence).resolve(), Path(output).resolve()
    if output.exists(): raise m.Invalid('audit output already exists; previous evidence cannot be overwritten')
    output.mkdir(parents=True)
    audit = m.Audit(); sink = Sink(output)
    receipt = {'schema': 'pr158.independent-demand-metrics-audit.v1', 'status': 'incomplete', 'findings': [],
        'started_utc': datetime.now(timezone.utc).isoformat(), 'no_product_execution': True,
        'protocol_raw_sha256': panel.RAW_PROTOCOL, 'protocol_canonical_sha256': panel.CANONICAL_PROTOCOL,
        'panels': {}, 'methods': {
            'independence': 'standard library and this auditor modules only; no producer analyzer/runner/fixtures imported',
            'quality': 'all raw pairs and overall plus both execution-order medians against the original bounds; six block medians retained',
            'quantile': 'nearest rank ceil(N*p); P99 only at >=10000 samples, never cold events',
            'pulse': 'one synchronous GET lane; fixed index windows preserve send/ACK lateness and window spill',
            'cpu': 'process-clock phases and outer waited-child family are alternate ledgers; controller separately disclosed',
            'memory': 'whole process snapshots include disclosed sample buffers; no cache-only subtraction, GC or trim',
            'scope': 'only top-level AA/AB; old failed prefix and all contract-only SMOKE excluded',
            'source': 'numeric/input binding only; separate independent source/body audit is also required for acceptance',
            'no_automatic_adoption': True},
        'auditor_files': {path.name: {'bytes': path.stat().st_size, 'sha256': m.digest(path)} for path in
            (Path(__file__).resolve(), panel.HERE / 'metrics.py', panel.HERE / 'panel.py', panel.HERE / 'protocol.json', panel.HERE / 'frozen-inputs.json')}}
    try:
        protocol, inputs = panel.frozen(audit)
        try:
            audit.require(provenance is not None, 'actual new download provenance is required for acceptance')
            receipt.update(provenance_binding(audit, provenance))
        except Exception as error:
            receipt['findings'].append({'scope': 'download-provenance', 'type': type(error).__name__, 'message': str(error)})
        manifest_path = evidence / 'manifest.json'; manifest = m.read_json(manifest_path)
        receipt.update(manifest_sha256=m.digest(manifest_path), measured_driver_origin=inputs['study_head'],
                       coordinator_status=manifest['status'], candidate_AB_executed=manifest.get('demand_ab_started'))
        envelope = None
        try:
            envelope = panel.bindings(audit, evidence, manifest, protocol, inputs)
            receipt['metadata_bindings'] = envelope
        except Exception as error:
            receipt['findings'].append({'scope': 'metadata', 'type': type(error).__name__, 'message': str(error)})
            # Keep numerical diagnostics alive. The failed binding prevents an
            # acceptance result even if every raw arithmetic check later passes.
            envelope = {'start_ns': manifest.get('started_ns', 0), 'deadline_ns': manifest.get('global_deadline_ns', 0)}
        for comparison in ('AA', 'AB'):
            folder = evidence / ('demand-' + comparison.lower())
            if not folder.exists(): continue
            try:
                receipt['panels'][comparison] = panel.read_panel(audit, evidence, comparison, protocol, manifest, envelope, sink)
            except Exception as error:
                receipt['panels'][comparison] = {'comparison': comparison, 'numerically_complete': False,
                    'error': {'type': type(error).__name__, 'message': str(error)}}
                (output / (comparison.lower() + '-audit-error.txt')).write_text(traceback.format_exc())
        result = outcome(audit, receipt['panels'], manifest)
        receipt['observed_outcome'] = {'verified-complete-AA-AB': 'complete-AA-AB',
                                       'verified-AA-quality-inconclusive': 'AA-quality-inconclusive'}.get(result, result)
        if not receipt['findings'] and result.startswith('verified-'):
            receipt['status'] = 'verified'
        elif receipt['findings']:
            receipt['status'] = 'invalid-metadata-or-evidence'
    except Exception as error:
        receipt['findings'].append({'scope': 'audit', 'type': type(error).__name__, 'message': str(error)})
        (output / 'audit-error.txt').write_text(traceback.format_exc())
    finally:
        sink.close()
        try:
            commit = subprocess.check_output(['git', '-C', str(repository), 'rev-parse', 'HEAD'], text=True).strip()
            tree = subprocess.check_output(['git', '-C', str(repository), 'rev-parse', 'HEAD^{tree}'], text=True).strip()
            receipt['auditor_repository'] = {'commit': commit, 'tree': tree}
        except Exception as error:
            receipt['findings'].append({'scope': 'auditor-source', 'type': type(error).__name__, 'message': str(error)})
            receipt['status'] = 'invalid-auditor-source'
        receipt.update(checks=audit.checks, finished_utc=datetime.now(timezone.utc).isoformat())
        receipt['outputs'] = {str(path.relative_to(output)): {'bytes': path.stat().st_size, 'sha256': m.digest(path)}
                              for path in sorted(output.iterdir()) if path.is_file()}
        (output / 'receipt.json').write_text(json.dumps(receipt, indent=2, allow_nan=False) + '\n')
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('evidence', 'repository', 'output'): parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--provenance', type=Path, required=True)
    args = parser.parse_args(); receipt = run(args.evidence, args.output, args.repository, args.provenance)
    print(json.dumps({key: receipt.get(key) for key in ('status', 'observed_outcome', 'checks', 'findings')}))
    # A partial result is still an unsuccessful audit, with all diagnostics kept.
    return 0 if receipt['status'] == 'verified' else 1


if __name__ == '__main__':
    raise SystemExit(main())

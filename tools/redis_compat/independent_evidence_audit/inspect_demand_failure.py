#!/usr/bin/env python3
"""Read a frozen failed study; hash the whole ZIP and every member, extract diagnostics only."""
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import zipfile

import fetch_artifact

CASE = {
    'run_id': 48839008374, 'artifact_id': 16555642139,
    'artifact_name': 'native-lua-demand-full-lifecycle',
    'head_sha': '7e98d1d499cf23cafb4a4dce5ac444403b744f27',
    'head_branch': 'research/pr158-session-d-demand-study-20261211',
    'archive_bytes': 545493354,
    'archive_sha256': '97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365',
}
MAX_MEMBERS = 30000
MAX_EXPANDED_BYTES = 12 * 1024**3
MAX_SELECTED_FILE = 32 * 1024**2
MAX_SELECTED_TOTAL = 128 * 1024**2
ROOT = 'demand-performance-evidence'


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return {'bytes': Path(path).stat().st_size, 'sha256': h.hexdigest()}


def write(path, value):
    Path(path).write_text(json.dumps(value, sort_keys=True, indent=2) + '\n')


def validate_metadata(case, run, artifact):
    if not (run.get('id') == case['run_id'] and run.get('head_sha') == case['head_sha']
            and run.get('head_branch') == case['head_branch'] and run.get('status') == 'completed'
            and run.get('conclusion') == 'failure'
            and run.get('repository', {}).get('full_name') == fetch_artifact.REPOSITORY):
        raise ValueError('source run must be the exact frozen completed failure')
    if not (artifact.get('id') == case['artifact_id'] and artifact.get('name') == case['artifact_name']
            and artifact.get('size_in_bytes') == case['archive_bytes'] and artifact.get('expired') is False
            and artifact.get('digest') == 'sha256:' + case['archive_sha256']
            and artifact.get('workflow_run', {}).get('id') == case['run_id']
            and artifact.get('workflow_run', {}).get('head_sha') == case['head_sha']):
        raise ValueError('artifact metadata differs from the frozen failed-run ZIP')


def validate_members(members):
    if len(members) > MAX_MEMBERS or sum(m.file_size for m in members) > MAX_EXPANDED_BYTES:
        raise ValueError('archive exceeds declared 30000 member / 12 GiB streaming bound')
    seen = set()
    for member in members:
        name = member.filename
        path = PurePosixPath(name)
        mode = member.external_attr >> 16
        if (not name or path.is_absolute() or '..' in path.parts or '\\' in name
                or '\x00' in name or str(path) != name.rstrip('/') or name in seen
                or stat.S_ISLNK(mode) or stat.S_IFMT(mode) not in (0, stat.S_IFREG, stat.S_IFDIR)
                or member.flag_bits & 1):
            raise ValueError('nonregular, duplicate, encrypted or escaping archive member')
        seen.add(name)


def choose(members, failed_cell=None):
    """Select original evidence, never source archives or executable bodies."""
    names = {m.filename for m in members if not m.is_dir()}
    cells = sorted({int(match[1]) for name in names
        if (match := re.fullmatch(ROOT + r'/demand-aa/cell-(\d{4,})/command\.json', name))})
    chosen_cells = set(cells[:1])
    if isinstance(failed_cell, int) and not isinstance(failed_cell, bool) and failed_cell >= 0:
        chosen_cells.add(failed_cell)
    fixed = {
        'manifest.json', 'parent/identity.json', 'candidate/identity.json',
        'private-correctness-receipt.json', 'private-independent-audit.json',
        'common/demand_protocol.json', 'evidence-sha256.jsonl',
        'demand-aa-panel.stdout', 'demand-aa-panel.stderr',
        'demand-aa-partial-audit.stdout', 'demand-aa-partial-audit.stderr',
        'demand-aa-analysis.json',
        *('demand-aa/' + name for name in ('runs.jsonl', 'partial.json', 'metadata.json', 'plan.json', 'complete.json')),
    }
    selected = {ROOT + '/' + name for name in fixed} & names
    selected.update(name for name in names if name.startswith('demand-preflight/')
        and name.endswith(('.log', '.stdout', '.stderr')))
    for cell in chosen_cells:
        prefix = ROOT + f'/demand-aa/cell-{cell:04d}/'
        selected.update(name for name in names if name.startswith(prefix)
            and (name.endswith(('command.json', 'driver.stdout', 'driver.stderr', 'server.json',
                               'server.stdout', 'server.stderr', 'ready.stdout', 'readiness.stdout'))))
    return selected, sorted(chosen_cells)


def summarize(destination, receipt):
    """Describe the actual prefix without translating failure into acceptance."""
    base = destination / ROOT
    result = {'source_conclusion': 'failure', 'full_source_audit_performed': False,
        'product_executed_by_inspector': False, 'metrics_acceptance_claimed': False}
    for name in ('manifest.json', 'demand-aa/partial.json'):
        path = base / name
        if not path.is_file():
            continue
        data = json.loads(path.read_text())
        keys = ('schema', 'status', 'error', 'traceback', 'failed_cell', 'no_retry',
            'demand_ab_started', 'panel_order', 'started_ns', 'finished_ns')
        result[name] = {key: data[key] for key in keys if key in data}
        if name == 'manifest.json':
            result['build_roles_recorded'] = sorted(data.get('builds', {}))
            result['command_results'] = [{key: item.get(key) for key in
                ('name', 'exit_code', 'started_ns', 'finished_ns', 'error', 'timed_out')}
                for item in data.get('commands', [])]
    rows = base / 'demand-aa/runs.jsonl'
    statuses = {}
    count = 0
    first = last = None
    if rows.is_file():
        with rows.open() as stream:
            for line in stream:
                if not line.strip():
                    continue
                row = json.loads(line)
                count += 1
                statuses[row.get('status', '<absent>')] = statuses.get(row.get('status', '<absent>'), 0) + 1
                compact = {key: row[key] for key in ('cell', 'status', 'family', 'block', 'rep',
                    'path', 'mode', 'workload', 'role', 'error', 'timed_out', 'driver_report') if key in row}
                first = compact if first is None else first
                last = compact
    result.update(observed_rows=count, observed_statuses=statuses, first_row=first, last_row=last)
    result['extraction_status'] = receipt['status']
    return result


def extract_evidence(archive, destination):
    destination = Path(destination)
    destination.mkdir(parents=True, exist_ok=False)
    out = destination.parent
    record = {'schema': 'pr158.demand-failure-selective-inspection.v1', 'status': 'incomplete',
        'source_conclusion': 'failure', 'source_head': CASE['head_sha'], 'started_utc': datetime.now(timezone.utc).isoformat(),
        'limits': {'members': MAX_MEMBERS, 'expanded_bytes': MAX_EXPANDED_BYTES,
            'selected_file_bytes': MAX_SELECTED_FILE, 'selected_total_bytes': MAX_SELECTED_TOTAL},
        'tool_sources': {p.name: digest(p) for p in (Path(__file__), Path(fetch_artifact.__file__))},
        'findings': [], 'selected_files': [], 'hash_scope': 'Full ZIP and every uncompressed regular member; selected evidence only is written.'}
    try:
        with zipfile.ZipFile(archive) as source:
            members = source.infolist()
            validate_members(members)
            record.update(archive_members=len(members), expanded_bytes=sum(m.file_size for m in members))
            byname = {m.filename: m for m in members}
            failed_cell = None
            partial = byname.get(ROOT + '/demand-aa/partial.json')
            if partial is not None:
                if partial.file_size > MAX_SELECTED_FILE:
                    record['findings'].append('partial.json exceeds selected file limit')
                else:
                    try:
                        failed_cell = json.loads(source.read(partial)).get('failed_cell')
                    except (ValueError, AttributeError) as error:
                        record['findings'].append('partial.json cannot identify failed cell: ' + type(error).__name__)
            selected, cells = choose(members, failed_cell)
            record.update(selected_cells=cells, selected_names=sorted(selected))
            if ROOT + '/manifest.json' not in selected:
                record['findings'].append('original manifest.json is absent')
            selected_total = sum(byname[name].file_size for name in selected)
            record['selected_declared_bytes'] = selected_total
            if selected_total > MAX_SELECTED_TOTAL:
                record['findings'].append('selected evidence exceeds 128 MiB total; extraction is incomplete')
            if shutil.disk_usage(out).free < min(selected_total, MAX_SELECTED_TOTAL) + 64 * 1024**2:
                raise ValueError('insufficient free disk for bounded selected diagnostics and index')
            written_total = 0
            index = out / 'archive-members.jsonl'
            with index.open('w') as journal:
                for member in members:
                    item = {'path': member.filename, 'bytes': member.file_size,
                        'compressed_bytes': member.compress_size, 'crc32': f'{member.CRC:08x}',
                        'directory': member.is_dir(), 'selected': member.filename in selected}
                    if member.is_dir():
                        journal.write(json.dumps(item, sort_keys=True) + '\n')
                        continue
                    destination_file = None
                    if item['selected']:
                        if member.file_size > MAX_SELECTED_FILE or written_total + member.file_size > MAX_SELECTED_TOTAL:
                            record['findings'].append('selected file not fully extracted due to declared bound: ' + member.filename)
                        else:
                            destination_file = destination / member.filename
                            destination_file.parent.mkdir(parents=True, exist_ok=True)
                    h, actual, saved = hashlib.sha256(), 0, None
                    try:
                        saved = destination_file.open('wb') if destination_file is not None else None
                        with source.open(member) as stream:
                            for block in iter(lambda: stream.read(1024 * 1024), b''):
                                actual += len(block)
                                if actual > member.file_size:
                                    raise ValueError('actual member bytes exceed declared size')
                                h.update(block)
                                if saved is not None:
                                    saved.write(block)
                        if actual != member.file_size:
                            raise ValueError('actual member bytes differ from declared size')
                        item.update(sha256=h.hexdigest(), fully_hashed=True, extracted=saved is not None)
                        if saved is not None:
                            written_total += actual
                            record['selected_files'].append({key: item[key] for key in ('path', 'bytes', 'sha256')})
                    except Exception as error:
                        item.update(fully_hashed=False, error=type(error).__name__ + ': ' + str(error))
                        record['findings'].append('member could not be fully read: ' + member.filename)
                    finally:
                        if saved is not None:
                            saved.close()
                    journal.write(json.dumps(item, sort_keys=True) + '\n')
                    journal.flush()
            record['member_index'] = digest(index)
            record['selected_written_bytes'] = written_total
        record['status'] = 'inspected' if not record['findings'] else 'incomplete'
        try:
            write(out / 'failure-summary.json', summarize(destination, record))
        except Exception as error:
            record['findings'].append('summary parse failed; original selected bytes retained: ' + type(error).__name__)
            record['status'] = 'incomplete'
    except Exception as error:
        record['findings'].append(str(error))
        raise
    finally:
        record['finished_utc'] = datetime.now(timezone.utc).isoformat()
        write(out / 'inspection-receipt.json', record)
    if record['findings']:
        raise ValueError('selective failure inspection incomplete; inspect retained receipt and original bytes')
    return {'archive_members': record['archive_members'], 'expanded_bytes': record['expanded_bytes'],
        'source_conclusion': 'failure', 'inspection_receipt': digest(out / 'inspection-receipt.json'),
        'member_index': record['member_index'], 'selected_written_bytes': record['selected_written_bytes']}


if __name__ == '__main__':
    fetch_artifact.CASES = {'demand-failure': CASE}
    fetch_artifact.validate_metadata = validate_metadata
    fetch_artifact.extract_evidence = extract_evidence
    raise SystemExit(fetch_artifact.main())

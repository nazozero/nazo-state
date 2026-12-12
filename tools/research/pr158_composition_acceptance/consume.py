#!/usr/bin/env python3
"""One authenticated artifact transfer, exact ZIP digest, selected original paths."""
import argparse
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import zipfile

from common import (FIRST_PRODUCER, LEGACY_PRODUCER, artifact_metadata, canonical, config,
                    fixed_git_inputs, framework, inputs, owner_signals, read, require, review_gate,
                    save, sha, source_gate)
from legacy import legacy_records
from study import command_owner, plans


def prepare(review_path, output):
    output.mkdir(parents=True, exist_ok=False)
    state = {'status': 'HOLD_BEFORE_INPUTS', 'stage': 'source-and-review', 'performance_accepted': False}
    save(output / 'status.json', state)
    try:
        source_gate(config())
        review_gate(read(review_path))
        state.update(status='HOLD_BEFORE_ARCHIVE_CONSUMPTION', review_sha256=sha(review_path),
                     consumer_inputs_sha256=canonical(inputs()))
        save(output / 'prepared.json', state)
    except BaseException as error:
        state.update(status='HOLD_INPUT_FAILURE', error=repr(error)[:1000])
        raise
    finally:
        save(output / 'status.json', state)


def inventory(archive):
    result = {}
    require(len(archive.infolist()) <= 50000, 'archive entry inventory is oversized')
    for item in archive.infolist():
        name = item.filename.rstrip('/')
        path = PurePosixPath(name)
        require(name and not path.is_absolute() and '..' not in path.parts and str(path) == name
                and '\\' not in name and '\x00' not in name and name not in result,
                'archive contains an escaped, aliased, or duplicate path')
        mode = stat.S_IFMT(item.external_attr >> 16)
        require(mode in (0, stat.S_IFREG, stat.S_IFDIR) and not item.flag_bits & 1,
                'archive contains a link, special file, or encrypted entry')
        result[name] = item
    for name, item in result.items():
        for parent in PurePosixPath(name).parents:
            if str(parent) in result:
                require(result[str(parent)].is_dir(), 'archive file aliases another parent directory')
    return {name: item for name, item in result.items() if not item.is_dir()}


def extract(archive, index, names, root, maximum_bytes):
    names = sorted(set(names))
    require(all(name in index for name in names), 'required original path is absent from archive')
    total = sum(index[name].file_size for name in names)
    require(total <= maximum_bytes and shutil.disk_usage(root).free >= total + 512 * 1024**2,
            'owned extraction space is insufficient; no subset fallback')
    selected = []
    for name in names:
        item = index[name]
        destination = root / name
        require(destination.resolve() == destination and not destination.exists(), 'extraction would alias or overwrite')
        destination.parent.mkdir(parents=True, exist_ok=True)
        with archive.open(item) as source, destination.open('xb') as target:
            shutil.copyfileobj(source, target, 1024 * 1024)
        require(destination.stat().st_size == item.file_size, 'extracted byte count differs')
        selected.append({'path': name, 'bytes': item.file_size})
    return selected


def completed_command(path):
    meta = read(path.with_suffix('.json'))
    require(meta['exit'] == 0 and meta['quiescent'] is True and meta['timeout'] is False
            and not meta['adopted_group_children_reaped'], 'archive command is not cleanly joined')
    return meta


def record_header(path):
    """Bounded identity diagnostics only; never old raw output or timing cells."""
    def small(value, depth=5):
        if depth <= 0:
            return '<nested value>'
        if isinstance(value, str):
            return value[:400]
        if isinstance(value, list):
            return [small(item, depth - 1) for item in value[:64]]
        if isinstance(value, dict):
            return {str(key)[:120]: small(item, depth - 1) for key, item in list(value.items())[:32]}
        return value
    try:
        value = read(path)
        if not isinstance(value, dict):
            return {'json_type': type(value).__name__}
        fields = ('schema', 'complete', 'extra_inputs_complete', 'source', 'source_contract', 'sources',
                  'profile', 'producer', 'infra_head', 'infra_tree', 'comparison', 'segment', 'github',
                  'compiler_elf', 'rustc', 'cargo', 'cargo_config', 'driver_source_sha256',
                  'core_features', 'server_features', 'harness', 'source_sha256', 'binary', 'command', 'cases')
        result = {'top_keys': list(value)[:48], **{key: small(value[key]) for key in fields if key in value}}
        if 'controller_inputs' in value:
            result['controller_inputs_sha256'] = canonical(value['controller_inputs'])
        if 'binaries' in value:
            result['binaries'] = {}
            for name, binary in list(value['binaries'].items())[:8]:
                entry = {key: small(binary.get(key)) for key in
                         ('retained_path', 'source_path', 'sha256', 'bytes', 'linked_rlibs', 'signal_runtime_dependency')}
                argv = binary.get('actual_command')
                if argv is not None:
                    try:
                        entry['codegen'] = framework.codegen_options(argv)
                    except (RuntimeError, ValueError, TypeError) as error:
                        entry['codegen_error'] = str(error)[:400]
                    entry['cfg'] = [argv[i + 1] for i, item in enumerate(argv[:-1]) if item == '--cfg']
                    entry['source_output'] = argv[-3:]
                result['binaries'][name] = entry
        if 'linked_rlibs' in value:
            result['linked_rlibs'] = {name: {key: row.get(key) for key in ('source_path', 'sha256', 'bytes')}
                                      for name, row in list(value['linked_rlibs'].items())[:8]}
        import json
        if len(json.dumps(result)) > 16384:
            return {key: result[key] for key in ('top_keys', 'schema', 'source', 'profile', 'producer',
                    'infra_head', 'infra_tree', 'comparison', 'compiler_elf') if key in result} | {'diagnostic_truncated': True}
        return result
    except (ValueError, KeyError, TypeError, AttributeError) as error:
        return {'diagnostic_error': repr(error)[:600]}


def consume_one(owner, label, pin, payload, api_path, review, source, git_identity, checkpoint=None):
    api = artifact_metadata(api_path, pin)
    payload.mkdir(parents=True, exist_ok=False)
    (payload / 'artifact-api.json').write_bytes(api_path.read_bytes())
    require(shutil.disk_usage(owner.work).free >= api['size_in_bytes'] + 512 * 1024**2,
            'insufficient space before the one permitted archive transfer')
    # gh owns authentication and its redirect handling. No URL/token is printed
    # or included in the result. Its raw stdout stays outside the result root.
    archive_path = owner.command('archive-' + label,
        ['gh', 'api', '--hostname', 'github.com',
         'repos/nazozero/nazo-state/actions/artifacts/' + str(pin['artifact_id']) + '/zip'], timeout=600)
    command = completed_command(archive_path)
    actual = command['stdout']  # The inherited command owner streamed SHA256 over this exact file.
    require(actual['sha256'] == pin['archive_sha256'] and actual['bytes'] == api['size_in_bytes'],
            'actual complete ZIP bytes differ from the preregistered artifact')
    transport = {'schema': 'pr158-composition-archive-consumption-v1', 'complete': False,
        'archive_verified': True, 'artifact_id': pin['artifact_id'], 'run_id': pin['run_id'],
        'archive_sha256': actual['sha256'], 'archive_bytes': actual['bytes'], 'download_count': 1,
        'download_quiescent': command['quiescent'], 'api_sha256': sha(payload / 'artifact-api.json'),
        'consumer_inputs_sha256': canonical(inputs()), 'zip_republished': False}
    save(payload / 'transport.json', transport)
    records = {}
    headers = {}
    def observed(stage):
        if checkpoint is not None:
            checkpoint({'stage': stage, 'transport': transport, 'observed_records': records,
                        'observed_headers': headers})
    observed('archive-bytes-verified')
    with zipfile.ZipFile(archive_path) as archive:
        index = inventory(archive)
        require('artifact-api.json' not in index and 'transport.json' not in index,
                'archive overlaps its external transport receipt')
        if label in ('main', 'api'):
            metadata = ['plan.json', 'builds/baseline/manifest.json']
            if label == 'main':
                metadata.append('recovery-oracle.json')
            require(all(index[name].file_size <= 16 * 1024**2 for name in metadata if name in index),
                    'legacy small record is oversized')
            selected = extract(archive, index, metadata, payload, 48 * 1024**2)
            records = {name: {'path': ref['path'], 'bytes': (payload / ref['path']).stat().st_size,
                             'sha256': sha(payload / ref['path']), 'expected_sha256': ref['sha256']}
                       for name, ref in review['legacy'][label].items()
                       if name in ('manifest', 'plan', 'recovery') and ref is not None}
            observed('legacy-members-extracted-before-reader')
            headers = {name: record_header(payload / row['path']) for name, row in records.items()}
            observed('legacy-identity-headers-before-reader')
            manifest, _, recovery, records, _ = legacy_records(payload, label, review, source,
                                                               git_identity=git_identity, archive_only=True)
            kinds = ('server', 'native-driver', 'wire-driver') if label == 'main' else ('server', 'commands-driver')
            binaries = [manifest['binaries'][name]['retained_path'] for name in kinds]
            if recovery is not None:
                binaries.append(recovery['binary']['retained_path'])
            selected += extract(archive, index, binaries, payload, 2 * 1024**3)
        else:
            # The single current payload already contains its complete retained
            # link closure. It has no old baseline or old timing cells to select.
            selected = extract(archive, index, index.keys(), payload, 16 * 1024**3)
            for name in ('receipt.json', 'plan.json', 'builds/candidate/manifest.json'):
                if (payload / name).is_file():
                    records[name] = {'path': name, 'bytes': (payload / name).stat().st_size,
                                     'sha256': sha(payload / name),
                                     'expected_sha256': pin.get('receipt_sha256') if name == 'receipt.json' else None}
            headers = {name: record_header(payload / row['path']) for name, row in records.items()}
            observed('current-members-extracted-before-reader')
    transport.update(complete=True, extracted=selected)
    save(payload / 'transport.json', transport)
    # The inherited command owner has already proved the downloader's quiescence.
    archive_path.unlink()
    return {'transport': transport, 'observed_records': records, 'observed_headers': headers,
            'zip_removed_after_join': True}


def consume(args):
    output, work, payload_root = args.output.resolve(), args.work.resolve(), args.payload_root.resolve()
    state = {'status': 'HOLD_ARCHIVE_QUALIFICATION', 'stage': 'prepared-identity',
             'performance_accepted': False, 'artifacts': {}, 'timing_windows': 0}
    try:
        require(output.is_dir(), 'create the bounded failure record before fetching')
        prepared = read(output / 'prepared.json')
        initial = inputs()
        require(prepared['review_sha256'] == sha(args.review)
                and prepared['consumer_inputs_sha256'] == canonical(initial), 'prepared consumer/review changed')
        source_gate(config())
        review = read(args.review)
        review_gate(review)
        require(os.environ.get('GITHUB_ACTIONS') == 'true'
                and os.environ.get('GITHUB_REPOSITORY') == 'nazozero/nazo-state'
                and os.environ.get('GITHUB_RUN_ATTEMPT') == '1' and os.environ.get('GH_TOKEN'),
                'archive consumption requires the first authorized Actions attempt')
        require(all(not a.is_relative_to(b) for a, b in ((output, work), (work, output),
                (output, payload_root), (payload_root, output), (work, payload_root), (payload_root, work))),
                'result, payload, and private transport directories overlap')
        work.mkdir(parents=True, exist_ok=False)
        payload_root.mkdir(parents=True, exist_ok=False)
        private = work / 'transport'
        private.mkdir()
        expected = plans()
        git_identity = fixed_git_inputs()
        save(output / 'fixed-git-inputs.json', git_identity)
        pins = {**review['legacy'], 'candidate': review['candidate']}
        with owner_signals.Guard() as guard:
            owner = command_owner(private, work, guard)
            owner.env = dict(owner.env, GH_TOKEN=os.environ['GH_TOKEN'], GH_HOST='github.com')
            api_paths = {}
            # Validate every immutable API identity before starting the first ZIP.
            for label in ('main', 'api', 'candidate'):
                state['stage'] = 'artifact-api-' + label
                save(output / 'status.json', state)
                path = owner.command('artifact-api-' + label,
                    ['gh', 'api', '--hostname', 'github.com',
                     'repos/nazozero/nazo-state/actions/artifacts/' + str(pins[label]['artifact_id'])], timeout=30)
                completed_command(path)
                require(path.stat().st_size <= 1024**2, 'artifact API metadata is oversized')
                api = artifact_metadata(path, pins[label])
                head = FIRST_PRODUCER['head'] if label == 'candidate' else LEGACY_PRODUCER
                require(api['workflow_run']['head_sha'] == head and type(api['size_in_bytes']) is int
                        and 0 < api['size_in_bytes'] <= 8 * 1024**3, 'artifact producer/size differs')
                api_paths[label] = path
            for label in ('main', 'api', 'candidate'):
                state['stage'] = 'archive-' + label
                save(output / 'status.json', state)
                source = None if label == 'candidate' else expected['api' if label == 'api' else 'main-memory']['sources']['baseline']
                def checkpoint(value, label=label):
                    state['artifacts'][label] = value
                    save(output / ('transport-' + label + '.json'), value)
                    save(output / 'status.json', state)
                result = consume_one(owner, label, pins[label], payload_root / label, api_paths[label], review,
                                     source, git_identity, checkpoint=checkpoint)
                state['artifacts'][label] = result
                save(output / ('transport-' + label + '.json'), result)
            guard.deliver()
        require(inputs() == initial, 'consumer changed during archive consumption')
        state.update(status='READY_FOR_INPUT_QUALIFICATION', stage='no-product-executed')
    except BaseException as error:
        state.update(status='HOLD_ARCHIVE_FAILURE', error=repr(error)[:1000])
        raise
    finally:
        save(output / 'consumption-status.json', state)
        save(output / 'status.json', state)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='action', required=True)
    first = sub.add_parser('prepare')
    later = sub.add_parser('consume')
    failed = sub.add_parser('failed')
    for command in (first, later, failed):
        command.add_argument('--output', required=True, type=Path)
    for command in (first, later):
        command.add_argument('--review', required=True, type=Path)
    later.add_argument('--payload-root', required=True, type=Path)
    later.add_argument('--work', required=True, type=Path)
    failed.add_argument('--stage', required=True)
    args = parser.parse_args()
    if args.action == 'prepare':
        prepare(args.review, args.output.resolve())
    elif args.action == 'consume':
        consume(args)
    else:
        save(args.output / 'status.json', {'status': 'HOLD_PREFLIGHT_FAILURE', 'stage': args.stage,
                                         'performance_accepted': False, 'timing_windows': 0})


if __name__ == '__main__':
    main()

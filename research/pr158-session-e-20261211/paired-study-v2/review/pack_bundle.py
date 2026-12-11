#!/usr/bin/env python3
"""Package existing evidence bytes. Never build, start a server, or measure work."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import zipfile

if not __debug__:
    raise RuntimeError('Run without -O: offline evidence checks use assertions.')
ORIGINAL_SHA = '14527815d7a30ec5d2e4f1701bbea9d90cd71a6e92a461b33943af765b7a2c99'
ARTIFACT_URL = 'https://github.com/nazozero/nazo-state/actions/runs/48764031798/artifacts/16511959409'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def omitted_reason(path):
    parts = path.parts
    if parts[0] == 'builds' and path.name == 'cargo.stderr':
        return 'Verbose compiler stderr; complete bytes remain in the original artifact.'
    cargo_build = parts[0] == 'commands' and re.fullmatch(r'\d+-cargo-(baseline|knn|json)', parts[1])
    if cargo_build and path.name == 'stdout':
        return 'Duplicate Cargo stdout; identical bytes are retained as builds/<role>/cargo.jsonl.'
    if cargo_build and path.name == 'stderr':
        return 'Duplicate verbose compiler stderr; complete bytes remain in the original artifact.'
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--artifact', type=Path, required=True)
    parser.add_argument('--source-zip', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    original_bytes = args.source_zip.read_bytes()
    assert sha(original_bytes) == ORIGINAL_SHA, 'Original complete artifact ZIP SHA mismatch'
    paths = sorted(p for p in args.artifact.rglob('*') if p.is_file())
    selected, omitted = {}, []
    with zipfile.ZipFile(args.source_zip) as original:
        names = {i.filename for i in original.infolist() if not i.is_dir()}
        assert names == {str(p.relative_to(args.artifact)) for p in paths}
        for path in paths:
            assert not path.is_symlink()
            relative = path.relative_to(args.artifact)
            content = path.read_bytes()
            assert content == original.read(str(relative)), f'Extracted original bytes changed: {relative}'
            reason = omitted_reason(relative)
            if reason:
                if relative.parts[0] == 'commands':
                    role = relative.parts[1].rsplit('-', 1)[1]
                    counterpart = 'cargo.jsonl' if relative.name == 'stdout' else 'cargo.stderr'
                    assert content == (args.artifact / 'builds' / role / counterpart).read_bytes()
                omitted.append({'path': str(relative), 'bytes': len(content), 'sha256': sha(content), 'reason': reason})
            else:
                selected['evidence/' + str(relative)] = content
    provenance = {
        'schema': 'session-e-paired-study-v2-byte-preserving-subset',
        'research_commit': '860f8998eb295bb94462a4354b333acdac435b23',
        'run_id': 48764031798, 'attempt': 1, 'artifact_id': 16511959409,
        'complete_artifact_url': ARTIFACT_URL,
        'original_zip_sha256': ORIGINAL_SHA, 'original_zip_bytes': len(original_bytes),
        'original_zip_rehashed_during_packaging': True,
        'all_included_files_byte_equal_to_original_zip': True,
        'retained_original_files': len(selected), 'omitted_original_files': omitted,
        'not_present_even_in_original_artifact': [
            'Large ELF executables, mutable target, dependency CAS and dependency bytes: identity receipts only.',
            'JSON AB, Vector/refresh builds or measurement runs: never executed after the JSON AA stop.',
        ],
        'raw_preservation': 'All seven runs directories, 308 runs, full raw histograms/stdout/stderr, all cluster observations, configs/plans, identities/source manifests/Cargo JSON and original frozen harness are retained.',
    }
    selected['PROVENANCE.json'] = (json.dumps(provenance, indent=2) + '\n').encode()
    inventory = {'schema': 'sha256-every-payload-file-v1',
                 'files': {name: {'bytes': len(content), 'sha256': sha(content)} for name, content in selected.items()},
                 'self_exception': 'FILE-SHA256.json cannot include its own hash; the external ZIP SHA256 covers this manifest too.'}
    selected['FILE-SHA256.json'] = (json.dumps(inventory, indent=2, sort_keys=True) + '\n').encode()
    with zipfile.ZipFile(args.output, 'x', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name, content in sorted(selected.items()):
            info = zipfile.ZipInfo(name, (2026, 12, 11, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, content, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    output_bytes = args.output.read_bytes()
    args.output.with_suffix(args.output.suffix + '.sha256').write_text(sha(output_bytes) + '  ' + args.output.name + '\n')
    print(json.dumps({'zip': str(args.output), 'bytes': len(output_bytes), 'sha256': sha(output_bytes),
                      'retained_original_files': provenance['retained_original_files'], 'omitted_files': len(omitted)}, indent=2))


if __name__ == '__main__':
    main()

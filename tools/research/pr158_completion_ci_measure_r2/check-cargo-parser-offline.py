"""Isolate only require/cargo_rows AST nodes; never import a runtime helper."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import re
import tempfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def isolated(path):
    tree = ast.parse(path.read_text())
    body = [node for node in tree.body if isinstance(node, ast.FunctionDef)
            and node.name in ('require', 'cargo_rows')]
    assert {node.name for node in body} == {'require', 'cargo_rows'} and len(body) == 2
    module = ast.Module(body=body, type_ignores=[])
    namespace = {'Path': Path, 'json': json, 're': re, 'hashlib': hashlib}
    # Only these two pure file/parser functions are compiled into this namespace.
    # The helper's imports, module setup, importer, Popen and main are not present.
    exec(compile(module, str(path) + ':isolated-parser-only', 'exec'), namespace)
    return namespace['cargo_rows']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    old = root / 'recovery/completion-ci-measure-r1/artifact_import.py'
    new = root / 'recovery/completion-ci-measure-r2/artifact_import.py'
    r1, r2 = isolated(old), isolated(new)
    result = dict(schema='pr158-completion-cargo-stream-offline-parser-check-r2', complete=False,
                  scope='Pure isolated parser execution only, not a helper import, Cargo, product or measurement',
                  parser_sha256=digest(new), previous_parser_sha256=digest(old), roles={}, negative_checks=[])
    actual_inputs = {}
    for directory, role, expected_sha in (
            ('completion-default-parent-artifact-r1', 'parent',
             'ad2512639a05a0e0b9a59cbe9a60662dc94666606f23bb41eab8ae370fd564f7'),
            ('completion-default-candidate-artifact-r1', 'completion',
             '852c3d7ab82a3835a95ccdcd3b171c08d078c3e9b1939d15c2fa811763af46b4')):
        build = root / 'recovery' / directory / 'records/inner' / role / 'build'
        stream = build / 'normal.jsonl'
        manifest_path = build / 'manifest.json'
        manifest = json.loads(manifest_path.read_text())
        assert digest(stream) == expected_sha == manifest['base']['normal_stream_sha256']
        original_error = None
        try:
            r1(stream)
        except json.JSONDecodeError as error:
            original_error = dict(type=type(error).__name__, message=str(error))
        assert original_error is not None, 'R1 actual-input failure was not reproduced'
        parsed = r2(stream)
        assert parsed['artifacts'] == manifest['base']['artifacts']['normal']
        assert len(parsed['artifacts']) == 163
        receipt = parsed['receipt']
        assert receipt['total_lines'] == 371 and receipt['json_records'] == 189
        assert receipt['forwarded_lines'] == len(receipt['forwarded_line_numbers']) == 182
        assert sum(receipt['forwarded_prefix_counts'].values()) == 182
        assert receipt['full_stream_sha256'] == expected_sha
        original_lines = stream.read_bytes().splitlines(keepends=True)
        forwarded = b''.join(original_lines[number - 1] for number in receipt['forwarded_line_numbers'])
        assert hashlib.sha256(forwarded).hexdigest() == receipt['forwarded_sha256']
        assert len(forwarded) == receipt['forwarded_bytes']
        assert digest(stream) == expected_sha
        actual_inputs[role] = stream.read_bytes()
        result['roles'][role] = dict(path=str(stream), bytes=stream.stat().st_size,
                                    sha256=expected_sha, manifest_sha256=digest(manifest_path),
                                    previous_R1_pure_parser_failure=original_error,
                                    artifact_rows_equal_actual_manifest=True, receipt=receipt)
    # Every mutation is written only to this checker-owned temporary directory.
    # Neither actual stream nor artifact record is edited.
    mutations = {
        'unknown_plain_stdout': b'UNRECOGNIZED NON-JSON OUTPUT\n',
        'malformed_JSON_not_forwarding': b'{"reason":"compiler-artifact",\n',
        'forward_prefix_without_cargo_directive': b'[proc-macro2 1.0.107] unexpected stdout\n',
        'forward_prefix_invalid_version': b'[proc-macro2 unknown] cargo:rustc-cfg=bad\n',
        'JSON_duplicate_key': b'{"reason":"x","reason":"y"}\n',
        'JSON_nonfinite_number': b'{"reason":"x","bad":NaN}\n',
    }
    with tempfile.TemporaryDirectory(prefix='pr158-cargo-parser-r2-') as temporary:
        for name, extra in mutations.items():
            path = Path(temporary) / (name + '.jsonl')
            path.write_bytes(actual_inputs['parent'] + extra)
            error_record = None
            try:
                r2(path)
            except ValueError as error:
                error_record = dict(type=type(error).__name__, message=str(error))
            assert error_record is not None, 'unknown or invalid line was accepted: ' + name
            result['negative_checks'].append(dict(name=name, rejected=True,
                appended_sha256=hashlib.sha256(extra).hexdigest(), error=error_record))
    result['complete'] = True
    result['artifact_inputs_unchanged'] = True
    result['products_executed'] = False
    result['performance_accepted'] = False
    assert not args.output.exists(), 'do not overwrite earlier parser evidence'
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    print(json.dumps(dict(output=str(args.output.resolve()), sha256=digest(args.output),
                          actual_streams_passed=len(result['roles']),
                          invalid_streams_rejected=len(result['negative_checks']),
                          products_executed=False), indent=2))


if __name__ == '__main__':
    main()

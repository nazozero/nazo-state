#!/usr/bin/env python3
"""Independent source/profile/body primitives; full failed-study audit is unfinished.

No imports of the study's producer, analyzer, runner or validation functions.
These helpers execute no product and make no performance acceptance decision.
"""
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess

STUDY_HEAD = '7e98d1d499cf23cafb4a4dce5ac444403b744f27'
SOURCE_PAIR = {
    'parent': ('f7ca67585c30881278bb97f2153fb146707bac0a', '08034138594034b3429e3634ae51eeb338bf970a'),
    'candidate': ('c75287c813c0bd89055128c993192cf76de910c5', '51d8cd635cafd775f97609b33b158a21bdb2473c'),
}
PROTOCOL_SHA256 = 'b248c1a354380931abbd4c493304e2a1c096cbe5689443d630c066315f700719'
PROTOCOL_CANONICAL_SHA256 = '36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd'
NATIVE_PROFILE = {'debug': 1, 'lto': 'thin', 'codegen-units': 1}


class InvalidEvidence(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise InvalidEvidence(message)


def json_object(raw):
    value = json.loads(raw)
    require(isinstance(value, dict), 'expected JSON object')
    return value


def sha_bytes(raw):
    return hashlib.sha256(raw).hexdigest()


def file_identity(path):
    h = hashlib.sha256()
    count = 0
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            count += len(block)
            h.update(block)
    return {'bytes': count, 'sha256': h.hexdigest()}


@dataclass
class Evidence:
    root: Path

    def path(self, relative):
        require(isinstance(relative, str) and bool(relative), 'empty evidence path')
        name = PurePosixPath(relative)
        require(not name.is_absolute() and '..' not in name.parts and '\\' not in relative
            and str(name) == relative, 'unsafe evidence-relative path')
        path = self.root / relative
        require(path.resolve().is_relative_to(self.root.resolve()), 'evidence reference escaped root')
        require(path.is_file() and not path.is_symlink(), 'evidence reference is not an actual regular file')
        return path

    def ref(self, ref, *, relative_to=None):
        require(isinstance(ref, dict) and set(('path', 'sha256', 'bytes')) <= set(ref), 'incomplete raw file ref')
        location = str(PurePosixPath(relative_to) / ref['path']) if relative_to else ref['path']
        path = self.path(location)
        actual = file_identity(path)
        require(actual == {key: ref[key] for key in actual}, 'raw file ref differs from actual bytes')
        return path, actual

    def object(self, relative, maximum=32 * 1024**2):
        path = self.path(relative)
        require(path.stat().st_size <= maximum, 'JSON object exceeds declared bounded reader input')
        return json_object(path.read_bytes())


def native_blob(repository, commit, path):
    require(re.fullmatch('[0-9a-f]{40}', commit) is not None, 'native source is not a fixed Git object')
    require(not path.startswith('/') and '..' not in PurePosixPath(path).parts, 'unsafe native source path')
    return subprocess.check_output(['git', '-C', str(repository), 'show', commit + ':' + path])


def cargo_messages(raw):
    """Actual Cargo stream, preserving and rejecting malformed trailing evidence."""
    messages, prefixes = [], 0
    for line in raw.decode('utf-8').splitlines():
        text = line.strip()
        if not text:
            continue
        if text.startswith('{'):
            row = json_object(text)
            require(isinstance(row.get('reason'), str), 'Cargo JSON has no reason')
            messages.append(row)
        else:
            require(re.match(r'^\[[A-Za-z0-9_.+\-]+ v?[0-9][^\]\r\n]*\](?: |$)', text) is not None,
                'unrecognized non-JSON line in Cargo output')
            prefixes += 1
    terminals = [row for row in messages if row['reason'] == 'build-finished']
    require(len(terminals) == 1 and messages[-1] is terminals[0] and terminals[0].get('success') is True,
        'Cargo output lacks one final successful build-finished JSON')
    return {'artifacts': [row for row in messages if row['reason'] == 'compiler-artifact'],
        'raw_json_messages': len(messages), 'build_script_prefix_lines': prefixes}


def one_option(argv, flag):
    values = []
    for index, item in enumerate(argv):
        if item == flag:
            require(index + 1 < len(argv), 'option lacks value: ' + flag)
            values.append(argv[index + 1])
        elif item.startswith(flag + '='):
            values.append(item[len(flag) + 1:])
    require(len(values) == 1, 'option is absent or duplicated: ' + flag)
    return values[0]


def rustc_codegen(argv):
    """Resolve actual ordered -C arguments, including the compiler's last-value rule."""
    require(isinstance(argv, list) and all(isinstance(x, str) for x in argv), 'rustc argv is not strings')
    options, occurrences = {}, []
    index = 0
    while index < len(argv):
        token = argv[index]
        if token == '-C':
            index += 1
            require(index < len(argv), 'truncated rustc -C option')
            token = argv[index]
        elif token.startswith('-C') and len(token) > 2:
            token = token[2:]
        else:
            index += 1
            continue
        key, _, value = token.partition('=')
        require(bool(key), 'empty rustc -C option')
        options[key] = value
        occurrences.append([key, value])
        index += 1
    return options, occurrences


def native_codegen(argv, *, final_link):
    opts, ordered = rustc_codegen(argv)
    require(opts.get('opt-level') == '3' and opts.get('codegen-units') == '1'
        and opts.get('debuginfo') in ('1', 'limited'), 'actual compiler flags differ from native O3/CGU1/debug1')
    if final_link:
        require(opts.get('lto') == 'thin', 'actual executable final link is not ThinLTO')
    else:
        require(opts.get('lto') not in ('off', 'no', 'false', '0')
            and opts.get('embed-bitcode') not in ('no', 'false', '0'), 'library disabled LTO or bitcode')
    return {'resolved_codegen': opts, 'ordered_codegen': ordered,
        'scope': 'final ThinLTO link' if final_link else 'library input; final executable establishes ThinLTO'}


def match_invocation(artifact, invocations, *, library_path=None):
    target = artifact['target']
    name = target['name'].replace('-', '_')
    kinds = target['kind']
    expected_suffix = None
    if library_path is not None:
        stem = Path(library_path).stem
        require(stem.startswith('lib' + name), 'runtime library filename differs from Cargo crate')
        expected_suffix = stem[len('lib' + name):]
    matches = []
    for invocation in invocations:
        argv = invocation.get('argv')
        require(isinstance(argv, list), 'rustc log entry has no argv')
        if '--crate-name' not in argv and not any(x.startswith('--crate-name=') for x in argv):
            continue
        if one_option(argv, '--crate-name') != name:
            continue
        if kinds == ['bin'] and one_option(argv, '--crate-type') != 'bin':
            continue
        if kinds == ['test'] and '--test' not in argv:
            continue
        if kinds not in (['bin'], ['test']) and '--test' in argv:
            continue
        opts, _ = rustc_codegen(argv)
        if expected_suffix is not None and opts.get('extra-filename') != expected_suffix:
            continue
        matches.append(invocation)
    require(len(matches) == 1, 'actual rustc invocation is missing or ambiguous for ' + name)
    found = matches[0]
    return {**native_codegen(found['argv'], final_link=kinds in (['bin'], ['test'])),
        'argv': found['argv'], 'cwd': found.get('cwd')}


def retained_body(evidence, relative, expected, *, kind):
    path = evidence.path(relative)
    actual = file_identity(path)
    require(actual == {key: expected[key] for key in actual}, 'retained binary bytes differ from measured identity')
    with path.open('rb') as stream:
        prefix = stream.read(8)
    require((kind == 'elf' and prefix.startswith(b'\x7fELF'))
        or (kind == 'rlib' and prefix == b'!<arch>\n'), 'retained object format differs from declared kind')
    return {'path': relative, **actual, 'kind': kind, 'body_rehashed': True}

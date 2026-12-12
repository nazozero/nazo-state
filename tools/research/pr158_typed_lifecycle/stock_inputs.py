"""Exact stock link inputs and hard-link retention; no build or source scanning.

Selection can inspect an archived manifest without its vanished target files.
The returned Path is the original artifact path, not a name/profile guess.
Retention is called after the arm's Cargo owner has finished, including from a
build finally block. It returns and writes builds/<role>/link-inputs.json.
Missing outputs or an unsuccessful/incomplete Cargo inventory mean partial;
invalid ownership, conflicting bytes and retention errors are recorded and
raised. Python's exception chain preserves any build error already unwinding.
"""
import hashlib
import json
import os
from pathlib import Path
import stat


SUFFIXES = frozenset(('.rlib', '.rmeta', '.so', '.a'))
MAX_FILES = 4096
MAX_JSON_BYTES = 16 * 1024 * 1024
MAX_LINE_BYTES = 1024 * 1024


def _require(condition, message):
    if not condition:
        raise ValueError('stock link inputs: ' + message)


def _inside(value, target):
    path = Path(value)
    _require(path.is_absolute(), 'non-absolute artifact path: ' + str(path))
    resolved = path.resolve()
    _require(resolved.is_relative_to(target), 'artifact escaped this arm target: ' + str(path))
    _require(not path.is_symlink(), 'symlink artifact: ' + str(path))
    return resolved


def _option(argv, flag):
    values = [argv[i + 1] for i, value in enumerate(argv[:-1]) if value == flag]
    values += [value[len(flag) + 1:] for value in argv if value.startswith(flag + '=')]
    _require(len(values) == 1, 'one actual rustc ' + flag + ' is required')
    return values[0]


def _extern(argv, name):
    values = []
    for i, token in enumerate(argv):
        if token == '--extern':
            _require(i + 1 < len(argv), 'incomplete actual --extern')
            values.append(argv[i + 1])
        elif token.startswith('--extern='):
            values.append(token[len('--extern='):])
    matches = []
    for value in values:
        crate, separator, path = value.partition('=')
        if crate.rsplit(':', 1)[-1] == name:
            _require(separator and path, 'actual extern has no file: ' + name)
            matches.append(path)
    _require(len(matches) == 1, 'one actual server-lib extern is required: ' + name)
    return matches[0]


def _extra_filename(argv):
    values = [argv[i + 1] for i, value in enumerate(argv[:-1]) if value == '-C']
    values += [value[2:] for value in argv if value.startswith('-C') and value != '-C']
    found = [value.partition('=')[2] for value in values if value.startswith('extra-filename=')]
    _require(len(found) <= 1, 'ambiguous server-lib extra-filename')
    return found[0] if found else ''


def select_runtime_rlib(manifest, name, target):
    """Return the Cargo rlib paired with this arm's actual server-lib input.

    The server itself is identified by its actual --out-dir/extra-filename
    output and cross-checked against its previously bound service rlib.
    Core/libc must also agree with their previously bound service inputs.
    """
    target = Path(target).resolve()
    commands = [row for row in manifest['actual_rustc_commands']
                if row.get('crate') == 'nazo_state_server' and row.get('kind') == 'lib']
    _require(len(commands) == 1, 'one actual server-lib rustc command is required')
    argv = commands[0]['argv']
    _require(_option(argv, '--crate-name') == 'nazo_state_server', 'wrong server-lib crate')
    out = _inside(_option(argv, '--out-dir'), target)
    if name == 'nazo_state_server':
        stem = 'libnazo_state_server' + _extra_filename(argv)
        references = {out / (stem + '.rmeta'), out / (stem + '.rlib')}
    else:
        reference = _inside(_extern(argv, name), target)
        _require(reference.suffix in ('.rmeta', '.rlib'), 'runtime extern is not metadata/rlib: ' + name)
        references = {reference}
    matches = []
    for artifact in manifest['artifacts']:
        if artifact.get('target', {}).get('name') != name:
            continue
        files = {_inside(value, target) for value in artifact['filenames']}
        if files & references:
            matches.append(files)
    _require(len(matches) == 1, 'actual rustc path must identify exactly one Cargo artifact: ' + name)
    rlibs = [path for path in matches[0] if path.suffix == '.rlib']
    _require(len(rlibs) == 1, 'matched Cargo artifact must contain one rlib: ' + name)
    selected = rlibs[0]
    if name in ('nazo_state_server', 'nazo_state', 'libc'):
        bound = manifest.get('linked_rlibs', {}).get(name)
        _require(isinstance(bound, dict) and 'source_path' in bound, 'missing bound service rlib: ' + name)
        _require(_inside(bound['source_path'], target) == selected, 'service binding and actual artifact disagree: ' + name)
    return selected


def _sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


def _read_json(path):
    _require(path.stat().st_size <= MAX_JSON_BYTES, 'JSON inventory is too large: ' + str(path))
    return json.loads(path.read_text())


def retain_link_inputs(study, role):
    """Hard-link all reported link files of one finished Cargo arm.

    Uses study.manifests[role], its saved manifest, and *-cargo-<role>.stdout.
    It does not glob the target/source tree. Existing identical destinations
    are reused; same-name different bytes fail without replacing either file.
    """
    _require(role in ('baseline', 'candidate'), 'unknown arm')
    target = (Path(study.work).resolve() / 'targets' / role).resolve()
    _require(Path(study.target).resolve() == target, 'study.target belongs to another arm')
    output = Path(study.output).resolve()
    _require(not output.is_relative_to(target) and not target.is_relative_to(output), 'output and target overlap')
    arm = output / 'builds' / role
    retained = arm / 'rlibs'
    for directory in (output / 'builds', arm, retained):
        _require(not directory.is_symlink(), 'symlink retention directory: ' + str(directory))
        directory.mkdir(exist_ok=True)
    ledger_path = arm / 'link-inputs.json'
    _require(not ledger_path.is_symlink(), 'symlink retention ledger')
    report = dict(schema='pr158-stock-link-inputs-v1', role=role, target=str(target),
                  complete=False, status='partial', cargo_build_succeeded=False,
                  sources=[], files=[], missing=[], errors=[])

    def save():
        pending = ledger_path.with_suffix('.json.pending')
        _require(not pending.is_symlink(), 'symlink pending ledger')
        pending.write_text(json.dumps(report, sort_keys=True, indent=2) + '\n')
        pending.replace(ledger_path)

    try:
        paths = set()
        completed = []

        def collect(artifacts):
            _require(len(artifacts) <= MAX_FILES, 'too many Cargo artifacts')
            for artifact in artifacts:
                for value in artifact.get('filenames', []):
                    if Path(value).suffix in SUFFIXES:
                        paths.add(_inside(value, target))
                        _require(len(paths) <= MAX_FILES, 'too many reported link inputs')

        manifest = getattr(study, 'manifests', {}).get(role)
        manifests = [('memory', manifest)] if isinstance(manifest, dict) else []
        saved = arm / 'manifest.json'
        if saved.exists():
            _require(not saved.is_symlink(), 'symlink saved manifest')
            manifests.append(('saved', _read_json(saved)))
        for origin, value in manifests:
            recorded = value.get('environment', {}).get('CARGO_TARGET_DIR')
            if recorded is not None:
                _require(Path(recorded).resolve() == target, 'manifest belongs to another arm')
            collect(value.get('artifacts', []))
            report['sources'].append(dict(kind='manifest', origin=origin, complete=value.get('complete') is True))
            if value.get('complete') is True:
                completed.append(True)

        stdout_files = sorted((output / 'commands').glob('*-cargo-' + role + '.stdout'))
        _require(len(stdout_files) <= 16, 'too many Cargo command inventories')
        for path in stdout_files:
            _require(not path.is_symlink() and path.stat().st_size <= MAX_JSON_BYTES, 'invalid Cargo stdout inventory')
            command = path.with_suffix('.json')
            if command.exists():
                meta = _read_json(command)
                recorded = meta.get('environment', {}).get('CARGO_TARGET_DIR')
                if recorded is not None:
                    _require(Path(recorded).resolve() == target, 'Cargo command belongs to another arm')
                _require(meta.get('quiescent') is not False, 'Cargo writer is not quiescent')
            count = 0
            with path.open('rb') as stream:
                while line := stream.readline(MAX_LINE_BYTES + 1):
                    _require(len(line) <= MAX_LINE_BYTES, 'oversized Cargo JSON line')
                    if not line.strip():
                        continue
                    try:
                        message = json.loads(line)
                    except (json.JSONDecodeError, UnicodeDecodeError) as error:
                        if line.endswith(b'\n'):
                            raise
                        # An interrupted Cargo writer can leave an incomplete
                        # final record. Preserve earlier named files, but never
                        # promote this inventory to complete.
                        completed.append(False)
                        report['errors'].append(dict(type=type(error).__name__,
                            message='incomplete final Cargo record: ' + str(path.relative_to(output))))
                        break
                    if message.get('reason') == 'compiler-artifact':
                        collect([message])
                        count += 1
                        _require(count <= MAX_FILES, 'too many Cargo artifact records')
                    elif message.get('reason') == 'build-finished':
                        completed.append(message.get('success') is True)
            report['sources'].append(dict(kind='cargo-stdout', path=str(path.relative_to(output)), artifacts=count))

        by_name = {}
        for path in sorted(paths):
            if not path.exists():
                report['missing'].append(str(path))
                continue
            before = path.stat()
            _require(stat.S_ISREG(before.st_mode), 'link input is not a regular file: ' + str(path))
            value = _sha(path)
            after = path.stat()
            _require((before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns) ==
                     (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns), 'link input changed while retaining: ' + str(path))
            previous = by_name.get(path.name)
            if previous is not None:
                _require(previous['sha256'] == value and previous['bytes'] == after.st_size, 'same-name link input conflict: ' + path.name)
                previous['source_paths'].append(str(path))
                continue
            destination = retained / path.name
            _require(not destination.is_symlink(), 'symlink retained input: ' + path.name)
            reused = destination.exists()
            if reused:
                _require(destination.is_file() and destination.stat().st_size == after.st_size
                         and _sha(destination) == value, 'retained link input conflict: ' + path.name)
            else:
                os.link(path, destination)
                _require(os.path.samefile(path, destination), 'new retention is not a hard link')
            row = dict(path=str(destination.relative_to(output)), source_paths=[str(path)],
                       bytes=after.st_size, sha256=value, reused=reused,
                       same_inode=os.path.samefile(path, destination))
            by_name[path.name] = row
            report['files'].append(row)
        report['cargo_build_succeeded'] = bool(completed) and all(completed)
        report['complete'] = bool(paths) and report['cargo_build_succeeded'] and not report['missing']
        report['status'] = 'complete' if report['complete'] else 'partial'
        save()
        return report
    except BaseException as error:
        report['complete'], report['status'] = False, 'partial'
        report['errors'].append(dict(type=type(error).__name__, message=str(error)[:600]))
        save()
        raise

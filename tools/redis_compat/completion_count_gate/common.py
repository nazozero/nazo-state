"""Byte-identical general helpers extracted from the audited D eager gate."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import signal
import subprocess

SERVER = 'nazo-state-server'
GENERATED_COMMAND_FILES = {'command_metadata.rs', 'command_catalog.json', 'command_documentation.json'}

def now():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def command(output, name, argv, source, env, timeout=1800):
    directory = output / name
    directory.mkdir(parents=True, exist_ok=False)
    record = dict(argv=[str(x) for x in argv], cwd=str(source), started=now(),
                  timeout_seconds=timeout, timed_out=False, exit_code=None)
    save(directory / 'command.json', record)
    process = None
    try:
        with (directory / 'stdout').open('w') as out, (directory / 'stderr').open('w') as err:
            process = subprocess.Popen(record['argv'], cwd=source, env=env,
                                       stdout=out, stderr=err, start_new_session=True)
            try:
                record['exit_code'] = process.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                record['timed_out'] = True
                raise
    except BaseException as error:
        record['error'] = repr(error)
        if process is not None:
            for sig in (signal.SIGTERM, signal.SIGKILL):
                try:
                    os.killpg(process.pid, sig)
                except ProcessLookupError:
                    break
                if sig == signal.SIGTERM:
                    try:
                        process.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        pass
            process.wait()
            record['exit_code'] = process.returncode
        raise
    finally:
        record['finished'] = now()
        for name in ('stdout', 'stderr'):
            if (directory / name).exists():
                record[name + '_sha256'] = digest(directory / name)
        save(directory / 'command.json', record)
    return record


def require_command(*args, **kwargs):
    result = command(*args, **kwargs)
    if result['exit_code'] != 0:
        raise RuntimeError(f"exit {result['exit_code']}: {result['argv']}")
    return result


def environment(target):
    env = os.environ.copy()
    removed = []
    for name in list(env):
        if name.startswith('CARGO_PROFILE_') or name in {
            'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER',
            'RUSTC_WORKSPACE_WRAPPER', 'CARGO_TARGET_DIR', 'RUSTC', 'RUSTDOC', 'CARGO',
        }:
            removed.append(name)
            env.pop(name)
    settings = dict(CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
                    CARGO_TARGET_DIR=str(target), CARGO_TERM_COLOR='never',
                    RUST_BACKTRACE='1', RUSTFLAGS='-Dwarnings -Clto=off -Ccodegen-units=128')
    for profile in ('DEV', 'TEST'):
        prefix = 'CARGO_PROFILE_' + profile + '_'
        settings.update({prefix + 'OPT_LEVEL': '0', prefix + 'LTO': 'off',
                         prefix + 'DEBUG': '1', prefix + 'CODEGEN_UNITS': '128',
                         prefix + 'DEBUG_ASSERTIONS': 'true',
                         prefix + 'OVERFLOW_CHECKS': 'true'})
    env.update(settings)
    return env, settings, sorted(removed)


def read_artifacts(path):
    messages = [json.loads(line) for line in path.read_text().splitlines() if line.startswith('{')]
    return [item for item in messages if item.get('reason') == 'compiler-artifact']


def check_codegen(stderr, output):
    commands = []
    for line in stderr.read_text().splitlines():
        if 'Running `' not in line or '--crate-name nazo_state_server ' not in line:
            continue
        raw = line.split('Running `', 1)[1].rsplit('`', 1)[0]
        words = shlex.split(raw)
        if '-Clto=off' not in words or '-Ccodegen-units=128' not in words or '-Dwarnings' not in words:
            raise RuntimeError('actual server rustc command lacks the frozen codegen/warning flags')
        commands.append(words)
    if not commands:
        raise RuntimeError('no actual server rustc invocation was recorded')
    save(output / 'actual-server-rustc-commands.json', commands)


def retain_generated_sources(output, target, require_complete):
    """Follow Cargo's actual OUT_DIR; do not guess a version-specific layout."""
    package_ids = set()
    metadata_path = output / 'metadata/stdout'
    if metadata_path.exists():
        metadata = json.loads(metadata_path.read_text())
        package_ids = {p['id'] for p in metadata['packages'] if p['name'] == SERVER}
    out_dirs = set()
    for command_name in ('clippy', 'build'):
        path = output / command_name / 'stdout'
        if not path.exists():
            continue
        for line in path.read_text().splitlines():
            if not line.startswith('{'):
                continue
            item = json.loads(line)
            if item.get('reason') == 'build-script-executed' and item.get('package_id') in package_ids:
                out_dirs.add(Path(item['out_dir']).resolve())
    if require_complete and not out_dirs:
        raise RuntimeError('no actual server build-script OUT_DIR was recorded')
    generated = {}
    for directory in sorted(out_dirs):
        # An unexpected path is an evidence error, never an instruction to copy
        # arbitrary files outside this configuration's isolated target tree.
        directory.relative_to(target.resolve())
        present = {name for name in GENERATED_COMMAND_FILES if (directory / name).is_file()}
        if require_complete and present != GENERATED_COMMAND_FILES:
            raise RuntimeError(f'missing generated command sources in {directory}: {sorted(GENERATED_COMMAND_FILES - present)}')
        for name in sorted(present):
            path = directory / name
            relative = path.relative_to(target.resolve())
            destination = output / 'generated-source' / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, destination)
            if digest(path) != digest(destination):
                raise RuntimeError(f'generated source copy differs: {relative}')
            generated[str(relative)] = dict(sha256=digest(path), bytes=path.stat().st_size)
    return generated, [str(path) for path in sorted(out_dirs)]

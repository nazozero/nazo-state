"""Link the public API probe using this Cargo build's exact library artifacts.

Capture `cargo build --locked -p nazo-state-server --message-format=json` stdout
in a file and pass it via --artifacts. Fresh cached compiler-artifact messages
are valid; directory ordering and previous build timestamps are not consulted.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--artifacts', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--rustc', default=os.environ.get('RUSTC', 'rustc'))
    args = parser.parse_args()
    libraries = {name: set() for name in ('nazo_state', 'nazo_state_server')}
    dependencies = set()
    for line in args.artifacts.read_text().splitlines():
        message = json.loads(line)
        if message.get('reason') != 'compiler-artifact':
            continue
        for filename in message['filenames']:
            path = Path(filename).resolve()
            dependencies.add(path.parent)
            if message['target']['name'] in libraries and path.suffix == '.rlib':
                libraries[message['target']['name']].add(path)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    source = Path(__file__).with_name('embedded_aof.rs').resolve()
    command = [args.rustc, '--edition=2024', '-C', 'debuginfo=0', str(source)]
    for name, paths in libraries.items():
        if len(paths) != 1 or not next(iter(paths)).is_file():
            raise RuntimeError(f'expected one current {name} rlib in Cargo artifacts, got {paths}')
        command += ['--extern', f'{name}={next(iter(paths))}']
    for directory in sorted(dependencies):
        command += ['-L', f'dependency={directory}']
    command += ['-o', str(args.output.resolve())]
    print(json.dumps(dict(artifacts=str(args.artifacts), output=str(args.output.resolve()),
                          libraries={name: str(next(iter(paths))) for name, paths in libraries.items()},
                          dependency_directories=len(dependencies))), flush=True)
    subprocess.run(command, check=True)


if __name__ == '__main__':
    main()

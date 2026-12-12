"""Compile/link only the frozen std-only TCP client; never execute an ELF."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import time

from owned_runner import run_owned

HERE = Path(__file__).resolve().parent
RUSTC_COMMIT = '0ef1bc386059596dada8fb65b50425aab2ea637a'


def require(value, message):
    if not value:
        raise ValueError(message)


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def identity(path):
    path = Path(path).resolve()
    return dict(path=str(path), bytes=path.stat().st_size, sha256=sha(path))


def save(path, value):
    path = Path(path)
    pending = path.with_name(path.name + '.pending')
    pending.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
    pending.replace(path)


def compile_driver(output, rustc):
    output = Path(output).resolve()
    output.mkdir(parents=True, exist_ok=False)
    receipt = dict(schema='pr158-compiled-body-fixed-phase-std-link-r1',
        complete=False, failure=None, runner=None, product_builds_executed=False,
        client_executed=False, embedded_enabled=False, compiler_invocations=0,
        started_unix=time.time(), input_source=identity(HERE / 'driver-sources.json'))

    def checkpoint():
        save(output / 'link.json', receipt)

    checkpoint()
    try:
        pins = json.loads((HERE / 'driver-sources.json').read_text())
        require(len(pins) == 9, 'expected four Rust and five frozen Lua files')
        require(all(identity(HERE / name)['sha256'] == row['sha256']
                    and (HERE / name).stat().st_size == row['bytes']
                    for name, row in pins.items()), 'driver source identity differs')
        receipt['sources'] = pins
        executable = Path(shutil.which(str(rustc)) or str(rustc)).resolve()
        version = subprocess.check_output([str(executable), '-vV'], text=True, timeout=30)
        receipt['compiler'] = dict(path=str(executable), version=version)
        require('release: 1.100.0\n' in version
                and 'commit-hash: ' + RUSTC_COMMIT + '\n' in version
                and 'host: x86_64-unknown-linux-gnu\n' in version,
                'compiler does not match the audited normal artifact toolchain')
        forbidden = ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER',
                     'RUSTC_WORKSPACE_WRAPPER')
        receipt['environment'] = {key: os.environ.get(key) for key in forbidden}
        require(all(not value for value in receipt['environment'].values()),
                'unexpected Rust compiler wrapper/flags environment')
        binary = output / 'fixed-phase-client'
        command = [str(executable), '-C', 'opt-level=3', '-C', 'codegen-units=1',
            '-C', 'lto=thin', '-C', 'debuginfo=1', '--edition=2024',
            '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)',
            '--cfg', 'wire_only', str(HERE / 'driver/driver.rs'), '-o', str(binary)]
        receipt['command'] = command
        receipt['compiler_invocations'] = 1
        checkpoint()
        run_owned(command, HERE, output, checkpoint, receipt, time.monotonic() + 600)
        require(all(sha(HERE / name) == row['sha256']
                    and (HERE / name).stat().st_size == row['bytes']
                    for name, row in pins.items()), 'driver source changed during link')
        require(identity(HERE / 'driver-sources.json') == receipt['input_source'],
                'driver-source map changed during link')
        with binary.open('rb') as stream:
            require(stream.read(4) == b'\x7fELF', 'link did not produce an ELF')
        require(os.access(binary, os.X_OK), 'linked client is not executable')
        receipt['binary'] = identity(binary)
        receipt['complete'] = True
        receipt['scope'] = ('One normal rustc std-only client link, no --extern/-L, no Cargo, '
                            'no product rebuild or ELF execution. Original warm main is not called.')
        checkpoint()
        return receipt
    except BaseException as error:
        receipt['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        receipt['ended_unix'] = time.time()
        stage = receipt.get('runner')
        quiet = stage is None or stage.get('quiescent') is True
        receipt['raw_quiescent'] = quiet
        receipt['archive_policy'] = ('all_owned_link_outputs' if quiet
                                    else 'link_receipt_only_cleanup_unproven')
        checkpoint()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--rustc', default='rustc')
    args = parser.parse_args()

    def interrupted(number, _frame):
        raise InterruptedError('link gate interrupted by signal ' + str(number))

    signal.signal(signal.SIGINT, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    result = compile_driver(args.output, args.rustc)
    print(json.dumps(dict(complete=result['complete'], binary=result['binary'],
                          receipt=str(args.output.resolve() / 'link.json')), sort_keys=True))


if __name__ == '__main__':
    main()

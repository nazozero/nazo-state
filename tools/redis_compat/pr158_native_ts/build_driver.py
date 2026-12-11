"""Build the one shared std-only client and retain its exact identity."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    source = Path(__file__).resolve().with_name('driver.rs')
    rustc = os.environ.get('RUSTC', 'rustc')
    compiler = subprocess.check_output([rustc, '-Vv'], text=True)
    command = [rustc, '--edition=2024', '-C', 'opt-level=3', '-C', 'lto=off',
               '-C', 'debuginfo=0', '-C', 'codegen-units=1', '-D', 'warnings',
               str(source), '-o', str(output / 'driver')]
    receipt = dict(schema='pr158.native-ts.wire-build.v1', complete=False,
                   source=str(source), source_sha256=digest(source), rustc=compiler,
                   command=command, environment={k: v for k, v in os.environ.items()
                                                 if k.startswith(('RUST', 'CARGO_PROFILE_'))})
    (output / 'manifest.incomplete.json').write_text(json.dumps(receipt, indent=2) + '\n')
    with (output / 'build.log').open('w') as log:
        subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
    if digest(source) != receipt['source_sha256']:
        raise RuntimeError('client source changed during compilation')
    receipt.update(complete=True, binary=dict(path=str(output / 'driver'),
                                            sha256=digest(output / 'driver')))
    (output / 'manifest.json').write_text(json.dumps(receipt, indent=2) + '\n')
    (output / 'manifest.incomplete.json').unlink()


if __name__ == '__main__':
    main()

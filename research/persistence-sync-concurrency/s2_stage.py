"""Preserve parent output, including historical runners' uncaught failures."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BUILD = HERE / 'evidence/build-epoch-two-v1'


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('stage', choices=['screen', 'diagnostic'])
    stage = ap.parse_args().stage
    baseline = ROOT.parent / 'binaries/baseline-closed'
    candidate = ROOT.parent / 'binaries/epoch-two-closed'
    script = HERE / ('screen.py' if stage == 'screen' else 'observe_sync.py')
    output = HERE / ('evidence/screen-epoch-two-v1' if stage == 'screen' else 'evidence/sync-epoch-two-v1')
    command = [sys.executable, str(script), '--baseline', str(baseline), '--candidate', str(candidate), '--out', str(output)]
    if stage == 'screen':
        command += ['--baseline-source', str(ROOT.with_name('nazo-state-baseline')),
                    '--candidate-source', str(ROOT.with_name('nazo-state-epoch-two'))]
    before = {str(p): sha(p) for p in [baseline, candidate, script]}
    receipt = {'stage': stage, 'argv': command, 'start_ns': time.time_ns(), 'input_sha256': before}
    print('START S2 ' + stage + '; child owns the shared timing lock', flush=True)
    with (BUILD / (stage + '-parent.stdout')).open('x') as out, (BUILD / (stage + '-parent.stderr')).open('x') as err:
        result = subprocess.run(command, cwd=ROOT, stdout=out, stderr=err)
    receipt.update(returncode=result.returncode, end_ns=time.time_ns(),
                   inputs_unchanged=before == {str(p): sha(p) for p in [baseline, candidate, script]})
    (BUILD / (stage + '-parent.json')).write_text(json.dumps(receipt, indent=2))
    print('END S2 ' + stage + ' returncode=' + str(result.returncode), flush=True)
    if result.returncode or not receipt['inputs_unchanged']:
        raise RuntimeError(stage + ' failed or identity changed; all evidence retained without retry')


if __name__ == '__main__':
    main()

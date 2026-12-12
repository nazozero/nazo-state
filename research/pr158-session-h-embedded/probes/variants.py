"""Recreate isolated diagnostic src trees. The variants are alternatives, not a patch stack."""
import hashlib
import shutil
import subprocess as sp
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
A = 'oneguard small_front admission'
TAKE = A + ' handover2 compose'
V = {
    'control3': '', 'smallpatch': 'lean_spans', 'rows': 'scoped_usage',
    'oneguard': 'oneguard', 'front': 'oneguard small_front', 'admit': A,
    'hint': 'hint', 'relay': A + ' docs3',
    'transfer': 'handover', 'lean': 'handover2', 'borrowed': 'handover2 take_inline',
    'isolated': 'handover2 isolate', 'precopy': 'handover2 precopy',
    'prefix': 'handover2 prefix', 'charge': 'handover2 removal',
    'combo': TAKE + ' own_test', 'owned': TAKE + ' admit_take own_test',
    'carry': TAKE + ' admit_take own_test polish',
    'group': TAKE + ' admit_take own_test polish group',
    'spread': TAKE + ' admit_take own_test polish group spread',
    'scan': TAKE + ' admit_take own_test polish group spread scan',
    'ticket': TAKE + ' admit_take own_test polish group spread scan ticket fast_bytes',
    'ledger': TAKE + ' admit_take own_test polish group spread scan ticket fast_bytes ledger',
    'exact': TAKE + ' admit_take own_test removal charge_test',
}

SERVICE_FILE = Path('crates/nazo-state-server/src/memory_controls.rs')

def tree(directory):
    files = {f.relative_to(directory):f.read_bytes() for f in sorted((directory/'src').rglob('*')) if f.is_file()}
    files[SERVICE_FILE] = (directory/SERVICE_FILE).read_bytes()
    return files

def apply(directory, arm):
    before = tree(directory)
    for script in ('live tracked_test '+V[arm]).split():
        sp.run([sys.executable, ROOT/(script+'.py')], cwd=directory, check=True)
    changed = [p for p,b in tree(directory).items() if before.get(p)!=b]
    sp.run(['rustfmt','--edition','2024','--config','skip_children=true',*changed],cwd=directory,check=True)
    return tree(directory)

if __name__=='__main__':
    if sys.argv[1]=='check':
        parent = Path(sys.argv[2]).resolve()
        for arm in V:
            with tempfile.TemporaryDirectory() as tmp:
                d = Path(tmp)
                shutil.copytree(parent/'ship/src',d/'src')
                (d/SERVICE_FILE).parent.mkdir(parents=True)
                shutil.copyfile(parent/'ship'/SERVICE_FILE,d/SERVICE_FILE)
                try:
                    result = apply(d,arm)
                except sp.CalledProcessError:
                    print(arm,'script failed')
                    continue
                expected = tree(parent/arm)
                diff = [str(p) for p in result.keys()|expected.keys() if result.get(p)!=expected.get(p)]
                digest = hashlib.sha256(b''.join(str(p).encode()+b'\0'+b for p,b in result.items())).hexdigest()
                print(arm,digest,','.join(diff) if diff else 'ok')
    else:
        # Must run in an isolated export of bdcbc269 with H1 src.
        apply(Path.cwd(),sys.argv[1])

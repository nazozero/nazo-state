"""Prepare a dedicated af3f425 research checkout with the #73 driver and the strict adapter."""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import tempfile

BASE = 'af3f425c13d345e168eddb91dec60ee53baee237'
COMMENT = 'repos/nazozero/nazo-state/issues/comments/7304074025'
GENERATED = '4c4957a4da710d802f026803c67ba278bd7b98ee8aa98b96bfeba3661bf12a28'
ADAPTED = '182237caa802f44117575065f2c0521b7219dabd87d05bac68dc55d1a36134fa'
GENERATOR = '534862e01ddd67d22bf279901a22b41652de850ff476a5bfb1be2a99606e868d'


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('checkout', type=Path)
    parser.add_argument('--generator', type=Path, help='previously saved gen-open.py from #73')
    args = parser.parse_args()
    repo = args.checkout.resolve()
    head = subprocess.check_output(['git', '-C', repo, 'rev-parse', 'HEAD'], text=True).strip()
    if head != BASE:
        raise SystemExit(f'Expected {BASE}, found {head}')
    generated_dir = repo / 'acceptance/causal_open'
    main_rs = generated_dir / 'main.rs'
    current = digest(main_rs.read_bytes()) if main_rs.exists() else None
    if current == ADAPTED:
        return
    if current != GENERATED:
        if generated_dir.exists():
            raise SystemExit('Another causal_open checkout exists; use a fresh research worktree')
        if args.generator:
            generator = args.generator.read_bytes()
        else:
            body = subprocess.check_output(['gh', 'api', COMMENT, '--jq', '.body'], text=True)
            match = re.search(r'### gen-open.py\n\n```python\n(.*?)\n```', body, re.S)
            if not match:
                raise SystemExit('Cannot extract #73 gen-open.py')
            generator = (match[1] + '\n').encode()
        if digest(generator) != GENERATOR:
            raise SystemExit('Unexpected #73 generator checksum')
        with tempfile.TemporaryDirectory() as build_root:
            base = Path(build_root)
            (base / 'src').symlink_to(repo, target_is_directory=True)
            stage = base / 'causal'
            stage.mkdir()
            script = stage / 'gen-open.py'
            script.write_bytes(generator)
            subprocess.run(['python3', script], check=True)
    if digest(main_rs.read_bytes()) != GENERATED:
        raise SystemExit('Unexpected generated #73 driver')
    patch = Path(__file__).resolve().with_name('strict-open.patch')
    subprocess.run(['git', 'apply', '--check', patch], cwd=repo, check=True)
    subprocess.run(['git', 'apply', patch], cwd=repo, check=True)
    if digest(main_rs.read_bytes()) != ADAPTED:
        raise SystemExit('Unexpected adapted source checksum')


if __name__ == '__main__':
    main()

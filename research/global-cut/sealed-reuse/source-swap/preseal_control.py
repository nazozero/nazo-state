"""Data-integrity controls on two disposable F3 databases, before and after root binding."""
import hashlib
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile


def run(driver, *args, lines=None, expected=0):
    p = subprocess.run([driver, *map(str, args)], input=lines, text=True,
                       capture_output=True, timeout=20)
    if expected is not None and p.returncode != expected:
        raise RuntimeError((p.args, p.returncode, p.stdout, p.stderr))
    return p


def read_line(p):
    if not select.select([p.stdout], [], [], 15)[0]:
        raise TimeoutError('F3 session did not reply')
    return p.stdout.readline().strip()


def main(driver):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        layout = {}
        for tag in [1, 3]:
            live = root / f'live-{tag}'
            archive = root / f'archive-{tag}'
            saved = run(driver, 'session', live, archive, lines=f'rotate 10\nset {tag}\nsave\nquit\n')
            assert 'SAVED [4, 4]' in saved.stdout
            run(driver, 'check', root / f'initial-{tag}', archive, tag, 10)
            layout[tag] = (live, archive)
        live, archive = layout[1]
        # A real Engine is already open and has recovered the original values.
        p = subprocess.Popen([driver, 'session', live, archive], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            assert read_line(p) == 'OPEN'
            old = []
            for shard in [0, 1]:
                target, = (live / f'shard-{shard}').glob('wal.*')
                source = layout[3][0] / target.relative_to(live)
                before, donor = target.read_bytes(), source.read_bytes()
                assert len(donor) == len(before) and before != donor
                old.append({'shard': shard, 'bytes': len(before), 'writer_sha256': hashlib.sha256(before).hexdigest(),
                            'donor_sha256': hashlib.sha256(donor).hexdigest()})
                with target.open('r+b') as f:
                    f.write(donor)
                    f.flush()
                    os.fsync(f.fileno())
            # Previous independent archived bytes remain valid before publication.
            run(driver, 'check', root / 'prior', archive, 1, 10)
            p.stdin.write('save\n'); p.stdin.flush()
            ack = read_line(p)
            assert ack == 'SAVED [4, 4]', ack
            p.stdin.write('quit\n'); p.stdin.flush()
            assert p.wait(timeout=15) == 0
        finally:
            if p.poll() is None:
                p.kill(); p.wait()
        original = run(driver, 'check', root / 'original', archive, 1, 10, expected=None)
        assert original.returncode and 'wrong for generation' in original.stderr
        run(driver, 'check', root / 'donor', archive, 3, 10)
        print(json.dumps({'case': 'both_live_WALs_substituted_after_open_before_next_save', 'runtime':'580dcb8f8f8501691c8f93a19f308598486e5686', 'binary_sha256': hashlib.sha256(Path(driver).read_bytes()).hexdigest(), 'previous_root_correct_before_publication': True,'new_ack': ack, 'original_values_recovered': False, 'donor_values_recovered': True, 'objects': old}, indent=2))

if __name__ == '__main__':
    main(str(Path(sys.argv[1]).resolve()))

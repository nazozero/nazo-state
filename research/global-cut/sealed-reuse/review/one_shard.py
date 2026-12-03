"""Check a single misdirected WAL after live recovery and before the next save."""
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "source-swap"))
from preseal_control import read_line, run


def shard_files(live, shard):
    return {p.name: p.read_bytes() for p in (live / f"shard-{shard}").iterdir() if p.is_file()}


def check(root, driver):
    for tag in (1, 3):
        live, archive = root / f"live{tag}", root / f"archive{tag}"
        run(driver, "session", live, archive, lines=f"rotate 10\nset {tag}\nsave\nquit\n")
        run(driver, "check", root / f"reference{tag}", archive, tag, 10)
    live, archive = root / "live1", root / "archive1"
    with subprocess.Popen([driver, "session", live, archive], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as session:
        try:
            assert read_line(session) == "OPEN"
            wal, = (live / "shard-0").glob("wal.*")
            donor = (root / "live3" / wal.relative_to(live)).read_bytes()
            assert len(donor) == wal.stat().st_size == 167 and donor != wal.read_bytes()
            with wal.open("r+b") as target:
                target.write(donor)
                target.flush()
                os.fsync(target.fileno())
            output, error = session.communicate("save\nquit\n", timeout=15)
            assert session.returncode == 0 and "SAVED [4, 4]" in output, (output, error)
        finally:
            if session.poll() is None:
                session.kill()

    restored = root / "mixed"
    probe = run(driver, "check", restored, archive, 1, 10, expected=None)
    assert probe.returncode != 0 and "shard 0 key always wrong" in probe.stderr
    for shard, expected, other in ((0, 3, 1), (1, 1, 3)):
        actual = shard_files(restored, shard)
        assert actual == shard_files(root / f"reference{expected}", shard)
        assert actual != shard_files(root / f"reference{other}", shard)
    print(json.dumps(dict(case="one_live_WAL_substituted_after_open", bytes=len(donor),
                          ack=output.strip(), recovered_shard_tags=[3, 1])))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory), str(Path(sys.argv[1]).resolve()))

"""Mix up a valid same-shape segment from a second independently generated store."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("driver", type=Path)
p.add_argument("--fixed", action="store_true")
a = p.parse_args()
driver = str(a.driver.resolve())

with tempfile.TemporaryDirectory(prefix="nazo-checkpoint-wal-swap-") as tmp:
    root = Path(tmp)
    for tag in (1, 3):
        archive = root / f"archive-{tag}"
        live = root / f"live-{tag}"
        run = subprocess.run([driver, "session", live, archive],
                             input=f"rotate 10\nset {tag}\nsave\nquit\n", text=True,
                             check=True, capture_output=True, timeout=12)
        assert "SAVED [4, 4]" in run.stdout
        subprocess.run([driver, "check", root / f"check-{tag}", archive, str(tag), "10"],
                       check=True, timeout=15)
    archive = root / "archive-1"
    other = root / "archive-3"
    wal, = (archive / "image.1/shard-0").glob("wal.*")
    donor = other / wal.relative_to(archive)
    assert donor.read_bytes() != wal.read_bytes() and wal.stat().st_size == donor.stat().st_size
    same_selector = (archive / "epoch.root").read_bytes() == (other / "epoch.root").read_bytes()
    shutil.copyfile(donor, wal)
    probed = subprocess.run([driver, "reject", root / "restored", archive],
                            text=True, capture_output=True, timeout=15)
    print(json.dumps(dict(case="valid_wal_from_independent_same_shape_checkpoint",
        cuts=[4, 4], donor_tag=3, archive_tag=1, bytes=wal.stat().st_size, wal_shard=0,
        selectors_byte_identical=same_selector, rejected=(probed.returncode == 0),
        stdout=probed.stdout.strip(), stderr=probed.stderr.strip()), sort_keys=True))
    if a.fixed:
        assert probed.returncode == 0

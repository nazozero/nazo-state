"""Losslessly archive recorded intervals per trial; check bytes against all raw inputs."""
import gzip
import io
from pathlib import Path
import shutil
import sys
import tarfile

src, dst = map(Path,sys.argv[1:])
dst.mkdir(parents=True, exist_ok=False)
for f in src.glob("*"):
    if f.suffix in (".csv", ".json"):
        shutil.copyfile(f, dst / f.name)
for rep in sorted({p.name.split("-")[0] for p in src.glob("*.bin.gz")}):
    samples = {p.stem:gzip.decompress(p.read_bytes()) for p in sorted(src.glob(f"{rep}-*.bin.gz"))}
    assert len(samples) == 8
    target = dst / f"samples-{rep}.tar.xz"
    with tarfile.open(target, "w:xz", preset=4) as out:
        for name,data in samples.items():
            entry = tarfile.TarInfo(name); entry.size = len(data)
            out.addfile(entry, io.BytesIO(data))
    with tarfile.open(target, "r:xz") as check:
        assert set(check.getnames()) == set(samples)
        assert all(check.extractfile(name).read() == data for name,data in samples.items())

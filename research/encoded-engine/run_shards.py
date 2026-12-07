"""Build one public ShardState consumer against both roots; run balanced, fresh processes."""
import csv
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

here = Path(__file__).resolve().parent
with TemporaryDirectory(dir=os.environ.get("NAZO_BENCH_WORK")) as tmp:
    work = Path(tmp)
    executables = {}
    for arm, checkout in zip(("main", "candidate"), sys.argv[1:3], strict=True):
        pkg = work / arm
        (pkg / "src").mkdir(parents=True)
        (pkg / "src/main.rs").write_bytes((here / "shards.rs").read_bytes())
        (pkg / "Cargo.toml").write_text(
            '[package]\nname="shards-probe"\nversion="0.1.0"\nedition="2024"\n'
            '[dependencies]\nnazo-state={path="' + str(Path(checkout).resolve())
            + '",features=["sharded-bytes"]}\n[profile.release]\nlto="thin"\ncodegen-units=1\n'
        )
        # Resolve to the very same registry versions as the tested repository.
        (pkg / "Cargo.lock").write_bytes((Path(checkout) / "Cargo.lock").read_bytes())
        subprocess.run(["cargo", "build", "--offline", "--release"], cwd=pkg, check=True,
                       env={**os.environ, "CARGO_TARGET_DIR": str(pkg / "target")})
        executables[arm] = pkg / "target/release/shards-probe"
    with Path(sys.argv[3]).open("w") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["round","arm","keys","key_bytes","value_bytes","pss_delta_kib","fill_ns",
                    "snapshot_and_check_ns","aliased_values"])
        for n,k,v in [(262144,8,8), (65536,64,64), (8192,4096,8), (128,131071,1), (2048,8,16384)]:
            for r in range(6):
                for arm in (("main","candidate") if r%2 == 0 else ("candidate","main")):
                    row = subprocess.check_output([executables[arm],str(n),str(k),str(v)],text=True)
                    w.writerow([r+1,arm,*row.strip().split(",")])
                    f.flush()

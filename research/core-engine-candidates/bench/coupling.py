"""Build the engine layouts, run isolated paired processes, emit raw and median CSV."""
import argparse
import csv
import itertools
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import tempfile

bench = Path(__file__).resolve().parent
engine = bench.parent
fields = ("dataset pattern cuts keys updates samples patch_p99_ns foreground_wall_ns "
          "foreground_cpu_ns capture_ns release_ns full_lifecycle_wall_ns full_lifecycle_cpu_ns "
          "empty_kib loaded_kib sampled_peak_kib retained_kib after_snapshot_release_kib after_engine_drop_kib "
          "patch_p999_ns patch_max_ns").split()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    args.output.mkdir(parents=True, exist_ok=True)
    groups = {}
    layouts = ("radix", "hash-pages", "packed-cells", "flat-cells", "owned-root", "extent-cells")
    with tempfile.TemporaryDirectory() as folder:
        tmp = Path(folder)
        (tmp / "src").mkdir()
        shutil.copyfile(bench / "coupling.rs", tmp / "src/main.rs")
        (tmp / "Cargo.toml").write_text(
            '[package]\nname="nazo-coupling-probe"\nversion="0.0.0"\nedition="2024"\n[workspace]\n'
            '[dependencies.nazo-core-candidate]\npath=' + json.dumps(str(engine)) +
            '\n[features]\nhash-pages=["nazo-core-candidate/hash-pages"]\n'
            'packed-cells=["nazo-core-candidate/packed-cells"]\nflat-cells=["nazo-core-candidate/flat-cells"]\nowned-root=["nazo-core-candidate/owned-root"]\nextent-cells=["nazo-core-candidate/extent-cells"]\n'
        )
        if (engine / "Cargo.lock").exists():
            shutil.copyfile(engine / "Cargo.lock", tmp / "Cargo.lock")
        for layout in layouts:
            opts = [] if layout == "radix" else ["--features", layout]
            subprocess.run(["cargo", "build", "--release", "--manifest-path", tmp / "Cargo.toml",
                            "--target-dir", tmp / "target", *opts], cwd=engine, check=True)
            shutil.copyfile(tmp / "target/release/nazo-coupling-probe", tmp / layout)
            (tmp / layout).chmod(0o755)
        output = args.output / "snapshot-coupling-raw.csv"
        with output.open("w", newline="") as f:
            raw = csv.writer(f)
            raw.writerow(["round","layout",*fields])
            for run in range(args.rounds):
                rng = random.Random(0xc07 + run)
                scenarios = list(itertools.product(("mixed", "blob"), ("hot", "distributed")))
                rng.shuffle(scenarios)
                for dataset, pattern in scenarios:
                    pair = list(itertools.product(layouts,(0,1,4)))
                    rng.shuffle(pair)
                    for layout, cuts in pair:
                        proc = subprocess.run([tmp / layout,dataset,pattern,str(cuts)],
                                              check=True,capture_output=True,text=True)
                        values = next(csv.reader([proc.stdout.strip()]))
                        assert values[:3] == [dataset,pattern,str(cuts)] and len(values) == len(fields), values
                        raw.writerow([run,layout,*values])
                        f.flush()
                        groups.setdefault((layout,dataset,pattern,cuts),[]).append(
                            dict(zip(fields[3:],map(int,values[3:])))
                        )
    summary = args.output / "snapshot-coupling-median.csv"
    with summary.open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["layout","dataset","pattern","cuts","rounds",*fields[3:],
                         "peak_above_loaded_kib","retained_above_loaded_kib","released_above_loaded_kib"])
        for key, records in sorted(groups.items()):
            med = lambda field: statistics.median(row[field] for row in records)
            delta = lambda field: statistics.median(row[field]-row["loaded_kib"] for row in records)
            writer.writerow([*key,len(records),*(med(x) for x in fields[3:]),delta("sampled_peak_kib"),
                             delta("retained_kib"),delta("after_snapshot_release_kib")])
    print(summary.read_text(),end="",flush=True)
    github_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if github_summary:
        with open(github_summary, "a") as f:
            f.write("\n### Snapshot and value ownership coupling\n\n")
            f.write("\n| Layout | Dataset | Access | Cuts | Patch P99 ns | Foreground ms | Lifecycle ms | Retained above loaded MiB | After release above loaded MiB |\n")
            f.write("|---|---|---|---:|---:|---:|---:|---:|---:|\n")
            with summary.open() as src:
                for row in csv.DictReader(src):
                    f.write("| {layout} | {dataset} | {pattern} | {cuts} | {patch_p99_ns} | ".format(**row))
                    times = [float(row[x])/1e6 for x in ("foreground_wall_ns","full_lifecycle_wall_ns")]
                    mem = [float(row[x])/1024 for x in ("retained_above_loaded_kib","released_above_loaded_kib")]
                    f.write(" | ".join(f"{value:.2f}" for value in times+mem)+" |\n")

if __name__ == "__main__":
    main()

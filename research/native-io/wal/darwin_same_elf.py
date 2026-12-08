"""Same-executable comparison of split and gather in the Darwin service, with separate path-count qualification."""
from itertools import permutations, product
from pathlib import Path
import json
import random
import shutil
import subprocess as sp
import tempfile
from unittest.mock import patch

from darwin_tcp import digest, durable, git, run
from compare import env

COUNTERS = ("split_frames", "gather_frames", "ordered_groups", "group_frames", "group_writev_calls", "sync_barriers")
# Calibration only. Write cumulative counts at successful barriers before returning ACK.
COUNTER_CODE = """
static PATH_COUNTS: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];
fn count_path(slot: usize, n: usize) {
    PATH_COUNTS[slot].fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
}
fn log_paths() {
    count_path(5, 1);
    eprintln!("WAL_PATHS {:?}", PATH_COUNTS.each_ref().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)));
}
"""

def replace(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"source changed at {old!r}")
    return text.replace(old, new)

def select_source(text):
    text = replace(text, "const MAGIC:", "static STUDY_GATHER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);\nconst MAGIC:")
    text = replace(text, "        let directory = open_directory(&path)?;", '''        let gather = match std::env::var("NAZO_WAL_SUBMIT").as_deref() {
            Ok("gather") => true, Ok("split") => false, other => panic!("invalid submission policy: {other:?}"),
        };
        STUDY_GATHER.store(gather, std::sync::atomic::Ordering::Relaxed);
        let directory = open_directory(&path)?;''')
    return replace(text, 'SYNC && !cfg!(target_os = "macos")',
                   'SYNC && !STUDY_GATHER.load(std::sync::atomic::Ordering::Relaxed)')

def calibration_source(text):
    text = replace(text, "static STUDY_GATHER:", COUNTER_CODE + "\nstatic STUDY_GATHER:")
    text = replace(text, "        file.write_all(&frame_header(payload))?;\n        file.write_all(payload)",
                   "        count_path(0, 1);\n        file.write_all(&frame_header(payload))?;\n        file.write_all(payload)")
    text = replace(text, "        write_pair(file, &frame_header(payload), payload)",
                   "        if SYNC { count_path(1, 1); }\n        write_pair(file, &frame_header(payload), payload)")
    text = replace(text, "                    write_group(file, frames.iter())?;",
                   "                    count_path(2, 1); count_path(3, frames.len());\n                    write_group(file, frames.iter())?;")
    text = replace(text, "            match file.write_vectored(rest) {",
                   "            count_path(4, 1);\n            match file.write_vectored(rest) {")
    return replace(text, "        if SYNC {\n            self.file.sync_data()?;",
                   "        if SYNC {\n            self.file.sync_data()?;\n            log_paths();")

def main(tmp):
    source = git(run.ROOT, "rev-parse", "HEAD")
    tree = tmp / "source"
    sp.run(["git", "clone", "-q", "--shared", "--no-checkout", run.ROOT, tree], check=True)
    git(tree, "checkout", "-q", "--detach", source)
    journal = tree / "src/journal.rs"
    selected = select_source(journal.read_text())
    for label, code in (("timing", selected), ("counts", calibration_source(selected))):
        journal.write_text(code)
        built = run.build(tree, tmp / "build", "server", label)
        shutil.copy2(built, tmp / label)
    run.record(source=source, timing_sha256=digest(tmp/"timing"), calibration_sha256=digest(tmp/"counts"))
    for mode, depth in product(("split", "gather"), (1, 16)):
        with tempfile.TemporaryDirectory(dir=tmp) as stage:
            work = Path(stage)
            label = f"counts-{mode}-p{depth}"
            logfile = run.OUT / f"{label}-service.log"
            offset = logfile.stat().st_size if logfile.exists() else 0
            with env(NAZO_WAL_SUBMIT=mode), patch.object(run, "record") as record:
                durable(tmp / "counts", label, work, "sync", depth, -1)
            row = record.call_args.kwargs
            with logfile.open("rb") as log:
                log.seek(offset)
                marks = [line[10:] for line in log if line.startswith(b"WAL_PATHS ")]
            values = dict(zip(COUNTERS, json.loads(marks[-1]), strict=True))
            assert len(marks) == values["sync_barriers"]
            assert row["verified_keys"] == 32 and row["count"] == (768 if depth == 1 else 2560)
            assert values["sync_barriers"] > 0 and values["split_frames" if mode == "gather" else "gather_frames"] == 0
            assert values[mode + "_frames"] + values["group_frames"] > 0
            if depth == 1: assert values[mode + "_frames"] > 0
            run.record(calibration=mode, depth=depth, commands=row["count"], verified_keys=row["verified_keys"], **values)

    # Balance first/middle/last positions exactly at each depth on the integrated tree.
    # Store the full per-batch population size; the counter build never enters timing.
    orders = list(permutations(("split", "gather", "repeat")))
    random.Random(152151).shuffle(orders)
    for block, order in enumerate(orders):
        for depth in ((1, 16) if block % 2 == 0 else (16, 1)):
            for arm in order:
                with tempfile.TemporaryDirectory(dir=tmp) as stage, env(NAZO_WAL_SUBMIT="gather" if arm == "gather" else "split"):
                    durable(tmp / "timing", arm, Path(stage), "sync", depth, block,
                            groups=2048 if depth == 1 else 1024)

if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        main(Path(tmp))

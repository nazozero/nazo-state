#!/usr/bin/env python3
"""Validate snapshot tests in disposable copies. Invoke with the candidate checkout path."""
import argparse
import difflib
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise RuntimeError(f"candidate text no longer matches uniquely: {old!r}")
    return source.replace(old, new)


def per_key_clock(source):
    source = replace_once(source, "key: &Q, now: &mut Option<Instant>",
                          "key: &Q, _now: &mut Option<Instant>")
    return replace_once(source, "*now.get_or_insert_with(Instant::now) < deadline",
                        "Instant::now() < deadline")


def early_pair_clock(source):
    source = replace_once(source, "                let mut now = None;\n                return Ok(read(&[",
                          "                return Ok(read(&[")
    before = "                let low = self.shards[ia.min(ib)].0.read();"
    return replace_once(source, before, "                let mut now = Some(Instant::now());\n" + before)


def early_general_clock(source):
    before_lookup = "        for (slot, group) in guards.iter().zip(groups()) {"
    source = replace_once(source, "        let mut now = None;\n" + before_lookup, before_lookup)
    before_guards = "        let mut guards = [const { None }; MAX_READ_KEYS];"
    return replace_once(source, before_guards,
                        "        let mut now = Some(Instant::now());\n" + before_guards)


def remove_health(source):
    around_final_check = (
        ".map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))??;\n"
        "        self.healthy()?;\n        Ok(result)"
    )
    return replace_once(source, around_final_check,
                        around_final_check.replace("        self.healthy()?;\n", ""))


def forward_expansion(source):
    return replace_once(source, "for i in (1..keys.len()).rev() {", "for i in 1..keys.len() {")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("--cpu", type=int, help="Linux logical CPU to use")
    parser.add_argument("--target-dir", type=Path, help="optional reusable Cargo target directory")
    args = parser.parse_args()
    repo = args.repo.resolve()
    if args.cpu is not None:
        os.sched_setaffinity(0, {args.cpu})
    print("logical CPUs:", sorted(os.sched_getaffinity(0)), flush=True)
    subprocess.run(["rustc", "+1.100.0", "-Vv"], check=True)
    cases = [
        ("per-key-clock", "store.rs", per_key_clock,
         "records_with_equal_exclusive_deadlines_cannot_split_during_lookup"),
        ("per-key-clock-general", "store.rs", per_key_clock,
         "general_read_equal_exclusive_deadlines_cannot_split_during_lookup"),
        ("clock-before-locks-general", "store.rs", early_general_clock,
         "general_read_after_waiting_for_writer_cannot_revive_older_ttl_state"),
        ("clock-before-locks-pair", "store.rs", early_pair_clock,
         "comparison_after_waiting_for_writer_cannot_revive_older_ttl_state"),
        ("omit-final-health", "durable.rs", remove_health,
         "sync_borrows_skip_journal_writes_and_respect_failure_and_reopen"),
        ("forward-expansion", "store.rs", forward_expansion,
         "duplicate_runs_hash_and_lookup_once_per_distinct_key_then_expand_in_original_order"),
    ]
    with tempfile.TemporaryDirectory(prefix="nazo-read-many-controls-") as temp:
        work = Path(temp) / "candidate"
        work.mkdir()
        for file in ["Cargo.toml", "Cargo.lock", "README.md", "rust-toolchain.toml"]:
            shutil.copyfile(repo / file, work / file)
        shutil.copytree(repo / "src", work / "src")
        (work / "tests").mkdir()
        shutil.copyfile(repo / "tests/read_many.rs", work / "tests/read_many.rs")
        target_dir = (args.target_dir or (Path(temp) / "target")).resolve()
        for name, file, mutate, test in cases:
            path = work / "src" / file
            original = (repo / "src" / file).read_text()
            modified = mutate(original)
            path.write_text(modified)
            diff = difflib.unified_diff(original.splitlines(True), modified.splitlines(True),
                                        fromfile=f"candidate/src/{file}", tofile=f"{name}/src/{file}")
            print(f"\n{name}\n" + "".join(diff), flush=True)
            command = ["cargo", "+1.100.0", "test", "--offline", "--locked", "--manifest-path",
                       str(work / "Cargo.toml"), "--features", "persistence", "--test", "read_many",
                       "--target-dir", str(target_dir), test, "--", "--exact"]
            print(shlex.join(command), flush=True)
            result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            print(result.stdout, end="", flush=True)
            if result.returncode != 101 or f"test {test} ... FAILED" not in result.stdout:
                raise RuntimeError(f"{name}: expected targeted assertion failure")
            path.write_text(original)
        print(f"All {len(cases)} targeted negative controls fired.")


if __name__ == "__main__":
    main()

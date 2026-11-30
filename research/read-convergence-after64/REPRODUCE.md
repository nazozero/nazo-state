# Reproduce the post-#64 read study

The production subject is always PR #63 commit
`af3f425c13d345e168eddb91dec60ee53baee237`. This research branch adds diagnostic
programs, scripts and evidence; it does not optimize or replace production code.

## Toolchain and builds

Use Rust 1.100.0 (not a floating stable toolchain), Linux x86-64, Python 3,
`taskset`, `flock`, and a C linker. Preserve the lockfiles. The active acceptance
dependencies are the official registry releases, including Kevy Embedded 7.0.0.

```sh
rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked --manifest-path acceptance/Cargo.toml \
  --bin acceptance-closed --target-dir /tmp/nazo-read-build
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked \
  --manifest-path research/read-convergence-after64/counts/Cargo.toml \
  --target-dir /tmp/nazo-read-build
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked \
  --manifest-path research/read-convergence-after64/prepared/Cargo.toml \
  --target-dir /tmp/nazo-read-build
```

Actual execution used ThinLTO and one codegen unit for acceptance and prepared,
default target ISA, and the exact commands/ELF hashes recorded in the evidence.
The counts crate is non-timed and its code-generation profile is irrelevant to
its structural assertions. Do not report its execution time as a performance
comparison.

## Qualification

Select CPU numbers according to the new machine and record the change. The
recorded local experiment used logical CPU 0 for one caller and a process
allowlist of 0-3 for four callers; physical topology was unavailable. The
prepared panel uses CPU 0. All runs and compilations must use a common lock
with other cooperating research processes. A lock does not certify host
exclusivity or exclude hidden scheduler/cgroup effects.

On the recorded local machine, hardware PMU events were unavailable (ENOENT),
software task-clock worked, and sysfs topology/cgroup views were absent. Do not
replace those unknowns with a claim of dedicated cores or cache-miss attribution.

## Execute once into fresh directories

```sh
flock /tmp/nazo-state-round5-timing.lock /tmp/nazo-read-build/release/read-path-counts \
  --keys 65536 --payload 64 > counts.ndjson
python3 research/read-convergence-after64/run_reads.py \
  --binary /tmp/nazo-read-build/release/acceptance-closed --output /tmp/new-read-study
python3 research/read-convergence-after64/run_prepared.py \
  --binary /tmp/nazo-read-build/release/nazo-prepared-lifecycle --output /tmp/new-prepared-study
```

The scripts reject existing plans. They preserve stdout, stderr, commands,
process identity, timestamps and failure status. Do not overwrite or rerun
failed/unfavorable IDs to improve a ranking. `run_reads.py` has 60 fixed
throughput processes; `run_prepared.py` has 100 processes in 20 preselected cells.
Each independent prepared PID contains balanced repeated phases, not extra
independent repetitions. Every lifecycle rebuilds and drops handles.

Both runners use the common lock internally. They may interleave with each
other or another cooperating study, but their measured processes must never
overlap. The raw receipts preserve actual execution order. Keep the request
seed fixed within a paired repetition; do not replace `RandomState` with a
fixed weak hasher to control its private random seed.

## Analyze recorded evidence

The defaults of the analyzer address `evidence/local-reads` and
`evidence/local-prepared` beside the scripts. Its help lists alternate input
directories. From the study directory, verify and extract the retained files:

```sh
cd research/read-convergence-after64
sha256sum -c SHA256SUMS
tar -xJf evidence/local-evidence.tar.xz -C evidence
tar -xJf evidence/measured-binaries.tar.xz -C evidence
mkdir -p inherited/results inherited/methods
tar -xJf inherited/CNB64-results.tar.xz -C inherited/results
tar -xzf inherited/CNB64-methods.tar.gz -C inherited/methods
python3 inherited/recheck_cnb64.py
tar -xJf inherited/s-review-evidence.tar.xz -C inherited
tar -xJf inherited/s2-review-evidence.tar.xz -C inherited
cd ../..
```

`ARTIFACTS.json` records the SHA-256 and size of every archive and each regular
member. The measured ELF archive preserves the actual unstripped executables,
not newly rebuilt replacements. Their individual hashes also appear in
`evidence/build-receipt.json`. The separately built but unused observer ELF is
not included and is not claimed as new measured evidence. Extracted raw copies
are ignored by Git because their exact committed archives remain the source
of record; the full-tree manifest still covers those archives and summaries.

```sh
python3 research/read-convergence-after64/analyze_local.py --help
taskset -c 8 flock /tmp/nazo-state-round5-timing.lock \
  python3 research/read-convergence-after64/analyze_local.py
```

The independent analyzer verifies plan IDs, configuration, source/ELF identity
when present, checksums reconstructed from the payload algorithm, complete
oracles, CPU windows, all phases, independent PID counts and the >=50 ms phase
qualification. Unavailable local original binary paths are explicitly reported;
matching SHA is required when the binary exists. It does not silently pool
different query types, timing passes or machines.

The original prepared collector session disappeared after 95 complete results.
`INTERRUPTION.json` preserves the unknown original attempt 96 and the absence
of results for the tail. `continue_prepared.py` collected only those five IDs,
in original order and without repeating any existing observation. Do not run
that one-off continuation against a fresh experiment; it deliberately requires
the exact historical 95-result prefix. The final analyzer validates its identity
and emits the four-original-versus-five-total sensitivity table.

The preparation result uses full 64-byte payload consumption and Vec keys.
The official-read adapter uses its published array keys and fingerprint
consumption with a complete final oracle. These workloads have separate
identities. Preparation is not a replacement for ordinary Nazo/Kevy ranking.

## Frozen source checks and earlier evidence

`verify_inputs.py` checks the original 107 input files against the manifest in
the pinned Git commit, then verifies bytes of all active x86-64 dependency
archives against the official lock checksums. It needs `CARGO_HOME` pointing to
the Cargo registry cache and `READ_BUILD_DIR` to the measured build directory.
This differs from checking the entire current research branch: the latter also
contains new diagnostic/evidence files and has its own full-tree inventory.

For #64, retrieve the complete comments, decode both published packages and
check the SHA-256 in the main report, or use the unchanged packages retained
here. `inherited/recheck_cnb64.py` verifies the published projections and writes
`inherited/read-recheck.json`; the inherited reviewed copy is named
`inherited/cnb64-read-recheck.json`. Missing original CNB HDR/trace/ELF material
remains missing; do not call this a revalidation of unavailable originals.

The retained S archives are independently checked snapshots of completed S1/S2
evidence, not a production patch. Their reports
describe exactly which source, raw results, receipts and fault logs were copied.
No new S benchmark must be run to reproduce the recorded rejection decision.

After checking out S's fixed research commit
`83c20d4ec35ec9aa86bb55a57e8fddd558936b3b` and unpacking its evidence,
the retained independent tail auditor can be run against that checkout. Use a
fresh output directory; the auditor rejects an existing output and never runs
an engine. Historical source/ELF paths that are unavailable on another machine
remain explicitly unavailable, while all retained receipts and populations are
still checked:

```sh
python3 research/read-convergence-after64/inherited/audit_tail_final.py \
  --base /path/to/S-checkout/research/persistence-sync-concurrency \
  --output /tmp/new-S-tail-audit
```

# Research recovery

Issue: [#34](https://github.com/nazozero/nazo-state/issues/34).
Branch: `research/34-cache-line-orbits`. Work is confined to this research
directory. Production source and main are unchanged.

## Immutable inputs and executed toolchain

- Production baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Issue #26 family: `9ab062fb5cf074a67ec35a49772ce7c636f48e9d`.
- Issue #28 identity/Graver evidence: `16a49082ccec43d00c354bae1e640487ecfb5a52`.
- Exact Rust: **1.100.0**, Edition **2024**, rustc commit
  `0ef1bc386059596dada8fb65b50425aab2ea637a`.
- C3 corrected source: `01fcd51f4ba5439d2ee532cbad2cbc0be26fcf3a`.
- C5 compact/query source: `374bf7acaf5e5fa81a69294442eda2a94e32c712`.
- C6 memory source: `1f5f65ca04cfc2580a577368685c71747a0a9521`.
- C7 region-certificate source: `0c6057c428bca5b2f1287e94f9c40e40398bd5cd`.
- C8 equivalent-getter source: `5d33bd54772429db84bc8147a2b4e120637f46f1`.
- C8b complete native result: `1dfcf3a361ef5cab466605ffffdc5b47873c6a72`.
- C8c complete all-round evidence and gates: `217b5d7823118ac3e59d7ba0e3f488cd86907975`.

The production Cargo minimum is deliberately unchanged from the baseline.
The standalone research Cargo workspace and rust-toolchain pin govern these
experiments. Current source is not a substitute for an older timing's frozen
source; check out the stated SHA to reproduce that binary.

## Completed evidence

- Conditional region-metric identity shortcuts and bounded typed-cell support,
  plus unequal-inline-weight and fixed-K finder counterexamples.
- Dense/compact/query-local implementations of the inherited 79-state family;
  finite controller verification and native lifetime tests.
- Corrected generic and exact-word measurements from small working sets to
  4,194,304 generic keys and 8,388,608 exact integer keys. C2 dictionary timings
  remain historical because they predate the full-cycle miss fix.
- Same-RwLock and immutable-Arc observations at 1/4/8 guest threads, explicitly
  different contracts; no new native publication protocol.
- Eight independent memory lifecycle processes at 131,072 and 1,048,576
  variable-sized keys, including address and exact destructor checks.
- A full-key region-certificate family, exact owning map, same-layout side
  control, 31 passing library tests, warning-clean all-target Clippy, and
  separate default/native five-control smokes.
- New family closure and restricted endpoint optimality; quotient reachability
  is distinguished from incomplete full-field-image reachability.
- C7 complete update matrix, with five structures occupying all five order
  positions at 8,388,608 keys. C8 read-only matrices at both default and native
  compilation targets, each five-round balanced at small and large sizes.
- 27 accepted datasets and 3,441 raw rows, including 48 memory lifecycle
  snapshots. All CSV hashes, complete timing rounds, C7/C8 Cartesian coverage
  and structure rotation, applicable checksums, stable-tier address checks,
  final increments and destructor counts are checked by `measurement/summarize.py`.
- An exact successful-query exposure decomposition: 416,073 / 8,388,608
  logical certificate reads on average for the preallocated complete-set
  trace. This is not a wall-time speedup ceiling or speculative-load count.
- Stable native virtual-page occupancy and conditional physical-frame bounds,
  with a page-alias counterexample and prior-art attribution to Mesh.

The scientific conclusions remain local/conditional. Global routing uses the
declared control fixture, can scan a full circle and can update many crossing
counters. No general optimum, general performance victory or world priority
has been established. See `HARDWARE_LOG.md` for negative results.

## Measurement state and reproduction

All declared C3/C5/C7/C8, line calibration, contention and memory lifecycle
runs are complete. There is no running benchmark, build or test at this
checkpoint. No background continuation is implied. See `REPORT.zh_CN.md` for
the complete readout and `results/summary.json` for all-round summaries.

Only runs recorded with exit=0 and a matching CSV hash in their manifest are
accepted. A partial or unbound CSV is not a completed result. Keep timed
subprocesses serial and other workers idle. The archived runners intentionally
bind their original source and, where specified, binary hashes; they are not
portable scripts that may silently overwrite evidence with a different build.

To inspect and build the latest measured C8 source, use a separate checkout at
its exact SHA. From that checkout's repository root with Rust installed:

```sh
cargo +1.100.0 test --manifest-path research/cache-line-orbits/prototype/Cargo.toml --offline --lib
cargo +1.100.0 clippy --manifest-path research/cache-line-orbits/prototype/Cargo.toml --offline --all-targets -- -D warnings
env -u RUSTFLAGS cargo +1.100.0 build --manifest-path research/cache-line-orbits/prototype/Cargo.toml --offline --release --bin word_bench
env RUSTFLAGS='-C target-cpu=native' CARGO_TARGET_DIR=research/cache-line-orbits/prototype/target/c8-native cargo +1.100.0 build --manifest-path research/cache-line-orbits/prototype/Cargo.toml --offline --release --bin word_bench
```

Omit `--offline` if pinned dependencies have not been fetched. Build paths,
environment and CPU features can change the binary hash, especially for
`target-cpu=native`. A new host needs a new named result set and manifest with
its own source/binary hashes, exact commands, machine details and affinity.
Do not edit an archived hash to make a new binary appear to be the measured
one, disable its gate or overwrite an old CSV. Reuse the experiment protocol
in `measurement/CERTIFICATE_METHOD.md`; each original complete command is in
`results/c8-runs.json`. CPU 0 was guest placement, not physical-core isolation.

For a new result set, the C8 benchmark command arguments are:

```text
small: --sizes 128,16384,262144 --ops 262144 --rounds 5 --filter word_certificate,word_certificate_two,word_certificate_side,word_explicit,hashbrown_boxed --scenarios hit,miss,dependent
large: --sizes 8388608 --ops 8388608 --rounds 5 --filter word_certificate,word_certificate_two,word_certificate_side,word_explicit,hashbrown_boxed --scenarios hit,miss,dependent
```

Run those arguments separately against default and native binaries with
recorded affinity. Raw output alone does not establish accepted provenance.
There is no need to repeat these timings merely to read or continue the
theory. To validate the archived evidence, use this final branch checkout:

```sh
python3 research/cache-line-orbits/measurement/summarize.py
```

This command performs no timing and should report 27 datasets / 3,441 rows.
It retains historical source SHAs; current source cannot retroactively
replace an earlier run's frozen source.

## Next research decisions after C8

1. Stop assuming that further getter shortening changes the mandatory first
   directory-line access set. C8 found no consistent whole-map improvement;
   keep the original getter as default and the two-owner path as evidence.
2. Study an updateable projection of exact identities whose compact physical
   certificate region can reject queries across multiple owner regions.
   Charge its lines, dependency chain, updates and capacity transitions;
   mature control-byte/filter designs remain required controls.
3. Start a two-to-four-line representation family with both bounded query
   candidates and a locally available legal-move witness. The witness must
   itself be represented and maintained. Include deletion/reinsertion,
   full-positive continuation cycles, splitting and merging before scaling.
4. Keep arbitrary full keys, stable native allocation, TTL reclamation and
   native concurrency as distinct obligations. Retain the explicit-63 control
   when a descriptor is only a fingerprint; do not transfer exact-u64 wins.
5. Obtain isolated hardware and usable PMU counters before broad CPU claims.
   The present host exposes no usable cycles/cache/branch event interface;
   retain wall-time ranges and do not manufacture those missing measurements.

Every effective theory, source, counterexample and measurement step is pushed
to the research branch, with the final exact commit recorded in Issue #34.
The goal of a generally superior original dynamic structure remains open.

# Research recovery

Issue: [#34](https://github.com/nazozero/nazo-state/issues/34).
Branch: `research/34-cache-line-orbits`. Work remains confined to this research
directory; no production replacement or automatic main merge is authorized.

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

The production Cargo minimum is deliberately unchanged from the baseline.
The standalone research Cargo workspace and rust-toolchain pin govern these
experiments. Current source is not a substitute for an older timing's frozen
source; check out the stated SHA to reproduce that binary.

## Accepted evidence so far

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
  control, 29 passing library tests, warning-clean Clippy, and smoke rotation.
- New family closure and restricted endpoint optimality; quotient reachability
  is distinguished from incomplete full-field-image reachability.

The scientific conclusions remain local/conditional. Global routing uses the
declared control fixture, can scan a full circle and can update many crossing
counters. No general optimum, general performance victory or world priority
has been established. See `HARDWARE_LOG.md` for negative results.

## Measurement recovery

The C7 small matrix has completed. The C7 large matrix is the active next
measurement at this checkpoint. Only runs recorded with exit=0, expected row
count and CSV hash in their manifest are accepted. An unbound partial CSV must
not be summarized as a finished experiment. Check for an already running
process before restarting; keep timed subprocesses serial and other workers
idle. A saved checkpoint does not imply an infinite background job.

From repository root with Rust installed:

```sh
cargo +1.100.0 test --manifest-path research/cache-line-orbits/prototype/Cargo.toml --offline --lib
cargo +1.100.0 clippy --manifest-path research/cache-line-orbits/prototype/Cargo.toml --offline --all-targets -- -D warnings
cargo +1.100.0 build --manifest-path research/cache-line-orbits/prototype/Cargo.toml --offline --release --bin word_bench
python3 research/cache-line-orbits/measurement/run_c7.py --source-checkpoint 0c6057c428bca5b2f1287e94f9c40e40398bd5cd --cpu 0
python3 research/cache-line-orbits/measurement/summarize.py
```

Omit `--offline` on a new machine if the pinned Cargo dependencies have not
already been fetched. CPU 0 is a guest placement choice, not physical-core
isolation; choose an allowed CPU on another host and record the change.
`run_c7.py` first checks every bound source hash. Later runtime edits need a
new source checkpoint and new manifest; do not overwrite previous raw files
to make an optimization look as if it had already been measured.

## Next research decisions after C7

1. Use the same-layout certificate-side control to decide whether local
   certificate reading itself helps, separately from packed-prefix placement.
2. Diagnose remaining negative-query, route-counter and growth costs. A local
   minimum-mover proof is not an answer about instruction/dependency cost.
3. Treat arbitrary full keys, stable native allocation, TTL reclamation and
   native concurrency as distinct obligations; retain the explicit-63 control
   if a descriptor is only a fingerprint.
4. Obtain isolated hardware and usable PMU counters before broad CPU claims.
   The present host exposes no usable cycles/cache/branch event interface;
   retain wall-time ranges and do not manufacture those missing measurements.

Every effective theory, source, counterexample and measurement step is pushed
to the research branch, with the current exact commit recorded in Issue #34.
Do not merge to main as part of recovery.

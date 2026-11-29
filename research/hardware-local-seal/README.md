# Hardware-driven Local Seal publication — round 4, Issue #33

Read the [Chinese report](REPORT.zh_CN.md), [recovery entry](RESUME.md), and
[independent measurement review](sources/MEASUREMENT_REVIEW.md).

- Tracking issue: https://github.com/nazozero/nazo-state/issues/33
- Isolated branch: `research/round4-hardware-local-seal`
- Immutable parent: `35379f847c97405391c0cd38ada2b287a19476a8` (Issue #25 C11)
- Measured source: `e7817ec3de33b4545d87cc2f4b64adbbe0f83722`
- Rust **1.100.0**, Edition **2024**; ArcSwap baseline pinned to **1.9.5**.

No parent files or main implementation were changed. No main merge was made.

## Results and evidence boundaries

The serial-writer release-prefix lemma removes the need for SC stores under
its fixed-footprint/no-ABA contract. A hidden-root star representation removes
unnecessary tree paths; an explicit kernel parameter can trade more stores
for fewer written cache lines. These are restricted constructions and actual
prototypes, not a claim of a universal new engine or worldwide priority.

The 7-member encoded array occupies one aligned 64-byte line, excluding Arc,
allocation, handles and preparation storage. The 24-member same-layout control
has 15-store/3-line and 11-store/4-line representatives of the same update.
Both are verified against visible intermediate-state specifications. Static
address-line support is not measured coherence traffic.

Generation rebase requires genuinely unique ownership. Native value support
currently pays registry locking and Arc acquisition. A sync-before-publication
prototype preserves failed-I/O and commit-on-Drop counterexamples. Its actual
file smoke ran on **tmpfs**, not power-loss-tested storage.

Correctness gates: 31 Rust tests, strict Clippy, formatting, 36,864 finite line
objective checks, bounded release-prefix controls and 581 positive crash cuts.
Adversarial runs cover locked admission for 2/4 conflicting writers, a paused
partial installer, stable retained native borrows and touched 64MiB pressure.

The corrected exploratory campaign has 259 conditions × 3 = 777 rows. A
separate same-binary line follow-up has 48 rows and 1-second windows. Hardware
is virtualized, PMU access was denied, short timings vary, and saturated
writer rates differ. Always report writer/reader rates jointly. Reader
aggregate `ns_per_op` is a throughput inverse, not single-read latency;
writer quantiles are unsampled. All quantiles include clock overhead.
The initial compiler-elided campaign is rejected and retained only as a small
failure witness. See the report for both positive and negative observations.

## Exact replay

Run from the repository root. Install the exact toolchain and locked crates
when missing; subsequent commands can use offline mode. The verifier uses
`~/.cargo/bin` and checks every command with a 60-second cap.

```sh
python3 research/hardware-local-seal/scripts/verify.py
python3 research/hardware-local-seal/scripts/run_campaign.py
```

The benchmark requires Linux `taskset`, CPUs 0–3 available, and usable
`/proc/thread-self`; failure is reported, never silently labelled pinned.
No correctness argument depends on affinity. The frozen follow-up script
requires the exact originally measured binary hash; it intentionally rejects
a different rebuild. Use the ordinary benchmark `lines` mode to investigate
a new binary and record a new receipt rather than editing the old hash.

```sh
research/hardware-local-seal/prototype/target/release/hardware-local-seal lines 1000
timeout 10s research/hardware-local-seal/prototype/target/release/adversarial conflicts2
timeout 10s research/hardware-local-seal/prototype/target/release/adversarial conflicts4
timeout 10s research/hardware-local-seal/prototype/target/release/adversarial paused
timeout 10s research/hardware-local-seal/prototype/target/release/adversarial memory
```

These commands generate new nondeterministic observations; they do not recreate
the old measurements byte for byte. Receipts bind the exact original code,
compiler, binary and retained numeric inputs. Build products and large
assembly dumps are ignored; small raw per-run metrics remain for auditing.

## Navigation

| File | Purpose |
|---|---|
| [Independent proof](theory/INDEPENDENT_REVIEW.md) | Release prefix/HB histories, weaker-order ghost, weighted line objective |
| [Fixed group](theory/LINE_GROUP.md) | Star representation, explicit parameter, quiescent generation reuse |
| [Native lifetime](theory/NATIVE_LIFETIME.md) | Acquisition gap, ownership, paused guards, charged compatibility bridge |
| [Durability](theory/DURABILITY.md) | Error contract, crash cut points, sync-before-Repair requirement |
| [Adversarial cases](theory/ADVERSARIAL.md) | Conflicting writers, partial-install pause and memory pressure |
| [Primary sources](sources/PRIOR_ART.md) | Rust/LLVM, sequence counters, RCU, ArcSwap, left-right, MCAS |
| [Verification](results/verification.json) | Source hashes, exact commands, completion |
| [Assembly audit](results/benchmark-assembly-audit.json) | Actual optimized loop, exact binary, eliminated-operation negative control |
| [Campaign receipt](results/campaign-receipt.json) | Fixed source/binary, commands, limits, data hashes |
| [Complete summary](results/summary.csv) | All 259 conditions and three-run ranges |
| [Line follow-up](results/line-followup-summary.csv) | Longer window observations on the same binary |
| [Final integrity audit](results/final-audit.json) | Source, data, parent isolation and report consistency |

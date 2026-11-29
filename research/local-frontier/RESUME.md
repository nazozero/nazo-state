# Recovery

## R6 — round complete; recover here first

The user's performance/minimum-work correction is authoritative. Read
`REPORT.zh_CN.md`, then the two complete measurement reports and their separate
reviews. Keep the actual Baseline as the ordinary default. Inline scoped has
measured read-only and independent-write benefits, but mixed-reader progress
and hot-write CPU cost prevent a general replacement. Do not add novelty,
unification, snapshots, descriptor helping or a new adaptive layer without a
specific required capability and a complete-path benefit hypothesis.

All 444 formal processes are complete (336 original + 108 inline); do not rerun
them merely to restore context. The 24-process early development smoke remains
noncomparative admission evidence, not an extra accepted performance campaign.
No benchmark/compile process remains running. Final report review is in
`review/FINAL_REPORT_REVIEW.md`; artifact scope/hash checks are in
`results/final-audit.json`. This repository entry is included in the final
round-six report checkpoint; Issue #33 records that containing commit's exact
SHA without requiring a self-referential commit hash in this file.

| Immutable input | Commit |
|---|---|
| Actual Baseline / untouched main | `306d40af3cbf2fa591ddc7735064078ce2000903` |
| Parent P / round-five evidence | `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` |
| Original measured source | `e6365ab504eba8e254b7bf10d09a447700c22b2b` |
| Original complete data | `987f4b4e1b7fcd80739bcd702642e61c311b71d0` |
| Inline measured source | `64a6e84822312dd063ddc85bf4a1267eb6d156f1` |
| Inline complete data | `98466791c8bf957151604f7786b564a4ac48e89e` |

To check recovery integrity without running any new timing:

```sh
python3 research/local-frontier/scripts/audit_artifacts.py
```

Add `--check-local-binaries` only if the original two measured executables are
still present at the environment-specific paths in the receipts. Rebuilding
is not a claim to reproduce a compiler artifact bit-for-bit. Existing measured
source, data, model results, validation receipts and reviews are the recovery
inputs. The audit does not repeat native tests or prove memory safety.

The next justified experiment, only when there is an explicit workload goal,
is the mixed-reader/CPU tradeoff of the simplest reader admission method.
Define required read/write completion mix and CPU/tail budget first; compare
the competent Baseline and existing methods before adding protocol machinery.
If no such new hypothesis is supported, preserve the current simple default.

Fixed participants, O(P) admission scans, O(SP) padded slots and blocking
callbacks remain explicit. Inline omits prepared reads, dynamic registration,
synchronous durability, full snapshots and long guards; it is not a drop-in
Store. Projected is a stronger paused-reader capability witness, not a default
requirement. Installer closure remains conditional theory, not native MCAS.
F/Q inputs are read-only fixed evidence. Only `research/local-frontier/` changed;
no parent evidence or production code changed. No main merge.

## R5 — targeted data complete, final synthesis next

The only inline followup is complete: 108 processes / 324 role rows in 48.449 s,
with no discarded or repeated run. Its source is fixed at
`64a6e84822312dd063ddc85bf4a1267eb6d156f1`; the binary remains
`d9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71`.
All raw stdout, metadata, summary and author audit are in
`inline-harness/results/campaign/`. Independent arithmetic review passed:
`review/inline_measurement_audit.json` checks 29 source hashes, 108 stdout
hashes, 648 rate equations, 108 final-version equations and 8,532 summary cells.

No general replacement is supported. Inline preserves the hot-read benefit
and improves disjoint pure writes, but ordinary mixed readers still regress
while writers improve. Hot-write wall throughput is not a compute-cost win:
CPU cost per completed write rises and the observed throughput ranges overlap.
The older Node-based Scoped is also faster on the hot-pair reader result.
Keep these negative outcomes. Pair reads are exclusive transactions; the
Baseline's three pair-reader runs have fewer than 1,000 latency samples.

No more benchmark, tuning or matrix expansion is planned for this round.
Next: finish the two measurement reports, independently review the final
Chinese decision report, verify artifact integrity and preserved parent/main,
push the final recovery checkpoint and update Issue #33. The complete prior
campaign and its source remain unchanged. No main merge.

## R4 — minimal inline followup source gate

The governing objective remains minimum necessary cost and actual performance,
not originality. The first full native campaign is complete, independently
audited and remotely recoverable. Its frozen source is
`e6365ab504eba8e254b7bf10d09a447700c22b2b`; its immutable data checkpoint is
`987f4b4e1b7fcd80739bcd702642e61c311b71d0`. Do not rerun that campaign on recovery.
Read `sources/MEASUREMENT_REPORT.md`, `review/MEASUREMENT_REVIEW.md` and
`theory/COST_BOUNDARIES.md` before choosing another implementation.

The simple scoped reader announcement has a strong read-hotspot result, but
the old Node-based variants lose ordinary writes and mixed workloads. The next
and final targeted experiment for this round removes the extra Node entirely:
`inline-prototype` retains actual Baseline inline values, callback lifetimes,
owning returns, TTL and atomic transactions, with fixed-participant scoped
reader slots and local TTAS writer gates. It has no projected permission,
Death object, stable-value allocation, history or descriptor protocol.

Frozen library SHA-256:
`7f7eaddd1c91aacff4751f0ae60166d63df5efa18f43a63096182404d01d7fbd`.
The author ran debug/release 10 contract tests + 1 compile-fail doctest, check,
fmt and strict Clippy; see `inline-prototype/VERIFICATION.json`. The separate
reviewer read the final implementation and adapter: `review/INLINE_REVIEW.md`.
Harness binary SHA-256:
`d9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71`.
See `inline-harness/ELF_REVIEW.md` for real native loads, nonzero payload fill,
payload destruction and absence of the old point-overwrite Node allocation.

After this source commit is fixed remotely, run `inline-harness/run_inline.py`
exactly as described in its README: 6 conditions, Baseline/Scoped/Inline,
3 repeats, separate throughput/latency passes, 400 ms windows, 90 s total
budget, 108 processes. All three backends must be measured in the new binary;
the first campaign's Baseline is not its causal denominator. Preserve every
run and adverse case. Independently audit with `review/independent_inline_audit.py`
after completion. Do not expand the matrix or tune after seeing results.

At this source gate no followup timing has run. Next work is the one campaign,
data checkpoint, final Chinese decision report and Issue #33 recovery update.
Only `research/local-frontier/` changes; production and prior evidence remain
unchanged. No main merge is authorized or performed.

## R1 — effective priority and source gate in progress

The user's latest instruction supersedes the original originality objective:
lowest necessary cost and actual performance, with simple existing algorithms
as strong controls. Originality, theory unity and continuity are not reasons to
keep a slower/more complex path. Ordinary Baseline semantics remain binding.

Early source and development smoke are remotely fixed at
`59ad097fcabea3370b0388837f209240be795371`. Its source receipt intentionally
records the pre-commit parent plus dirty file hashes. The whole early tree is
recoverable; it is not substituted by the optimized final source.

Native implementation now covers three same-directory modes: ordinary locked,
full callback-scoped announcement, and lookup-to-native projection. The actual
production Baseline is a fourth, stronger inline-value control. Full snapshots
and helpable descriptor installation are not required or implemented here.
The final source reuses an already paid all-empty admission scan to skip a
redundant death scan. Locked/Scoped modes never pay projected death scans;
Locked allocates no shard permission matrix. No-op transactions return early.
An independent model, actual contract tests and separate code review gate the
new unsafe code. Formal exploratory timing has not yet started at this entry.

Next command after source freeze: see `scripts/run_campaign.py` and
`EXPERIMENTS.md`. Exact Rust 1.100.0, 14 targeted conditions, 4 implementations,
separate throughput/latency passes, 3 repetitions, 400 ms common windows.
No physical-isolation, PMU, bounded scheduling delay or production replacement
claim follows. Preserve any losing case; choose the simplest proven path.

## R0 — restored and independent branch established

Parent `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` is the latest #33 checkpoint.
Read the parent `research/native-lifetime/RESUME.md` and final disjoint frontier
note; its old C1–C4 campaigns are complete and must not be rerun on recovery.
The new branch is `research/33-local-frontier-round6`; all new work is under
`research/local-frontier/`. Production/main `306d40af` is untouched.

Verified compiler path in this workspace:
`/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`.
Available dependency cache: `/workspace/scratch/d692b3b2d8c8/toolchain/cargo`.
These absolute paths are environment-specific replay aids, not repository deps.

Parallel tasks: contract/prior-art/F-Q audit; permission and delayed-installer
proof/model; same-layout/Baseline full native benchmark. No measurement has
started. R0 only records the hypotheses in README and experiment contract.

Next: independently check the local permission protocol and ownership/unwind
paths, implement the native prototype, validate complete callback/owning-return
semantics, then freeze source before the first real timing. Keep raw compact
results, source/binary bindings and failures. Do not merge main.

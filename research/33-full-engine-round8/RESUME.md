# Recovery — round eight complete, scoped F handoff

**All formal measurement and diagnostic jobs have ended. Do not restart a controller,
resume an attempted job, or replace an adverse repeat.** For the published fixed
checkpoint, consult [issue #33](https://github.com/nazozero/nazo-state/issues/33)
and [Draft PR #53](https://github.com/nazozero/nazo-state/pull/53).
The last pre-completion checkpoint was `c77ee67278f170c1ff49c27ae5b2bc35b46633be`;
its unfinished-work status is superseded by this completed record, not by reruns.

## Decision and next action

Read [REPORT.zh_CN.md](REPORT.zh_CN.md), [F_HANDOFF.md](F_HANDOFF.md), and
[all C2 results](results/processed-c2/SUMMARY.md). The only new F8 production
handoff is [f8-normal-reverse-release.patch](candidates/f8-normal-reverse-release.patch),
6 additions / 1 deletion in two normal transaction exits. Four hot conditions
have consistent three-repeat throughput, CPU and available P99/P99.9 improvements.
Disjoint tails regress: **Baseline remains the general default; the patch is a
scoped hot-transaction candidate, not a default promotion**. No automatic selection
mode, new lock algorithm or main merge was added.

F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5` already contains retirement reuse.
Its exact port passed 61 ordinary + 2 doc tests, strict Clippy/fmt and 4 targeted
release tests in an isolated snapshot. No F8 timing was run; do not transfer C2
ELF performance to F8. Source differences and inherited rejected-Drop/error
boundaries are explicit in the handoff. The next action is F's review of the fixed
patch and its scope, not another unbounded experiment or completed-panel rerun.

## Frozen lineage and identities

| Identity | Commit |
|---|---|
| Inherited F7 complete engine | `ac8f72426d1563c524b933df5c50b9980f461033` |
| Inherited P7 | `8250e7456092ccb880f4ef38478255d44b47d9f5` |
| Inherited Q7 | `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` |
| C1 measured source | `68c0777e523d7790cf0be2b379184b6be9d8baa6` |
| C2 source/binding checkpoint | `1704eff06ff0c0e5034d3de834fe76cc67cfbb3b` |

Branch: `research/33-full-engine-round8`; base: `research/42-baseline-round7`.
Exact toolchain: Rust 1.100.0, Edition 2024.

| Panel | ELF SHA-256 | PLAN SHA-256 |
|---|---|---|
| Original C1 normal | `8c8cb5c1cc8a70685340c944b5b7c488a0cc4c192c8f7d0d7fc493ebecac1775` | `176b4f5de980318943cbf8b4f7daf375713211649e62d748eeba7f1b596ffe8f` |
| C2 normal | `be5755e312870405415326c950c9d607d2e842163403372cbb7bddfcd89dfb81` | `027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91` |
| Original callback phases | `98f9460077298fed33fa328c640675da7457cd235be3b1a9840e971af215c6c1` | `c0d76aead5ecc0a45300093e204bc58deac616d2069932a104c4060c35755e7d` |
| Scheduler phases | `f8d6ceb11cdfb8e215226311e4f6b7ee285f4119b7a76f03fa4bad7529147163` | `e8cf13c0583db81e702bf7d7065e23dff81cad59125a0984806ffdc6987b18b9` |

The research branch's root production file remains C1. C2's engine is separately
frozen under `unlock-order/`; scheduler instrumentation is in its own directory.
No source, ELF, arguments, ordering or work amounts changed after each admission.
C2 uses `validation/BUILD_NORMAL_BINDING.json`, not the incompatible historical
rich BUILD description. Scheduler uses `validation/BUILD_TEST_RECEIPT.json`.

## Completed panels, including the irrecoverable gap

| Panel | Verifiable records | Completed operations | Status |
|---|---:|---:|---|
| C1, two protocol segments | 281 | 1,334,800,000 | 164 nonexclusive prefix + 117 locked suffix; no pooled statistics |
| C2 normal | 144 | 180,000,000 | Complete, independent numeric audit passed |
| Callback diagnostic | 34 | 91,600,000 | Complete, independent numeric audit passed |
| Scheduler diagnostic | 16 | 23,600,000 | Complete, independent numeric audit passed |

Original C1 attempted all 282 jobs. 000–163 were recovered complete; task 164 was
attempted but ENOSPC destroyed its archive output. Its engine status and two million
planned operations are unknown. It was not rerun. 165–281 were executed exactly once
as the original unstarted suffix. The pair at the gap remains unavailable.

The original runner did not participate in the common timing flock; every prefix
row remains nonexclusive and ineligible for causal adoption. Later locking and
byte restoration do not change that provenance. The locked suffix has only one
throughput repeat per condition/backend. See [all C1 results](MEASUREMENTS_C1.md).

The C1 suffix used 715.5045148140416 active subprocess seconds; C2 used
689.3856221720125; callback diagnostics 145.113 (rounded); scheduler diagnostics
99.81334286501078. Lock waits are excluded. All later full child lifecycles held
`/tmp/nazo-state-round5-timing.lock`; build/test/heavy archive work also coordinated.
This advisory protocol is not physical host exclusivity, fixed frequency or PMU proof.

Controller/watcher sessions 80884, 12066, 27600, 91545, 9166, 49666 and 4350 are
historical, not restart targets. The dependency queue completed both diagnostics on
2026-11-30 at 03:04:34 Asia/Shanghai (2026-11-29 19:04:34 UTC).

## Evidence restoration

Extract into new directories; do not overwrite originals or call restored data a rerun.

- [C1 prefix](results/original-prefix/RESTORE.md): all 164 stdout records and exact
  histograms, plus damaged suffix/progress provenance. The original damaged gzip
  was actually reconstructed byte-for-byte.
- [C1 suffix](results/io-suffix-archive/README.md): 706 original files restored and
  compared byte-for-byte, including stdout/stderr, attempts and lock records.
- [C2 method](audit/C2_ARCHIVE_METHOD.md) and [roundtrip](results/c2-archive/ROUNDTRIP_CHECK.json):
  149 original campaign files and 34 source/audit files restored and compared.
- [Callback originals](results/phases-archive/README.md) and
  [scheduler originals](results/scheduler-archive/README.md): ordinary tar.xz,
  respectively 39 and 21 original files, all restored and byte-compared. Audit,
  plan and build receipts are copied unchanged. Scientific manifest fields are
  rebound; unconstrained manifest metadata is only bound at archive time.
- [Original CI ZIP](audit/ci-profile/original-artifact.zip): all 7,006 user-CPU samples
  independently checked. No replacement artifact or new profile is necessary.

Compact normal packages preserve exact distributions, not lossy bins. Restore
scripts and version requirements are included. Exact original gzip reproduction
uses the recorded Python/zlib; raw JSONL identity is checked separately. ELFs are
not committed. Future rebuilt binaries have their own identities and cannot acquire
historical measurements without new evidence.

## Interpretation gates

Normal performance uses only the normal ELF, separate throughput/latency passes,
and direct matching-repeat ratios. Products of median ratios are not substituted.
All negative repeats, finish imbalance and missing roles remain visible.

Original34 `candidate` means C1; scheduler `retirement` means C1 and `candidate`
means C2. Diagnostic timing is not normal performance. Systematic 1/1024 sampling
can alias roles/keys. Top64 stores real joint samples, not additive marginal P99s.
Schedstat counters have separate snapshot/accounting windows; worker sums overlap.
No exact blocked residual, per-tail scheduler attribution or hardware coherence
traffic was measured. See [full findings](audit/DIAGNOSTIC_FINDINGS.md).

Census covers single public operations on preallocated capacity: 144 consistent
rows and 342 exact owner destructions; final Store Drop is outside allocation
counting. Allocation savings did not prove a general speed or RSS benefit. Native
callback construction is inside locks; byte adapter construction is a different
path. Kevy's borrowed reads, native/durable differences and detached final table
cleanup remain separate contracts.

## Preserved failures and stopping rules

Keep the ENOSPC output gap; original unlocked-prefix protocol defect; C2 formatting
admission failure; scheduler cancelled zero-load lock wait and initial json!
recursion-limit compile failure; local perf unavailability; CI permission fallback
and Invalid HEADER warning; F7 patch failure against changed F8; and all adverse
observations. A repaired admission is not an original successful admission.

Do not replay P7's 390-process campaign, F7's 450/108, Q7's 403/31, F8's 135/564 or
this round's panels. Do not adopt rejected guard arrays, forced fair unlock,
generic lock substitution or full-hash prefilters without a new concrete reason.
The accepted two-method lock-external synchronous rejected-candidate Drop fix remains.

Environment-specific toolchain, if a later task needs it:
`/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`;
Cargo cache `/workspace/scratch/f24e11454917/toolchain/cargo`. Analysis uses CPU 0;
recorded worker affinity was guest CPUs 1–8. Physical NUMA/PMU remains unverified.

Issue #33 is the research record; issue #42 is the authorized F handoff. Main was
not modified or merged by this task.

# Resume checkpoint C4 evidence — all predeclared matrices complete

Issue #37; independent branch research/round5-integrated-state.
Production baseline306d40af3cbf2fa591ddc7735064078ce2000903 remains unchanged.
Measured C4 source095bd6835349a3b89d384cc74752695ceefed2ff.
No merge. Exact Rust1.100.0 / Edition2024. Pure synchronous Rust engine.

## Completed evidence

All927 C1–C4 timing records are retained: C1 129, C2 96, C3 180,
C4 native throughput294, native tails84, external throughput72 and tails72.
C4 native54 checksum/count/unit groups and external36 equal-prefix groups pass;
source/binary bindings are unchanged. See hardware/C4_RESULTS.md and the external
summary. C4 has57 passing debug and release checks, strictClippy and fmt.

C4 side gates improve65,536-key complete sparse-expiry cycles from Baseline
27.913us to1.976us eager/2.080us lazy; inline4.094/4.128us. Lazy helps strict
renewal, but side-eager has a lower sparse-cycle P99. Ordinary scalar paths
still lose to Baseline; the external byte screen does not beat Kevy broadly.
All three-run ranges and reversals remain. Never treat cross-round absolute
changes, emitter assembly, or guest affinity as physical causal/PMU proof.

Internal measuredELF e130c07c3768ef36479a82cc9d2bdd2f61b6e816bdc3bbffbefe42d6f721cdbe.
ExternalELF964c27756a1c5340ad58087f9b94912f804afab9bb624bee4a1f5b7de7141ca9.
Internal tails sample100k ordinary or5k complete cycles. All42 cycle rows
correctly leaveP99.9null. External tails sample100k perworker,100k/400k perrun;
repetitions never pooled. Throughput and tails are distinct passes.

## Next executable research step

C5 asks whether the stronger cross-operation Box-address invariant is an
unnecessary cost after routing/gates no longer use address order. Implement
and independently validate a separate arena crate with the same64B four-owner
48-bit directory/gate layout and overflow accounting. Store exact native Records
in sparse guarded slots; vacancy holds its free-chain link; positive hints
revalidate full current hash+Key. Preserve FnOnce, TTL, owned non-Clone return,
all-region publication and sync-before-publication replay. Reserve new slots
before the durable decision. Native addresses may move only between guards.
Read borrowing remains zero-copy, but growth byte movement must be charged.
Do not use reused slots as WAL origins or remove old Box tests retroactively.

Source-only admission note: audit/native-address-contract.md. C5 has no timing
or correctness claim at this checkpoint. The active local implementation is
not part of the measuredC4 source; it requires its own freeze, full semantic
and file recovery gates, actualELF inspection and all-rows matrix. Hold builds
during any timing. Only root publishes; no main merge.

Latest fixed inputs: I f069b7c3 R9 (sourceproofs b3e9a725), P5216c659 data
with952fc563 source, Q b2d44bb finite-width correction. Review source/data scope
in SOURCE_SNAPSHOT, representation-review and visibility-review. P's later
owner-index-free direction is a proposal, not the measured C3 implementation.

#35 formal hardware admission remains blocked. HardwarePMU returnsENOENT;
physical topology/reservation unverified; external memory is knownPID endpoint
totals, not peaks. Valkey uses TCPdepth1 and shares each worker-count's total
logicalCPU mask; native API/durable semantics are not equivalent to that byte
screen. No real-device power-loss or persistent-performance claim.

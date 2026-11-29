# Resume checkpoint C3 — one-owner witnesses and exact opaque keys

Issue #37; branch `research/round5-integrated-state`; baseline `306d40a`.
C2 measured source: `1c6d5bbc66a0bb1482bedf519e1158a3abc4f5b5`.
All 129 C1 and 96 C2 rows remain retained with unchanged source/binary gates.
C2 corroborates the shared pair's negative sparse-expiry result at65,536keys:
30.434us/cycle vs10.924us with same-layout cached minimum. Cross-round absolute
performance is not causal evidence because guest Baseline timing shifted.

C3 complete source now has original pair, single-minimum family, packed61-bit
argmin control, and route-only/cached controls. The first two have proved
scoped transition/movement bounds; bitpacking/argmin is a strong classical
control. All retain exact native keys and stable non-Clone pointees. Q R2's
stable Boxaddress order removes Key:Ord, including full collisions. Full Eq+
Hash, guarded native borrows, owned extraction, exact TTL, FnOnce atomic
transactions and payload-origin persistence remain; no API semantic downgrade.

Correctness:47tests pass (32unit,5durable,10independent semantic), one ignored
crash-child entrypoint is invoked by its passing parent. Strict all-target/
all-feature Clippy passes. The first combined gate's rustdoc dependency lookup
failed E0463 forserde after all47tests passed; isolated unchanged-source
`cargo test --all-features --doc` subsequently passed (0examples). This was
not hidden or fixed by disabling docs. Preserve `audit/c3-validation.json`.
Controller finite scopes and independent source hashes are documented in
`representation-review.md` and `audit/independent-c3.md`.

Next executable action: source-bound C3 internal matrix using
`hardware/internal_matrix.py`, five modes, two sizes, six workloads, three
repeats. One million operations per ordinary case,20,000 sparse-expiry cycles.
Hold all builds/source edits during measurement. Then audit result and integrate
C4 only after proof and source review: a conservative packed expiry gate plus
same-layout eager control. `theory/OBSERVATION_GATES.md` is proof/hypothesis,
not executed implementation atC3. No global novelty or engine-win claim.

Latest published P/Q/I comments supersede their stale issue bodies: P source
eaf4386f/datafe55efb4; Qeebc8426; I5ea541e1. Read-only compatibility review is
in SOURCE_SNAPSHOT, representation-review and visibility-review§10; never edit
those branches or import their measurements as this prototype's performance.
#35 formal hardware admission still blocked. No hardware PMU, exclusive
physical allocation or real-device power-loss evidence. Final external byte
comparison will use monomorphic baseline, matched logicalCPU budgets, separate
throughput and tails, and explicit client/server endpoint resource scopes.

Only root publishes commits. No main merge. Rust1.100.0/Edition2024;
CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo. All necessary
source is in this branch; staged C4 scratch is not a fixed checkpoint.

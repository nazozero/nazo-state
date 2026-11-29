# Issue 34, round six: minimum necessary cost

**Decision:** preserve the simplest mature inline native storage path. Stop
extending the colored-address candidate; keep its scoped split result and
counterexamples as evidence. Originality is optional, actual cost is decisive.

- [Chinese report and final decisions](REPORT.zh_CN.md)
- [Recovery and exact source checkpoints](RESUME.md)
- [Necessary semantics](theory/SEMANTICS_AND_COST.md)
- [Frozen production Baseline audit](BASELINE_AUDIT.md)
- [C1 complete-path decision](DECISION.md)
- [C1 measurements](results/c1-minimum-cost/summary.json)
- [C2 long-key/collision measurements](results/c2-key-cost/summary.json)
- [Correctness, measurement and actual-binary reviews](review/)

Rust **1.100.0**, Edition **2024**. Independent branch
`research/34-observation-round6`, inherited from fifth-round R4
`b2d44bb17dd83dab6396c24504306b1cb71eec11`.

C1 and C2 together completed 318 serial processes and 5,886 aggregate rows;
32 separate census snapshots explain logical routing/allocation work. The
actual Rust source and benchmark ELF are identical across the two campaigns.
All original aggregate stdout/stderr bytes are retained in compact archives.
No compiled binaries or large per-operation traces are stored.

Ordinary non-Clone values may move between exclusive operations. Stable native
addresses and concurrent lifetime guarantees are additional contracts, not
universal prerequisites. Short-key data does not justify globally removing
cached hashes: the focused long-key experiment reverses important growth and
rebuild tradeoffs. Existing Baseline inline/conditional-clock/prepared-read
paths remain sound starting points.

The prototype is a scoped sequential experiment. It does not replace the
engine, implement native concurrent publication, or establish PMU/service-tail
or Valkey/Kevy superiority. No merge to main has occurred. All declared
experiments are complete; stop optional testing and require independent review
before any production integration.

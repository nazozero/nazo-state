# P → F: one small adoption patch, explicit negative results

Parent P: `2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`.
Frozen measured source: `5caadf003f938fecbd262fdb0e618f2c823fde15`.
Baseline target: `306d40af3cbf2fa591ddc7735064078ce2000903`.

## Ready for adoption review

Apply **only** [adoption/rejected-candidate-drop.patch](adoption/rejected-candidate-drop.patch).
It changes two `insert_if_absent` methods: 8 insertions, 4 deletions.
Patch SHA-256: `ba6d2eaa5b5feb7759dd0030bb2d522154a5686ab7d78480d017f6c7b94aa810`.

An occupied-key insertion currently destroys its unused native candidate inside
the callback while holding the shard lock. Use the existing generic result R to
return `Some(unused_value)` and inspect it only after `update` has returned.
Temporary destruction then occurs outside the shard guard. DurableStore does
the same through `Result::map`. The originating call still synchronously waits
for Drop before returning false/Ok(false). Accepted candidates move into Change;
no clone, Arc, registration, deferred queue or new synchronization mode is added.

The final patch was independently reviewed and applied alone to a fresh detached
Baseline checkout. The archived tests exercise paused rejected Drop with same-
shard progress, native ownership of accepted/expired candidates, paused borrowing
and synchronous remove, plus durable WAL non-growth/reopen/other synchronous
write behavior. Four focused tests pass debug/release; fmt and strict Clippy pass.
See [adoption/VALIDATION.json](adoption/VALIDATION.json) and the adoption tests.

This final shorter expression is a correctness/critical-section fix. It is not
the exact implementation of the initial Stack benchmark, and has no independent
new throughput or P99.9 claim. Preserve the normal durability confirmation and
sync-before-publication rules. A staged candidate whose later encoding/commit
fails is outside this narrow rejected-candidate fix.

The final existing durable `healthy()` check now precedes rejected-candidate
Drop. Another writer can fail during that unlocked destructor. The current
contract does not guarantee that no concurrent I/O failure occurs between the
last health check and response; that window already existed and is now wider.
No health check is removed, and no unsynced mutation is acknowledged. Reassess
this boundary if F adopts a stronger response-time health contract.

```sh
git apply research/minimum-coordination/adoption/rejected-candidate-drop.patch
# Copy adoption/tests into the destination's tests directory, then run the
# normal exact-toolchain correctness/durability gate for the integrated tree.
```

## Do not adopt as a default

- **Guard stack array:** the allocation deletion is real (-1 alloc/dealloc,
  -32 requested bytes for a pair), but hot-pair median throughput is 0.473 vs
  Baseline 0.798 M/s, CPU 2704.5 vs 1617.8 ns/op. Ranges overlap and Baseline has
  a fast repeat; retain all observations. The initial `minimal-baseline.patch`
  is an experimental bundle, **not the recommended production patch**.
- **Explicit fair transaction release:** hot-pair 0.059 M/s and 10282.3 CPU ns/op,
  with worse absolute tails. parking_lot 0.13.0 removed automatic eventual
  fairness; an explicit handoff still has a real cost. Do not enable globally.
- **Whole-store Mutex replacement:** mixed hotspot wins coexist with pure-read,
  hot-write CPU and pair regressions. No general substitution is supported.
- **Inline/Parked production modes:** strong read-heavy observations do not
  cancel their fixed participant API, O(P) writer scans, O(SP) slots and paused
  callback behavior. Keep them as evidence, not accumulated product modes.

## Conditional evidence worth preserving

Same-binary fixed-work medians (M ops/s, phase CPU ns/op):

| Condition | Baseline | Inline |
|---|---:|---:|
| 8 threads, one hot key, pure read | 9.401 / 678.4 | 190.194 / 21.4 |
| Hot key 99:1 | 6.733 / 759.5 | 23.958 / 142.7 |
| Hot key 90:10 | 5.050 / 907.2 | 5.813 / 1051.6 |
| Hot key 50:50 | 4.451 / 822.5 | 2.765 / 2322.4 |
| Hot key pure write | 4.444 / 688.6 | 3.889 / 1157.6 |
| Ordinary 90:10, 65,536 keys | 6.455 / 488.0 | 11.479 / 431.3 |

The hot-read advantage comes from distributed reader indication, not Local Seal
or native projection. Ordinary fixed-mix read-heavy gains are valid additional
evidence; they do not erase round-six dedicated-role mixed regressions. Read and
write P95/P99/P99.9, full construction-to-Drop costs, RSS/PSS and adverse cases
are all in [MEASUREMENTS.md](MEASUREMENTS.md) and the complete data.

## Integration acceptance still required

Continue using the actual simple Baseline as the general control. Apply the
small Drop fix to F's complete engine and keep byte/native semantics, callbacks,
TTL, transactions, ownership and durability aligned in its Kevy/Redis/Valkey
comparison. Current native callback evidence is not that external comparison.

390 new processes / 258M completed operations are finished and independently
audited. Do not rerun them to restore context or select a better repeat. These
are shared-guest finite batches: phase can be 5.187 ms; worst start lag is 30.68%
of phase; hot99 writer P99.9 has only about eight observations above its rank.
Physical isolation/PMU and sustained service-tail gates remain unresolved.

No merge or external message outside the authorized GitHub research handoff is
part of this package. The broad project goal of simultaneous engine-level wins
over Kevy Embedded, Redis and Valkey remains unproven.

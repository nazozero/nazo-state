# TTL minimum-cost research — Issue #50

Started 2026-11-30 (Asia/Shanghai). Branch `research/ttl-minimum-cost-20261130`.
Fixed parent F7 `ac8f72426d1563c524b933df5c50b9980f461033`; main `306d40af3cbf2fa591ddc7735064078ce2000903`.

## C0

Restored F7 report, recovery entry, source and exact Rust 1.100.0. Inherit P7 `8250e7456092ccb880f4ef38478255d44b47d9f5` and Q7 `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` via F. Preserve all adverse ordinary-path evidence; old experiments are complete and will not be replayed.

Concrete source observations: point read/update/remove already read the clock only for a resident finite deadline. Transactions currently read Instant unconditionally. Durable writes read wall and monotonic clocks even for untimed Put/Delete. A zero-budget sweep still reads a clock and increments the cursor. Renewal currently reconstructs V via Put; no non-Clone metadata-only operation is exposed. Per-shard summary repair remains under the same write lock as publication; do not substitute unsafe scalar-only global repair (#12).

Work in progress: independent semantic/source audit, mature timer/competitor review, exact-trace index controls. No measured improvement yet. Shared guest physical exclusivity/PMU is not assumed.

Measurement protocol: root runs performance measurements serially. Do not run benchmarks in reviewer agents. Freeze source and binary identities, retain compact all-run evidence; distinguish index-component evidence from full Store paths and synced durability.

Next: implement and independently review the smallest demonstrated removable costs; test complete native paths including noTTL/TTL transactions and renewal/cancellation, then compare fixed F7, new candidate and applicable strong controls. No main merge.

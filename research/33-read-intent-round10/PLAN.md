# P10 finite complete mixed-load plan

The candidate is the explicit read-only `read_many` API. The receiving baseline
is commit `654e70c` (public F8 plus the exact F9 production Q/T API integration).
Both strategies use the **same new root crate, same engine type, same worker
function and same final ELF**. Only a read-pair call selects either the existing
all-Keep transaction or `read_many`. Ordinary reads, single-key writes and writable
transactions have identical code paths. Existing methods and Store fields are
unchanged. This controls the unrelated monomorphization differences seen in F9.

## Frozen scope

`plan.json` declares 192 unique processes, 16 conditions, two API strategies,
three repetitions and separate throughput/latency passes. Mode order alternates
within a matched condition/pass/repetition. Conditions rotate between repetitions.
All attempted runs and their failures are retained; a started identity is never
replayed. The runner stops for inspection on a new correctness or launch failure.

Each worker performs 100,000 mixed warmup calls and then 4,000,000 measured calls
on the **same OS thread**. The exact role sequence is shuffled within 100-call
blocks before timing. Inputs and expected write counts include warmup. 65,536 keys
use 256 shards: 32,768 single keys and 16,384 pairs. Each worker owns a partition
of the single-write and paired-write domains; reads sample all keys or pairs.
The separate domains prevent single-key updates from invalidating pair equality.
No hotspot, selected shard pair, prepared query or all-shard transaction is timed.

| Workload | Ordinary read | Single-key write | Read-only pair | Write pair |
|---|---:|---:|---:|---:|
| read | 100 | 0 | 0 | 0 |
| write | 0 | 100 | 0 | 0 |
| mixed20 | 80 | 20 | 0 | 0 |
| mixed50 | 50 | 50 | 0 | 0 |
| write_tx5 | 75 | 20 | 0 | 5 |
| mixed_ro5 | 70 | 20 | 5 | 5 |
| mixed_ro10 | 50 | 30 | 10 | 10 |
| ro50 | 20 | 20 | 50 | 10 |

- Deterministic DefaultHasher, 64-byte payload: t1 read/mixed50/mixed_ro5/mixed_ro10;
  t4 all eight workloads (12 conditions).
- Production RandomState, 64 bytes, t4: mixed20/mixed_ro5/mixed_ro10 (3 conditions).
- Deterministic DefaultHasher, 4096-byte payload, t4: mixed_ro5 (1 condition).

The RandomState seed and thus physical routing vary between processes. Stable
input traces do not remove that difference. DefaultHasher comparisons hold routing
fixed but do not certify default randomized hashing. Payload is a non-Clone native
Vec; the small per-record key/version headers are additional to the stated bytes.

## Units, timing and complete work

One completed public call is one operation. A pair call reads or changes two keys;
it is not counted twice. All caller-owned key preparation, callback, payload
construction, replacement and synchronous old-owner destruction stay inside the
measured call. Normal reads validate and consume the real key/version and first/
last payload words; admission `verify` reads every byte. Every run verifies every
final key's exact version and full payload. The generator and oracle are outside
the call window, but trace loads, role dispatch, payload consumer and per-op timing
are charged. No overhead is subtracted.

The throughput pass has no per-operation clock or sample writes. The latency pass
records every call into independent, nonzero-prefilled arrays per role; prefilling
runs on the same pinned worker before warmup. Exact sorted histograms are retained.
P99.9 is qualified only at >=100,000 samples per role. The smallest present role
here has 200,000 samples (5%, t1). Absent roles have null quantiles. Report per-role
P95/P99/P99.9 and full min–max/individual repetitions, not only an aggregate tail.

CPU/op uses unadjusted process CPU delta divided by measured completed calls.
The raw bracketing is outer wall -> CPU start -> inner wall start -> inner wall
end -> CPU end -> outer wall. Worker CPU must be <= its enclosing outer wall;
sum(worker CPU) <= enclosing process CPU; process CPU <= (workers+coordinator)
times enclosing process wall. Violations remain visible and unqualified; values
are never clipped or rescaled. Throughput uses the process inner wall that covers
release of the start barrier through completion/join of all measured workers.

## Correctness, controls and interpretation

Before normal timing: exact Rust 1.100.0; full old and new tests; independent
sequential-history oracle including read_many; borrowed non-Clone identity,
collisions, panic, common TTL, read admission, synchronous retirement; durable
no-WAL/health/sync/reopen checks; census call-local native birth/Drop balance.
The exclusive-guard source negative control must fail the ordinary-reader progress
assertion while releasing its test gates. It is not a performance measurement.

The 0-read-only conditions deliberately execute the same actual code and data
layout with an unused strategy value. Their between-process variation is retained
as a measurement control. A read_many improvement is not a fix for old ordinary
mixed20, U's pre-API wait, a writer-only transaction, or a journal/checkpoint cost.
Without a separate timed ablation, gains cannot be split into percentages from
shared admission vs simpler lookup/duplicate/staging/key-ownership work.

The adoption question is whether the new API gives reproducible benefits to
ordinary mixed loads which actually use atomic read-only observations, while the
other roles retain acceptable CPU/throughput/tail behavior. Keep every adverse
repetition. Report repeated regressions or inconsistent results as limitations;
do not promote a universal performance claim on a median alone. No replacement of
existing methods, automatic strategy switch, fairness promise or main merge is
implied by passing this study.

## Environment and persistence boundary

All builds and complete measurement subprocesses acquire the existing
`/tmp/nazo-state-round5-timing.lock`; children inherit its fd. Coordinator uses
guest CPU0, workers CPU1..t. This is a shared guest, not proof of physical
exclusivity. Exact source/plan/ELF SHA, raw CPU/switch counters and environment
receipts accompany the results. No PMU/off-CPU attribution or open-arrival SLO is
claimed. This normal timing plan is memory mode. Durable correctness gates preserve
the unchanged sync-before-publication and crash-recovery paths; these are not new
physical power-loss or cross-product durable performance measurements.

# Native peer scheduling: smallest useful counterexample

Status: prospective source/measurement design only. No product run, trace,
timing or acceptance result is claimed. Do not derive percentiles from the
O0 correctness runner.

## Precise risk

At e08, ordinary public TS fanout is handled by the TS query coordinator.
Old remote EVAL_RO (also inside its ACL/data EXEC) meets script_barrier and
can hand work off to the service's Lua worker. Candidate TS._LOCAL is a
native read; its queued deadline preserves the atomic EXEC scope, but it is
not a script barrier. A private scan/selection/encoding can occupy the
peer's reactor. Faster end-to-end TS alone would not prove that unrelated
KV/control work retained its service guarantees.

The fixed source trace is kept in the scheduling addendum blob
1d273db793e5c59d1d92c24d7e7e0fe28fe393f2, SHA256
3eccf044200b0e96b0da859ee3c508f38b9c549647fb39252a585f33871f8215.
No offload mechanism is implemented in this experiment package.

## First paired test

Use future matching normal O3/ThinLTO/default-CGU1 artifacts for the fixed
common/native source arms. Record real Cargo feature/profile/rlib/ELF closure,
compiler flags, runtime initial affinity and each thread's actual affinity.
Use p0=common, c0=native, p1=the same common ELF, equal-length working paths,
three complete order-balanced blocks. Keep cold preparation/first request
and steady work separate. No Worker, Completion, LRU, compiled-body or other
unaccepted candidate is stacked.

Use two owned loopback nodes, disposable AUTH credentials and an explicit
two-shard topology. Primary paired measurement is full vs full: parent noLua
rejects fanout and cannot serve as an equivalent throughput baseline.
Candidate full vs candidate timeseries-only can later test feature isolation,
but it is a separate comparison.

Prepare one remote-heavy finite range that both full arms can complete under
the same response/memory/deadline contract; start with 512 remote series x 128
samples (65536 samples, before labels/framing), plus a separate ordinary KV
keyspace on that peer. Freeze the exact labels, bytes, range, output count,
CRC/hash and source DUMPs before timing. Do not tune data separately by role.
Use ordinary exact timestamps first; retain a separate large-LATEST semantic
check, never compare known-wrong legacy results as successful throughput.

Each role has the same three conditions:

1. Idle TS control, with ordinary peer GET and alternating fixed-size SET.
2. Actual public distributed TS.MRANGE on the coordinator while those same
   ordinary peer clients run. This drives the real native/legacy wire path.
3. The same fanout plus a separate peer control connection for PING/CLIENT ID
   acknowledgement latency and a bounded PAUSE WRITE/UNPAUSE semantic pulse.

Use the original ordinary Rust driver/histogram/final-state validation and
process CPU sampling where available. Only a small orchestration/control
adapter is needed; do not replace the established KV measurement loop.
Request count, actual completions, outstanding depth, errors/deadlines,
elapsed active interval and sample counts are all reported. Every process,
socket and service has an owned teardown receipt and unchanged output hash.

## Concurrency and offered work

Start with one in-flight TS request so one core can expose non-preemptible
reactor occupancy. Run a fixed offered-rate phase with the same predeclared
rates in both roles (for example 1 and 4 queries/second over a fixed interval),
record every scheduled/send/completion time and any backlog. A closed-loop
saturation phase is a distinct follow-up: a faster candidate would otherwise
receive more TS work and contaminate the unrelated-KV comparison.

For the strongest finite counterexample, use a declared one-reactor peer
configuration with the same single allowed CPU in both roles. Ordinary and
native connections then cannot accidentally land on different reactors.
The old Lua worker still has the same one-CPU runtime mask, allowing normal
OS preemption without inventing extra CPU capacity. This is a contention
diagnostic, not a claim about the production multi-reactor optimum.
A subsequent default multi-reactor panel must keep the same masks/connection
count and report actual topology; do not infer physical core separation from
logical IDs or undocumented connection placement.

## Controls and acceptance

Record ordinary throughput, per-command CPU, full histogram, P50/P99/max and
all errors under idle and fanout load, paired with p1/p0 and c0/p0 per block.
Retain TS query wall/CPU/bytes and peer process RSS/PSS separately; do not
shift peer CPU or queue time out of the reported cost.

For low-rate control pulses, retain every raw latency and do not call the
largest of a handful of observations P99. Require at least 1000 actual
control samples before a percentile claim, or report only the finite raw
latencies/max. PAUSE/UNPAUSE must also check which writes were acknowledged,
bounded resume, successful subsequent GET/PING, and no lost/replayed write.
A PAUSE pulse is a separate condition; its intentional write stall must not
be mislabeled native-query delay.

A single complete block showing a material unrelated-control regression is
a counterexample to unconditional performance isolation and must be retained.
Do not accept on pooled medians or on TS throughput alone. First rule out
role/order/AA drift using repeated fixed inputs; do not erase or replace the
initial adverse block. If reactor occupancy is confirmed, source design
must preserve admission, snapshot/ACL atomicity and deadline ownership while
moving blocking query work safely; rerun the same contracts before acceptance.

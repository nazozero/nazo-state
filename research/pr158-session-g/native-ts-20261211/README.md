# Session G: native shard-local TimeSeries protocol

## Source and ownership

This candidate was rebuilt after session A confirmed that the previous native
TimeSeries candidate (`aeb210b`) could not be recovered. It does not claim that
candidate's measurements or implementation as evidence for this tree.

- Initial review baseline: `3207c15d75d926846fde6d3e368d4de81a4dca3d`.
- Current prerequisite base: `fd4f648f7c6a4225071186e6448045717e7799e8`.
- The prerequisite includes F's Sentinel durability fix `0dee653` and shared
  configuration-save fence. These are inherited fixes, not G performance work.
- F's additive checked-topology handoff was read from
  `584568a654dbef491726da3a4667b5930cd7ca0c`, path
  `research/pr158-session-f/20261211/topology-handoff/checked-topology.patch`.
  Its SHA256 is
  `8eddd8d845799603e6141ab6578df029a8b75369ca1ee9b4244fad3fe4ed8ce5`.
- G migrated all TS readers to the checked method, removed the now-unused
  unchecked wrapper, and connected TS assertions to F's existing failure
  fixtures. G does not change F's persistence or fencing transition rules.
- The allocation-free `Coordinator::distributed` predicate is inherited from
  A's recovered `timeseries-topology-predicate-1d837.patch` at `6d75bbf7`.
  Its Source guard remains held through the Cluster predicate. This recovered
  optimization must be credited separately from the protocol candidate.
- Branch: `research/pr158-session-g-native-ts-20261211`.
- Worktree: `/workspace/scratch/82f6a664f763/g-native-ts`.

A and F are separately reviewing the boundary where an unchanged SAVECONFIG
failure should not permanently fence routing. This candidate inherits the
prerequisite behavior until F's follow-up is available; it does not resolve
that independent state-transition question.

## Problem and information-loss counterexample

The original fanout uses a Lua script on every shard. Integer timestamps cross
Lua's binary64 number boundary; DUMP was used as an alternate data path for
large timestamps. A destination DUMP and a source DUMP do not carry the live
compaction Context and cross references needed for an unfinished LATEST
bucket. Retention may already have removed samples that contributed to that
Context. Reaggregating retained source samples therefore cannot recover the
answer, even if every retained timestamp can be decoded exactly.

The new test constructs two histories differing only in an early value that
has been physically retired. Both source DUMP byte strings and both empty
destination DUMP byte strings are identical, but their open SUM contexts
produce 28 and 37 respectively at timestamp 9007199254740993. This is an
information-loss oracle, not a rounding tolerance test. Native GET, RANGE and
REVRANGE LATEST must preserve the two distinct answers. The old-peer script
must report its inability to transport that exact answer explicitly.

RedisTimeSeries' own persistence implementation explains the compatibility
constraint: RAM serialization normally omits source/rule cross references
unless explicitly requested by its persistence context. Primary source:
https://github.com/RedisTimeSeries/RedisTimeSeries/blob/master/src/rdb.c

## Protocol and execution boundary

The private envelope is:

`TS._LOCAL 1 <remaining-ms> <original TS multi-query arguments...>`

Only TS.QUERYINDEX, TS.QUERYLABELS, TS.MGET, TS.MRANGE and TS.MREVRANGE may be
wrapped. It cannot wrap writes or recursively wrap itself. It is deliberately
absent from the public command catalog. Metadata lookup maps the envelope to
the original command only on an unregistered-command cold path. Ordinary
registered commands do not parse an envelope.

The server calls the existing query parser, matcher, local selection and
snapshot scan. The local flag prevents recursive fanout and retains the same
source-rule Context resolution. Aggregation, labels, grouping inputs, floating
point operation order and selected samples use those existing implementations.
No second storage engine, Lua engine, resident cache or persistent format is
introduced. The protocol is read-only and keeps the store's existing snapshot
and durability contracts.

Replies contain a version marker and rows with key, label pairs, an ordinary
sample block, and an array of aggregation-column blocks. Each sample is exactly
16 bytes: little-endian u64 timestamp and little-endian IEEE f64 bits. The
receiver checks versions, row shapes, column count and block divisibility,
then uses the ordinary coordinator grouping and response formatting.

For multi-aggregation COUNT, each shard selects the same timestamp union as
`read::aligned`, including sparse columns, reverse order, duplicate timestamp
last-value semantics and NaN payloads. Trimming happens before each result is
charged to the retained query budget; discarded sample capacity is released.
COUNT zero does not retain or transport full columns. An independent oracle
compares final timestamp/value bits with the preexisting alignment function.

## ACL, logical databases, budgets and failures

- There is no caller identity field in the envelope. Ordinary connection AUTH
  determines its authority; original TS command and key grants are rechecked.
- The coordinator obtains the named caller's remote key grants with ACL GETUSER
  and the native query in the same MULTI/EXEC command scope, preserving the
  prior ACL/data boundary. It does not add COMMAND INFO permission requirements.
- A source Context dependency follows the original destination-query semantics;
  querying a permitted destination does not add a separate source-key read
  requirement. Explicitly matching an unreadable series still returns NOPERM.
- Queue-time native plans retain an absolute deadline. The handler takes the
  minimum enclosing deadline and never resets the queue wait. Its boxed payload
  preserves the ordinary Keys enum size and is allocated only for this RPC.
- Per-peer worker threads enter the same deadline TLS before CPU decoding;
  socket writes/reads, batches and final completion check the same absolute
  deadline. Native scans and sample loops check it periodically.
- Nonzero logical databases issue SELECT on every fresh native or fallback
  connection. SELECT errors propagate; there is no silent DB0 fallback.
  Database zero adds no SELECT round trip.
- Automatic topology uses F's checked topology under one State lock. Explicit
  topology also refuses a bound fenced Cluster. Explicit topology without a
  Cluster remains supported. Dispatch and direct native execution reject the
  same CLUSTERDOWN condition, and remote CLUSTERDOWN keeps its error code.
- Existing frame and retained-query budgets remain active. Malformed native
  replies and ordinary execution errors do not trigger compatibility retries.

## Old peers and disabled capabilities

Only an explicit unknown native command or unsupported protocol version retries
using the existing portable EVAL_RO script on a fresh connection under the same
deadline. The script asks the old peer to compute its actual live Context;
when LATEST output needs an integer timestamp at or above the binary64 exactness
boundary, it returns an explicit error rather than substituting DUMP data.

New Nazo builds without the TimeSeries feature return `NAZOTS_DISABLED` for
this private RPC both directly and when queued in MULTI. These are cold unknown
command branches; the absent capability has no active catalog or engine. This
error is terminal and never activates the Lua fallback. Historical peers without
this marker still have only their old unknown-command capability signal; they
cannot be distinguished perfectly without an additional capability permission.

The sender's absolute deadline bounds old-peer transport and local decoding.
It cannot forcibly interrupt all CPU work of a historical remote Lua engine.
Do not report this compatibility limitation as strict remote cancellation.

## Validation written in this candidate

- Native sample codec: complete timestamp-bit cases, NaN payloads, signed zero,
  infinities, subnormal bits, empty columns and binary labels/keys.
- Bad versions, envelope/row shapes, truncated sample blocks, wrong aggregation
  column counts, overflow limits and unsupported/error classification.
- The two-history retention/LATEST/DUMP counterexample and explicit legacy error.
- Embedded ACL denial, destination-only grants, queue-time permission revocation,
  write-envelope rejection, Lua rejection and unauthenticated rejection.
- Deadline nesting, queue absolute capture and ordinary Keys enum size.
- Frozen alignment oracle for COUNT, forward/reverse ordering, holes, duplicate
  timestamps and exact floating bits; retained capacity checks for COUNT 0/1.
- Embedded RESP2/RESP3 exact large timestamps, raw filter syntax and DB7 isolation.
- Actual TCP fanout in RESP2/RESP3 versus embedded query output, both explicitly
  configured peers, one-peer topology, DB0/DB7 isolation, large LATEST SUM/AVG/TWA,
  multiple aggregators, empty buckets, COUNT and grouping. The peer command stats
  also check that native fanout did not issue EVAL.
- Feature-off TCP direct/MULTI `NAZOTS_DISABLED` and transaction abort behavior.
- F's real prepare/publication/rename failure fixtures check TS.QUERYINDEX,
  TS.MGET, TS.MRANGE, native execution and admission against CLUSTERDOWN.

At the handoff point these are source tests, not execution results. Only
rustfmt parsing/formatting and `git diff --check` were run locally. No local
compilation, tests, performance load or heavy lock were used. Full CI must run
clippy with `-D warnings`, the all-feature suite and the disabled-TimeSeries
matrix before correctness is claimed. No throughput, P99, CPU, memory or
persistence-reopen performance claim is made for this unmeasured tree.

The repository's `docs/convergence/source-manifest.json` is regenerated with
`python3 tools/source_manifest.py freeze`, then checked with its `check` action.
Any subsequent source or test edit requires another freeze before CI.

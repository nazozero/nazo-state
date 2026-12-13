# A independent H24/H25 review and combination plan

H evidence: `f46e52b70f42342ce9692362e62e5feb3ac2c781`, canonical
`research/pr158-session-h-joint/j24` and `j25`. No H host was used and no
measurement was repeated. Independent source commits have sole parent e711:
H24 `484175370e2d6a975fd2cde19459634916284b0e`, H25
`85f0e73ca8d2d9b8517109306fc73fd0652ac825`. Each source CI has 16 successes
and two conditional skips (49093231108 and 49091616118).

## Read-only replay

`h24_h25_replay.py` verifies original byte-preserving JSONL hashes and row
counts before parsing, complete six-round cells, paired fixed work, QPS
arithmetic and quantile ordering. All 2,342 archived rows pass: H24 840 and
H25 1,224 noninstrumented timing windows. A's independent medians and AA
absolute deviations match H's j9 reporter for 648 metric-cells to its six
decimal output. `h24-h25-evidence/replay.json.gz` retains A's full results;
the original compressed rows remain at the canonical H Git paths.

Candidate src/crates identities and Cargo.lock agree with the independent
source commits. H receipts name actual ELF hashes/Build IDs and same-file
TCP anchor/self pairs. A has not rehashed H's large ELF bytes. H25 did not
separately list an embedded self hash. H's 7670225969 follow-up verified on
both hosts that short/large and cadence launchers map self and anchor to the
same actual path and default arguments, with saved script/ELF hashes matching.
The file receipt is pending H's next evidence commit; no H25 rerun occurred.
A's upcoming combination requires its own
byte-verified products and exact same-file AA. Release profile verification
will use A's actual rustc commands, not only a release build log heading.

## H25 decision

Qualify the independent increment for combination, subject to combined
default-product correctness and performance. Source reasoning and the Redis
8.12 conservative CPU estimate contract are in `H25_REVIEW.md`. No f075
binding, counter or INFO increment is selected; do not also apply e40.

- Both hosts: 108/108 continuous short/large command-interface pairs improve
  QPS and CPU. P99 improves 108/108 on iqu, 107/108 on pu5; P99.9 106/108 and
  101/108. Per-cell median short-panel changes: iqu QPS +37.274%, CPU -27.068%,
  P99 -32.954%; pu5 +32.180%, -24.617%, -20.132%.
- Four-caller request SET 64 B on iqu: total PSS +5.121% paired, 5/6 adverse,
  AA absolute median 4.815%; absolute medians 7,800 to 8,184 KiB, anonymous
  PSS 2,200 both. Do not discard file-backed residency. Pu5 total PSS rises
  in most continuous pairs; only 34/108 improve. Connection size +32 B.
- Single intermittent mixed command on pu5: CPU 6,871.82 to 7,106.01 ns,
  with no throughput improvement. Sparse calls still require fresh samples.
- TCP does not establish a benefit: iqu only 16/48 QPS, 17/48 CPU and 17/48
  P99 pairs favorable; pu5 is strongly variable. Native Store has no field
  or sampling change and cannot inherit these command-interface gains.
- A checked recorded reset/count/digest equality, RESP2/3 slow-log shape and
  blocked ~35 ms tracking-on/off/on events 1/0/1 for both binaries/hosts.
  Test summaries each total 346 successes, zero failures, including repeated
  configurations rather than 346 distinct cases.

The eight-microsecond checkpoint age is not a CPU error bound. Keep J22's
1,003 us difference and threshold counterexamples. CPU estimates may include
earlier same-thread work; exact counters, RESET and wall intervals do not.

## H24 decision

Qualify the stable independent increment for combination. Only whole-second
access ages use the coarse monotonic clock; TTL, wall latency, publication,
WAL/ACK and counters are unchanged. Each real access and CAS retry still
obtains its own timestamp. Source inspection confirms metadata is read before
the timestamp, including retries. Other platforms keep the prior Instant path.

A read Redis 8.12 `evict.c`: access age/eviction use an approximate LRU clock,
including its cached server clock. A millisecond-scale boundary shift in a
whole-second access field is compatible with this approximate contract, not
permission to relax TTL or counters. IDLETIME, LFU decay and eviction ties
can differ at a second boundary. No universal resolution or error bound is
claimed from these two Linux x86-64 observations.

- Ordinary TCP GET/SET/MGET/mix: CPU improves 48/48 paired rounds over both
  hosts. Iqu QPS +3.508/+4.271/+10.120/+4.990%, CPU
  -3.441/-4.373/-9.372/-4.758%, all 24 QPS/CPU/P99 pairs favorable.
- Pu5 MGET/mix paired QPS -3.32/-3.10% remain adverse. Do not require equal
  absolute results or signs across shared hosts; compare each to its own
  baseline and retain its AA. No attribution to scheduling is established.
- Iqu 4 KiB GET P64: P99.9 +8.657%, 5/6 adverse; AA absolute median 2.828%.
  Absolute medians 460,975.5 to 486,070 ns. This is an explicit combination
  review risk, not automatically noise. PING also has QPS -0.76%/CPU +0.29%.
- Rejected coarse/fine/coarse switching produced 16,777,215 seconds false
  idle in the injected control. Stable permanently falls back to fine
  monotonic time; both recorded control outputs are 0 to 0. This is fault
  injection, not an observed OS failure frequency.

## Frozen combination scope

Product = PR `cfade0b1` tracking Scope v2 + exactly the five H24/H25 production
files. Storage/admission/Lua experiments previously held remain absent.
One actual default O3/ThinLTO/CGU1/debug1 producer, then 228 TCP and 354
embedded windows on A's existing independent Actions resources, six balanced
rounds with exact same-file AA. Parent product is producer 49089967796,
source 9366581f, whose production trees are exactly current PR cfade0b1.
The distinction remains recorded; do not relabel that older source commit.

Main remains 6b95449d and its frozen product 49051992513. Native is measured
because H24 changes core source; Commands and TCP remain separately reported.
Main Native driver is linked from its retained default library before any
measurement. The unchanged TCP client/embedded sampling source is used in
all arms. A successor reporter adds already recorded P99.9; historical
reporter and outputs keep their identities. No leaf gains are added together.

No PR integration of this combination is approved yet. Global acceptance
still FAILS: previous tracking-only ordinary TCP/main QPS deficits were
36.80/41.13/38.12/38.06%; Native variable-write failure remains with H J26.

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

## Combined evidence and adoption

Source `6e3e7b70`, controller `362a4967`, producer `49096232017`, measurement
`49097718397`. Source/controller CI each completed 16 successes/2 conditional
skips. All four full ELF hashes, Build IDs and actual rustc O3/ThinLTO/CGU1/
debug1 commands were independently checked. All 582 windows completed with
zero steal; work arithmetic, same-file self mapping, paired work and quantile
ordering pass. The three report outputs for each surface replay byte-for-byte.
`combined-evidence/` retains raw small artifacts, product and review receipts.

Relative to the accepted tracking-only parent, ordinary TCP GET/SET/MGET/mix
QPS changes are +2.336/+4.909/+9.849/+3.959%, CPU -4.012/-4.534/-8.604/-2.638%,
P99 -4.088/-4.645/-8.106/-1.900%. Four-caller Commands QPS
+21.432/+31.824/+28.379/+23.432%, CPU -22.260/-23.562/-22.465/-21.216%.
All 36 Commands QPS and CPU pairs favor the candidate. These are measured
combination changes, not a sum of leaf gains.

Limits and adverse outcomes remain part of the adoption decision:

- Native four-caller MGET: QPS -1.324%, CPU +1.272%, P99 +1.816% (5/6 adverse
  P99 signs; AA +1.252%). Native varset QPS -1.936%, CPU +1.707% with mixed
  signs. No Native gain is claimed from H25.
- Every Commands cell has higher median total PSS (+34.5 to +290 KiB), with
  anonymous deltas 0 to +4 KiB. Single-caller GET PSS +3.678%, 4/6 adverse,
  AA 0.189%; mixed four-caller +139.5 KiB, 5/6 adverse. TCP active-control
  total PSS +94 KiB, 5/6 adverse; SET +85.5 KiB, 5/6. No memory saving claim.
- TCP P1 QPS AA +14.343% and P99 -9.161%; Native four-caller GET QPS AA
  +5.687% and single-caller SET -9.851%. These cells cannot confirm small
  gains. Mixed TCP P99.9 AA -6.853% also limits tail interpretation. AA is
  exposed, never subtracted or used to discard inconvenient windows.
- Combination 4 KiB P64 P99.9 is -3.572% with 3/6 adverse signs and AA
  -3.979%. This does not erase H24's separate +8.657% counterexample.

A selected these two independent increments because the Commands improvement
is broad, ordinary TCP improves in this combination, and the explicitly
retained local regressions do not erase their general value. PR integration
is H24 `b8b7a2e7` then H25 `3484d69a`; production trees exactly match measured
source6e3: src75e65c80, cratesa932cbdc. Only the five production paths and their
manifest entries changed. No f075 package or unrelated candidate was merged.
Fresh PR CI is checked separately; product traffic is not rerun for identical
production trees.

Global acceptance still FAILS: this host's candidate/main ordinary TCP QPS
-42.30/-48.17/-26.34/-47.10%, CPU +74.85/+94.76/+35.22/+99.64%. Native varset
QPS -61.76%, CPU +164.53%, P99 +92.92%. Compare within this host only, not
against earlier host absolute throughput. H J26 retains Native ownership.

The separate diagnostic run49097718325 completed GET/SET/MGET/mix with the
same combined server ELF and valid reply oracles; it is not acceptance data.
Its raw artifact16670180451 hash and compact reports are retained. Sampling
still shows Read cleanup and command wrappers. Percentages are attribution,
not additive estimates of recoverable performance.

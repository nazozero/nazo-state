# PR #158 — Session B native storage research

Session B owns the independently measured native list / sorted-set algorithm
changes. Session A owns shared architecture and integration into PR #158.
The integration PR and main are not modified by this branch.

Original source foundation (retained unchanged):

- main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`
- PR head: `3207c15d75d926846fde6d3e368d4de81a4dca3d`
- branch: `research/pr158-session-b-native-cost-20261211`
- A's recovered LINDEX source handoff:
  `6d75bbf7fca125e116bce124f4f10c1c24463a59`,
  `research/pr158-session-a/recovered-handoffs-20261211/`.

The previous LINDEX executable and full logs did not survive the executor reset.
The recovered patch is an input to new validation, not inherited performance
acceptance. Its original candidate identity was `9ef5dbc3b5de15a2e9950b5c7bfa2c8816c41523`.

## This branch: independent list ownership study

The workflow `Session B list ownership paired study` runs only on
`research/pr158-session-b-read-benchmark-20261211` (or an explicit manual
workflow dispatch). It has its own concurrency group and output directory.
The earlier pop/ring-skip study keeps its original branch filter; publishing
this branch does not start that earlier workflow again.

The three frozen build inputs are:

| Role | Commit | Git tree |
| --- | --- | --- |
| baseline, including pop and ring skip | `ab91cbfbacecb87ceab32cf4c63e83002dab3a88` | `8e5f00e44b3cb30480d318313fb14091c094c679` |
| recovered single-element read | `d11f69d67cd58b57f84c9b48436798dd5819edcd` | `2d694574fe584e9390115d3e4d1b3899d1cf0494` |
| selected Cow ownership transfer | `67e1bdf69e9a1fad63817f24af2746038a004d20` | `5647a01f68150fb76bb2bfd9e8e4a7963f494222` |

Both stages use the same frozen measurement implementation as the earlier
study. Only this branch's `ci_study.py` configuration and explanatory text
change. Each stage first builds its candidate from the same private source
path, then runs RESP2/3 correctness in Memory, Write and Sync. Durable
correctness still requires exact state after acknowledged operations,
SIGKILL and reopening.

| Adjacent comparison | Native cases | TCP Memory / Write / Sync | Allocation cases |
| --- | ---: | ---: | ---: |
| baseline → recovered read | 24 list + 4 controls | 14 / 5 / 5 | 6 |
| recovered read → selected ownership | 10 list + 4 controls | 14 / 5 / 5 | 5 |

Every performance panel runs four same-ELF A/A pairs immediately before six
A/B pairs, with balanced AB/BA order, a recorded seed and 400 ms requested
intervals. Native uses one cycle per latency sample; TCP uses pipeline 16.
This schedules 1,800 performance cells, 22 allocation diagnostics and six
candidate correctness exercises. The requested timing intervals sum to
724.4 seconds; caps can shorten cells, so this is not a guaranteed realized
minimum. Complete builds, fixture setup, correctness and artifact checks add
to the elapsed time. The monotonic study budget is 52 minutes within a
55-minute workflow job; exhaustion fails explicitly instead of shortening
the declared case list.

The owned stage changes only `Native::lindex`. Its TCP LINDEX cases run the
unchanged visitor and are controls. They cannot establish a TCP ownership
improvement. Likewise, the list-owned Native suite deliberately includes
contiguous reads alongside legally wrapped selected payloads. Allocation
counts are separate diagnostic binaries, never the normal timing binaries.
The first stage also retains LRANGE and skipped-record cases as controls.

The remote runner owns a private target directory and lock and builds the
same complete feature set and bounded release profile for all three refs.
Measurements are serial within that runner. Results from another workflow
runner are not combined as absolute throughputs or latencies. Every source,
Cargo artifact, executable, command, response/state check and failure keeps
its original receipt. Artifact upload runs on failure as well as success;
failed server and wire logs are included even when they live below a store
directory. A/A drift or insufficient tail samples qualifies interpretation
without suppressing A/B execution or deleting unfavorable observations.

To inspect this exact schedule without starting builds or subprocesses:

```sh
python3 tools/research/pr158_session_b/ci_study.py \
  --repo . --output /tmp/session-b-read-plan-only --plan-only
```

This source configuration and existing CI gates do not by themselves
establish an improvement. Adoption requires the completed raw measurements
and an assessment of controls, allocation effects, tail resolution and
correctness on the actual frozen candidate artifacts.

## Preserved boundaries

ZPOP still parses every row and calls the complete-pack validator, including
count zero. Only selected members are materialized; an unchanged prefix or
suffix is copied once into an exactly sized retained value. The encoded bytes,
including noncanonical but decodable order, duplicate members and signed-zero
bits, remain the same as the previous implementation. Nothing changes the
backend edit/transaction, TTL, no-evict, observer or WAL boundaries.

Ring `skip` checks the same header/trailer lengths and advances the same cursor
as discarding `one`, without constructing an unused owned payload when the
payload crosses the physical ring boundary. Ordinary `one` retains its former
validation/materialization/advance order. LRANGE and LTRIM use the new skip
operation; the storage encoding and patch protocol are unchanged.

The single-element read handoff removes the outer LINDEX result vector and the
right-to-left one-element scratch vector. It must be tested on top of ring skip
as well as against the original public read path.

A further independent candidate takes the selected `Cow` with `into_owned`.
The backend read, list opening, range normalization, equal-distance left-side
choice, skipped-record validation and selected-record validation remain the
same. A selected wrapped payload already owns a separate allocation; moving it
avoids an additional copy. A contiguous payload is still copied before the
read guard ends. This changes the Native `LINDEX` API only: the TCP command
already calls `visit_lrange` directly. Separate common tests cover returned
value independence after modification/deletion/backend drop, tied traversal
direction, unvisited corruption and extreme-index error precedence.

## Counterexamples retained

1. A proposed direct single-member `ZADD`-options path was deferred. Existing
   `by_member` collapses arbitrary duplicate members, retaining the last score,
   before an actual rewrite. Score order or adjacency does not establish global
   member uniqueness. A successful direct rewrite cannot assume canonical raw
   storage, while a separate full preflight can transfer cost to successful
   writes. This branch does not silently impose that invariant.
2. Empty observer state after a Lua scope can leave Tracking allocated. A safe
   retirement candidate would need empty observers, no live key registrations
   and zero Search epoch under the same shard write lock. A nonzero epoch cannot
   be reset because an external stamp may still exist. Repeated EVAL/write cycles
   can make retirement add allocation and deallocation on every cycle. No
   Tracking retirement change is included on the strength of empty-state
   inspection alone.
3. Existing queue8/SET and mixed50 regressions from the earlier native-causal and
   no-op-accounting studies are not erased by a favorable list or sorted-set
   cell. The old 273/108-cell studies are referenced, not rerun for a new best
   result. Ordinary queue8, GET, SET and mixed50 remain controls here.
4. The TCP server's second positional argument is a connection admission limit,
   not a thread count. It also bounds worker count via available parallelism.
   Actual argv and CPU affinity are part of every TCP observation.

## Build contract and isolation

`build.py` freezes an actual complete default service build and records its
core artifact and feature union. B's bounded profile is **O3, LTO off, debug=0,
CGU=128 for every package**, with Rust 1.100.0 and the checked-in lockfile. It is
not the repository's ThinLTO release profile or Session C's ci-release profile.
Only artifacts built with the same contract are paired.

The all-feature core test build uses O0 and debug=0. Its results establish
correctness; its speed is not used as production performance evidence.
Dependencies come from the checksum-verified locked vendor cache. No dependency
version or Cargo.lock change is required by the algorithm candidates.

Compilation and measurement use the shared nonblocking exclusive lock:
`/workspace/scratch/pr158-coordination/heavy.lock`. A busy lock returns 75.
CPU samples are never taken concurrently with another coordinated build or
benchmark. Separate worktrees and immutable artifact directories preserve
each source and ELF identity. Source hashes are checked before and after build.

The executor wall clock differed from the actual UTC clock used in PR comments.
Manifests keep the clock-tool observation separate from executor wall time;
durations use a monotonic clock. No executor wall timestamp is presented as an
actual UTC collaboration timestamp.

## Native measurement

`native_probe.rs` uses the real `Native<ByteStore>` API. It is linked against
the exact core artifact from the complete default server build. Setup and
warmup are excluded from measured time and reported separately.

- ZPOP cycles include the real ZADD restoration and verification. A positive
  pop therefore counts two commands per cycle. Zero-count Native pop counts
  one; it does not call an invalid empty ZADD.
- Wrapped list fixtures use public RPUSH/LPOP rotations. The driver then reads
  the actual native bytes to prove that the intended payload crosses the ring
  boundary. It never writes an artificial raw ring image to manufacture a hit.
- Every returned value is verified in the measured loop. Complete final state
  is verified afterward. Histograms have fixed capacity and do not grow with a
  faster arm's sample count.
- P99 is a **whole-batch closed-loop histogram upper bound**, with at most
  1/128 relative bin width. `--batch 1` reports a single complete cycle; positive
  pop and queue cycles still contain two commands. It is not open-loop queueing
  latency or a per-command quantile obtained by dividing a batch quantile.
- CPU and RSS include the Native driver and its model.
- Cells with fewer than 100 completed latency samples retain their raw values
  but carry a P99-resolution warning. Native RSS is reported; this probe does
  not claim to have sampled PSS.

The allocation-counting ELF is separate from the normal performance ELF. It
counts System allocator calls and requested bytes for the complete cycle, not
only the edited helper. Its timing is diagnostic and is never substituted for
normal performance. The product allocator is not modified.

`run_native.py` checks the two manifests, driver source, Rust version, profile,
actual core features and ELF hashes. It alternates AB/BA within immediately
adjacent pairs and shuffles case order with a recorded seed. Same-ELF A/A is
reported separately, without subtracting its drift from A/B. All failures and
unfavorable observations remain in the JSONL output.

Example after frozen manifests exist:

```sh
python3 tools/research/pr158_session_b/run_native.py \
  --parent /absolute/parent/manifest.json \
  --candidate /absolute/pop/manifest.json \
  --suite pop --rounds 6 --duration-ms 400 --cpu 0 \
  --lock /workspace/scratch/pr158-coordination/heavy.lock \
  --actual-time 'ACTUAL_UTC_FROM_CLOCK_TOOL' \
  --out /absolute/evidence/pop.jsonl
```

## TCP and recovery verification

`tcp_probe.py` starts the real complete service executable. Its focused
correctness exercise covers RESP2/3, ZPOP/ZMPOP, LRANGE/LTRIM, wrong types,
count-zero and empty ranges, WATCH/EXEC, exact absolute TTL and no-evict.
Write/Sync are reopened only after all mutation responses were acknowledged
and the process was killed. This checks process-crash recovery, not loss of
power or storage hardware failure. Persistent runs use the workspace disk.

The full logical state and DUMP bytes are compared, not just result counts.
Large repeated performance states are represented in the evidence by SHA-256
receipts only after the complete in-memory comparison succeeds. DUMP serializes
logical values and cannot prove native ring geometry; only the corresponding
Native fixture does so. This distinction is explicit in TCP result fields.

The normal timing path uses the separate pure-standard-library `wire_probe.rs`
client via `--wire-driver`. Its complete expected response comes from the known
fixture, not a captured server response. It preallocates buffers and a fixed
histogram, checks every response byte and uses explicit ready/finished barriers
so the Python supervisor samples the same server measurement interval. The
wire executable has its own O3/off/0/128 build receipt even when that receipt
is carried by an O0 unit-test build manifest. The Python connection closes
before the Rust measurement connection opens; a new Python connection then
checks complete final state and, for durable modes, the reopened state.

The fallback Python timing mode checks every protocol response and includes
client validation in its batch time. Both modes are closed-loop client/server
measurements and do not by themselves establish server saturation. The server
and client CPU figures are retained to expose client bottlenecks. Each pop
TCP cycle includes ZPOP and ZADD, including an unchanged ZADD in the zero-count
case; do not compare its command count directly to the one-command Native
zero-count workload. List reads contain one LRANGE or LINDEX per cycle. TCP
P99 is the whole-pipeline histogram upper bound, not an individual command's
quantile. `--pipeline 1` can measure a complete single cycle without dividing
a wider pipeline quantile.

`run_tcp.py` checks the actual full-service Cargo artifacts and feature unions,
both service ELF hashes, the optional independent wire build receipt, all
actual argv/affinity/mode fields, full replies, terminal states and durable
reopen receipts. It shuffles case order and alternates AB/BA in adjacent pairs.
SIGTERM, timeouts and nonzero probe exits clean up only the owned process group
and preserve failure evidence. Same-ELF A/A remains a separate descriptive
observation; it is never subtracted from an A/B ratio.

Owned failed stores and logs are retained; successful temporary stores are
removed. WAL budgets stop oversized cells explicitly. A capped cell and a
cell with fewer than 100 latency samples are marked rather than represented
as a full-duration, well-resolved P99 measurement.

The first verification receipt is in
`research/pr158-session-b/20261211/VERIFICATION.md`. Its 39 Native fixtures,
14 Rust TCP fixtures and 1,889 RESP request/reply observations use the frozen
parent and deliberately ineligible 1 ms timing; they establish driver wiring,
not candidate performance. Original Native preflight rows retain a stale
`case.batch=16` planning field while actual argv and `raw.batch_cycles` are 1;
the receipt documents this inconsistency rather than rewriting raw evidence.

Actual candidate results and adoption decisions belong in the accompanying
evidence record after execution. The existence of a workflow, source candidate
or successful correctness CI is not a claim that a regression was eliminated.

# Compiled-body R2: fixed-phase supplement, new draft R1

Status: source-only draft. No formatter, compiler, linker, Rust binary, product,
test, runtime helper, benchmark, CI job, commit, or ref was executed/created by
this work. Only fixed Git source reads, pure in-memory data/identity construction,
and unreferenced Git blob writes were used. This is not the lost Rust append.

## Outcome and exact scope

The existing driver cannot honestly expose calls 1, 2 and 3 as three independent
phases. Its MS=0 input is rejected; its warmup is literally four batches; it has
no custom script argument. Setting MIN_BATCHES=1 cannot remove the four warmup
batches or make an under-duration original warm result valid.

Keep the existing ordinary 837 plus Lua 540 cells entirely unchanged. Their
500 ms, minimum 1000 batches, caps, deadlines, phase accounting, persistence
verification, whole-batch P99 and all adverse controls remain the acceptance
evidence. The new source below is a separate fixed-call diagnostic. It has no
steady-state throughput result and always reports p99_reportable=false.

The current proposal is 144 ordinal cells plus 72 lifecycle cells: four fixed
fixtures x two methods x two surfaces x three roles x three repeats, and four
lifecycle scenarios x two surfaces x three roles x three repeats. This is a
coverage proposal, not an authorized/frozen execution order. A TCP-only first
implementation can cover the already built service without rebuilding it.
Do not silently call that partial surface the whole 216-cell proposal.

Exact normal source pair:

- Parent: 639b16925e0bbbf395a519a79e58d81310f922b8
  / tree d13ca749004438ed6ebee100ac76baebae957626.
- Candidate: ebe138e483e6f00db40a590fb00779f72773182e
  / tree dc858910ff6925d7f30b559165727041a4ace4f1.
- Builder: 27e5f37d4d0e51001d1cefe89327ddce89d7a216
  / tree 4332e54700fcb748959597a754b0ed75cf858b53,
  tools/research/pr158_lua_compiled_body_r2_service_build_r1.
- No Worker, Completion, LRU or undump candidate is stacked here.

## What the unchanged driver can and cannot tell us

The inspected driver is Git blob 8cfdf437887849c3d492e5f40043de2e63f0443b,
22218 bytes, SHA256
9ec8f36dd7d9a2afc2b126ee5a8bb0745189a5ec392c2033f5c82e7afbb93f66.
It is exactly equal to the prior 1377-panel driver.

At pipeline=1, prepared -> first_measured contains the first invocation plus
its separate MGET check. The returned first_ns excludes that later MGET, but
the external process-CPU delta includes the validation, checkpoint and driver
bookkeeping. first_measured -> ready contains calls 2 through 5 plus MGET.
ready -> measured starts at call 6. No existing marker separates 2 from 3.

For EVALSHA, preparation runs SCRIPT LOAD and then PING before prepared.
The first SHA invocation can compile/export; the next one can import. These
are source expectations, not a public observed cache-hit signal.

prepare_ready itself occurs after the existing embedded store/runtime/
connection and ordinary setup have been constructed and the histogram
allocated. Its live RSS/PSS cannot identify constructor allocations or final
destructor balances.

See frozen-driver-capability-review.json for exact line and identity anchors.
The former boundary note, blob 06b7929a7d940b44010e6ee6a2e5b4961c74bca9,
is only a recovered description: the old attempted Rust append never executed.

## Small additive implementation

Nine Rust/Lua source files form the draft:

- driver.rs is a separate 226-byte entry point.
- frozen-driver.rs contains the entire exact original 22218-byte driver,
  followed by a 61-byte child-module declaration. Removing that suffix
  recovers the original file byte for byte. Its main and measure are not
  invoked by the new entry point.
- supplement-body.rs is the fixed-call plan and checkpoint implementation.
  It reuses the original private Batch/RESP encoding, exact reply comparison,
  std TCP types and embedded borrowed request calls through the child module.
- fixture-digests.rs contains the SHA1 identities of the new deterministic
  scripts. It does not implement a product cache or special hashing rule.
- The five original read.lua/write_read.lua/set_value.lua/compute.lua/library.lua
  files are copied byte for byte solely because frozen-driver.rs includes them.

There is no new warm timing loop, generic observer framework, modified product
API, source-cache introspection command, mutable environment capability flag,
unsafe block, allocator implementation, or cache-branch counter in this draft.

New fixed CLI shape:

    supplement MODE TARGET SCENARIO METHOD

MODE is tcp or, when linked with embedded_commands, memory. TCP TARGET is the
port of an exact fresh service; memory TARGET must be "-". METHOD is eval or
evalsha for a named ordinal fixture, or none for a lifecycle scenario. This
new entry point accepts no duration/minimum-batch override. The old driver
and its build/manifest source identities remain untouched.

The source is ready for static review. It is not claimed to compile. In
particular the extra module/private-access and embedded lifetime paths still
require root's actual compile gate before any runtime use.

## Ordinal fixtures and phases

New fixture bytes are specified by the Rust generators and their SHA1/SHA256
identities in PLAN.json, not reconstructed from remembered old source sizes.

| Fixture | New source bytes | Purpose |
| --- | ---: | --- |
| tiny | 9 | Small body, exact return 7 |
| parse_heavy | 5041 | 256 explicit additions, exact return 32896 |
| over_image_limit | 73751 | 72 KiB used string literal, exact length return |
| large_comment | 73751 | Same source length but comment-heavy, exact return 7 |

For EVAL the first public operation after connection/runtime construction is
the first EVAL. No initial SCRIPT FLUSH/EXISTS prewarms the Lua owner. The
outer runner must establish a fresh owner/process for every cell. For SHA,
SCRIPT LOAD and its PING fence each get their own phase.

Calls 1/2/3 are separately checked and timed. After them the sequence checks
source existence, runs FLUSH SYNC, proves absence and exact NOSCRIPT, performs
three post-FLUSH EVALs, runs FLUSH ASYNC, then checks absence and NOSCRIPT again.

The first EVAL is intended to compile text; the second can compile plus export;
the third can import into a fresh VM. A capacity refusal or other product
decision may prevent that. Normal data must retain ordinal labels instead
of substituting unobserved "export succeeded" or "import hit" labels.

SCRIPT LOAD does not export the image in the current production implementation.
Consequently SHA first-call and second-call phases are not the same states as
EVAL first-call and second-call phases. Both schedules preserve the real
public sequence, not a manufactured common internal state.

## Lifecycle scenarios

The complete fixed phase vectors (including exact request/reply lengths and
hashes) are in reference-vectors.json. That file was constructed independently
as offline RESP data; it is not output from the new Rust code.

| Scenario | Public commands | Checkpoints with commands | Meaning |
| --- | ---: | ---: | --- |
| lru_501 | 2509 | 14 | Fill/repeat/import 500 unpinned sources, add 501st, verify actual source eviction, repopulate, flush |
| pinned_501 | 1517 | 17 | LOAD 501 pinned sources, invoke/repeat, check all sources remain, flush/reload |
| flush_32 | 166 | 100 | 32 three-call groups and alternating SYNC/ASYNC FLUSH, exact NOSCRIPT after each, final reuse |
| byte_pressure_4m | 525 | 15 | 86 used 48 KiB string literals, repeat, SHA, flush, refill, flush again |

The flush_32 three-call subphase is reported as a whole three-call interval.
It is not three independent latency samples. The separate ordinal scenarios
provide the individual call boundaries.

86 * 49152 = 4227072 literal bytes, exceeding the 4194304-byte retention limit
while remaining below the 500-image count limit. This is a real encoded-body
pressure design, not a large-comment source-only test. However admission is
charged by Vec.capacity(), not source length or serialized length. Normal
public results cannot prove the exact encoded capacity, admitted image count,
first refusal, or amount still retained. The private owner tests establish
those implementation facts independently.

The largest planned case sends 21179358 request bytes. All fixed counts are
finite, with no duration/minimum sample loop. The previously contemplated
256 MiB warm request cap is therefore irrelevant here; we do not use a short
warm run to declare success. Existing 1377 caps and deadlines are unchanged.

## Resource and timing boundaries

All script bodies, request/expected-response frames, lifecycle plans and record
capacity are prepared before harness_ready. Reused Batch entries avoid repeated
harness frame construction during command phases. A live harness remains in
the process throughout; batch_request_payload_bytes_stored reports logical
buffer lengths, not allocator capacities or total heap ownership.

Embedded sequence:

    harness_ready -> store_constructed -> runtime_constructed
    -> connection_constructed -> all command phases
    -> connection_dropped -> runtime_dropped -> store_dropped -> complete

Those are real public object creation/drop calls while the driver process is
still alive. Response Vec release is inside each public-call wall interval.
The runtime/connection/store destructor intervals are separately reported.

TCP sequence:

    harness_ready -> transport_connected -> all command phases
    -> transport_dropped -> driver complete

The service is still a separate live process at driver complete. The outer
runner must separately stop, wait for and prove quiescence of its owned service
and retain its exit status. Closing a TCP socket is not proof of service
destructor completion or a zero final allocation balance.

Each barrier emits exactly ONE cumulative JSON line and then uses the original
one-line ACK protocol. JSON construction, external sampling and ACK waiting
are outside the direct call-wall interval. The external process-CPU window
can include checkpoint I/O, validation, scheduler work and all participating
threads. Retain the actual CPU clock/tick resolution. A zero CPU tick delta
must not become "zero CPU cost".

The collector must capture server/client identities, actual affinity masks and
all task scopes at every declared boundary, then retain the raw observations.
It must account for TIDs appearing/disappearing, not silently discard their
cost. Fixed one-call wall intervals are not cold P99. Repeated fixed intervals
can be listed and paired descriptively; they are not a warm steady-state
latency distribution.

No new collector/CI wrapper has been implemented in this packet. Root can
adapt the already reviewed owned supervisor and process sampler once the
minimal linking/reuse decision is made. It must follow this actual phase
sequence rather than reuse the old five-phase reader unchanged.

## What still needs another observation scope

1. Allocation counts/allocated bytes: not implemented. No exact readable
   allocator/TLS prefix was available to this agent. Use a separately reviewed
   observer linked to the same actual normal closure and report its instrumentation
   overhead separately. RSS/PSS are not allocation counts.
2. Invalid or quota-rejected compiled-image import: only private tests can
   force the cached image or import quota. The existing
   failed_internal_image_uses_source_once_and_respects_source_eviction and
   optional_export_refusal_keeps_the_original_compilation_usable cover these
   semantic conditions in source. This packet does not assert new execution
   or matched normal performance of those private branches.
3. A held Arc<Image> spanning FLUSH: Prepared::new drops its temporary image
   lease before it returns Prepared. A long-running public Lua callback is
   not a deterministic retained-image lease. The existing
   retained_image_limits_include_leases_across_flush_and_final_drop holds
   explicit private Arcs and verifies accounting. Do not label normal public
   post-FLUSH memory as that private state.
4. Exact image count/byte ceilings: private synthetic owner tests prove
   capacity/counter behavior. This normal corpus instead measures the public
   finite command sequence and requires correct replies/source-cache state.
   Do not fabricate a parent Image type or dummy lease just to get an A/B
   private timing number.

No production bench hook or semantic change is proposed to fill these gaps.

## Normal build and artifact reuse

The normal builder's checked-in contract is O3, ThinLTO, debug1 and CGU1 for
service and Native, with no target-CPU specialization. Its wire-driver command
does not link nazo_state/nazo_state_server. Therefore a std-only supplemental
wire client can be compiled separately against the exact same toolchain and
used with the already built, independently verified service artifacts.

Embedded request needs the original Native and service rlibs plus every exact
dependency search path. The archive contains six ELF bodies and normal rlib
metadata identities, but not the rlib bodies. If the actual original closure
still exists, it can be checked before/after a supplemental link. Otherwise a
new explicitly authorized normal build extension is required for embedded and
normal-library allocation-observer scope. Do not substitute test/O0 libraries
or claim an old archive is relinkable.

No new normal build is requested by this draft. The root's complete normal
build cost, fresh producer/feature checks, source identities and all failed
attempts must remain visible in any future result. Extra link cost is separately
recorded; never relabel it as a preexisting sixth/seventh driver.

Every comparison uses p0/c0/p1 on the same host. p1 is an exact same parent ELF
alias, not a separately rebuilt control. Preserve c0/p0, c0/p1 and p1/p0, every
block and all adverse phases. Do not pool different surfaces/hosts or hide
the unchanged 1377 negative controls. FCALL and ordinary non-Lua controls
remain in that unchanged panel; this supplement does not replace them.

## Verification and failure boundaries

The driver checks complete RESP replies, source existence and exact NOSCRIPT
at each declared terminal boundary. Any early EOF, wrong byte, unsupported
surface, invalid plan or checkpoint failure prevents full completion.
A failed multi-command batch reports planned counts but completed_commands=null;
it does not guess how many product commands finished.

Partial records/stderr and child exit statuses must remain available. A
driver-level complete line alone is insufficient for an accepted cell: the
outer runner must prove the full declared order, all replies, constructor/
teardown phase record coverage, owned children stopped and exact source/build
identities. No product/API correctness or performance result is claimed here.

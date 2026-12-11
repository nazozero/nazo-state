# Compiled-body supplement: recovered drafting boundary

This is a NEW recovery note written while the executor is offline. It is not the lost Rust append body, not a frozen source packet, and not a claim that the draft compiled or ran. Its purpose is to retain the intended experiment and the exact known failure boundary without inventing the original file bytes.

## Preserved facts

The prospective comparison was common public 639b16925e0bbbf395a519a79e58d81310f922b8 versus compiled-body R2 public ebe138e483e6f00db40a590fb00779f72773182e. It does not stack Worker, Completion, Lua LRU, or undump changes.

The ordinary full build helper was independently published as 27e5f37d4d0e51001d1cefe89327ddce89d7a216, tree 4332e54700fcb748959597a754b0ed75cf858b53. Its existing six-ELF archive retains normal-library identities, not the normal rlib bodies. A new supplemental Rust driver therefore requires a prospective normal build extension that links it while the same verified normal library closure is alive. It cannot be relinked from the old archive alone, and it must not replace the original five drivers or original 1377 panel.

Before the executor failed, source-only setup created recovery/lua-compiled-body-supplement-r1, copied the existing builder/fixtures and prepared two partial source files. The attempted append of the custom Rust implementation failed in CreateProcess with exec-server HTTP 502 before launch. That append did not execute. There was no Rust formatting, compilation, runtime, benchmark, or successful freeze of this supplemental package.

The draft custom append is not available as a complete byte string in the retained state. No historical digest is invented for it. The following description is a reconstruction of the drafting intent; it is not original-source recovery.

## Successfully prepared prefix: reproducible extraction boundary

The original builder driver identity recorded before the interruption was 22,218 bytes, SHA256 9ec8f36dd7d9a2afc2b126ee5a8bb0745189a5ec392c2033f5c82e7afbb93f66.

The partial driver-supplement.rs preparation reused the existing histogram, request construction and exact response checking blocks. Its source extraction boundaries were:

- From the original marker "// The original pr158_performance histogram" up to "fn barrier(".
- From "fn invalid(" up to "#[derive(Clone, Copy, PartialEq, Eq)]".
- From "#[derive(Default)]\nstruct Batch" up to "fn array(".
- From "fn same_reply(" up to "fn measure(".

The new prefix declared only the existing ByteStore import under embedded_commands, standard I/O/TcpStream/time imports, VERSION "pr158-compiled-body-supplement-r1", MAX_ARGV 512, and the exact NOSCRIPT response. No frozen digest was captured for the assembled partial file.

scenario-data.rs was generated from the 501 exact sources "return 100000\n" through "return 100500\n". Each fixture contains its exact SHA1 source digest and integer RESP reply. Its generation took place before any runtime call. No per-file frozen digest was captured.

## Measurement definition retained

144 Memory phase cells:

- Four fixtures: tiny, parse_heavy, over_image_limit, large_comment.
- Methods EVAL and EVALSHA.
- Surfaces TCP one client and EmbeddedCommands borrowed request one client.
- Roles p0/common, c0/body, p1/common.
- Three blocks.
- One request per measured unit; 500 ms target, minimum 1000 units, maximum 60 s, 256 MiB request-byte cap.

Known fixtures:

| Name | Source bytes | Source SHA1 | Expected RESP |
| --- | ---: | --- | --- |
| tiny | 9 | 10f7aaf03d08bc0312c02f978969e733cc619f7ba | :7 CRLF |
| parse_heavy | 2985 | 8575672e720070c416bab1c1c479dffbf8702c01 | :32896 CRLF |
| over_image_limit | 73750 | 2aec53fb184b7b02336e0a86121dc52d7ee56fa3 | :73728 CRLF |
| large_comment | 73750 | aa299a10edb9e9b11fd125398a3679379d922c0f | :7 CRLF |

The EVAL ordinal phases retain first parse, second possible export, third possible import, four warmup calls and measured steady state. EVALSHA first prepares with SCRIPT LOAD plus PING, then retains its own first/second/third/warmup/measured calls. Public ordinal observations do not prove cache import, admission, refusal or allocation counts. Those properties require the already separate private semantic oracles.

Every phase also retains SCRIPT FLUSH, exact NOSCRIPT and SCRIPT EXISTS checks, three post-FLUSH EVAL calls, and actual resource shutdown. Original operations and latency costs are not shifted into an unreported setup phase.

54 fixed lifecycle cells:

- Three scenarios.
- TCP and EmbeddedCommands request surfaces.
- p0/c0/p1.
- Three fresh lifecycle repeats.

### Unpinned 500-to-501 scenario

1. EVAL all 500 sources.
2. EVAL the same 500 again.
3. EVALSHA those 500.
4. SCRIPT EXISTS for all 500.
5. EVAL one new source B.
6. SCRIPT EXISTS for the expected victim, A1 and B.
7. Sequential EVAL thrash of the 500 originals.
8. Rebuild/repeat those 500.
9. SCRIPT FLUSH SYNC.
10. SCRIPT EXISTS for all 501, then exact NOSCRIPT for A0 and B.

Planned command total: 2507. This is a source arithmetic count, not an actual execution result.

### Pinned 501 scenario

1. SCRIPT LOAD all 501 sources, then SCRIPT EXISTS all.
2. EVALSHA all 501 twice.
3. Repeat the last source three times.
4. SCRIPT FLUSH ASYNC.
5. SCRIPT EXISTS all and exact NOSCRIPT for A0 and B.
6. SCRIPT LOAD A0, EVALSHA A0 twice.
7. SCRIPT FLUSH SYNC and a final explicit SCRIPT EXISTS for all.

Planned command total: 1516. The explicit last EXISTS was a draft implementation addition that must be recorded against the frozen definition before approval, not silently treated as an old executed contract.

### Alternating FLUSH scenario

For each of 32 cycles: three EVAL calls, one alternating SYNC/ASYNC FLUSH, then exact NOSCRIPT. End with three EVAL calls leaving live images at drop. Planned command total: 163.

Fixed first-use and lifecycle calls must retain individual observed durations; they are not a P99 sample.

## Unwritten Rust implementation outline

The intended supplement reused the original Batch and same_reply. A Fixture held immutable body/digest/reply byte slices. Stage held explicit named request batches; a Plan selected fixed lifecycle or phase-plus-steady-state execution. All request assembly, expected-reply assembly and host bookkeeping allocations were to be constructed before the relevant product phase.

The planned metrics included elapsed_ns, command count, batch count, request/reply bytes, individual fixed-call durations and an explicit histogram-present flag. A cumulative record retained every earlier phase. A single JSON checkpoint line was to carry the complete phase record before waiting for its exact stdin acknowledgement; no two-line checkpoint scheme was to be introduced.

The planned steady-state loop retained the existing minimum-duration/minimum-sample condition, hard duration and byte caps, alternating prepared batches, exact response validation and the original histogram. It must not be rewritten into a favorable workload-specific loop.

For EmbeddedCommands request, the intended checkpoints were harness_ready, store_constructed, runtime_constructed, connection_constructed, the command phases, connection_dropped, runtime_dropped and store_dropped. The three drops are explicit calls in a still-running process.

For TCP, the intended checkpoints retain client connection establishment and closure, all request phases, then external server termination/reap under the existing owned-process controller. Killing/reaping a TCP server is not evidence of Rust destructor execution, and should never be labelled as such.

The final structured output was intended to follow explicit drops and histogram persistence. It would state only observed reply/final-state results and the recorded counters. No production cache hit, allocation count or retained-image count was exposed or to be fabricated.

## Resource and correctness limits

Process RSS/PSS/HWM are point observations. They are not live heap, leak, per-cache ownership or destructor proofs. Embedded measurements also include the driver's process bookkeeping. First export's temporary dump buffer and all later import costs remain in their actual phases.

Held image leases, capacity accounting across FLUSH and drop, export/import failure and fallback correctness belong to the private tests. Normal production measurement has no special instrumentation hook to assert those internal branches.

The prospective normal-build extension and the Python runner/verifier were not completed. No new profile, feature, quota, cache capacity, concurrency, failure handling or product branch was approved by this recovery note.

## Preservation status

This note may be attached to a recovery checkpoint as a draft boundary record. It must not be installed as a runnable driver or counted as a completed source packet, successful gate, actual sample set or accepted optimization.

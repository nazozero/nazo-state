# Session D: complete cache-hit identity cost

Declared 2026-12-11 before this performance experiment. The executable protocol
is `tools/redis_compat/evalsha_protocol.json`. The study preserves the existing
production comparison:

- Parent `c390072ffdecf14382b3b8bde7f8c5929cbe1e28`, tree
  `b5755f96bc7ca87b29f6e121a2355d0f93a4c672`.
- Candidate `2afc8ddad56f3693881347242249506f7ea93fef`, tree
  `61950975dcbe05c138bdf571e0125151d3e0a1b5`.

The delta reuses the normalized source-map identity on successful
EVALSHA/EVALSHA_RO preparation. It still compiles a fresh VM chunk for every
request, retains full source identities and leaves LRU, pinning, FLUSH, native
commands, atomic scope and persistence unchanged. Existing correctness gates
retain their original exact source, profile and execution boundary. This is a
new performance experiment; older Lua metadata, hook or bootstrap comparisons
cannot supply its A/A or baseline result.

## Complete command panel

Both EmbeddedCommands and TCP have ten Memory workloads: EVALSHA and EVALSHA_RO
at three meaningful source lengths, a real changing EVALSHA write, plus the
unchanged EVAL constant, FCALL constant and ordinary GET controls. Each source
performs a recurrence seeded by an argument, reads or increments a native key,
and returns the checksum, native result and a 32-byte binary argument including
NUL and invalid UTF-8. Every result and terminal value is checked.

| Semantic recurrence steps | EVALSHA read bytes | EVALSHA_RO bytes | Checksum |
|---:|---:|---:|---:|
| 8 | 222 | 244 | 372461 |
| 128 | 2650 | 2672 | 391243 |
| 512 | 10714 | 10736 | 668634 |

The 128-step native INCR source is 2651 bytes. The extra 22 bytes on the RO
sources form the real `#!lua flags=no-writes` declaration. There is no padding
or comment expansion: every arithmetic statement contributes a nonzero weight
to the final checksum. These are representative semantic sources, not a claim
about any application source-size distribution. Exact UTF-8 source, source
length, SHA1, expected result and binary argument are retained in the protocol
and each applicable observation. The Python model uses both direct recurrence
and an independent polynomial expression in its preparation controls.

Public SCRIPT LOAD establishes a real hit, and SCRIPT EXISTS verifies it
before cold/warmup. Load is outside measurement because the question is cached
source invocation. Every timed public request includes the product's complete
Prepared::new, VM creation and source compilation, execution, native command
interaction and response handling. There is no private prepared handle or
separate SHA1 microbenchmark. The original public driver loop remains intact;
new cases only add setup, result checks and source metadata.

Six balanced pairs per case, 1.5 seconds and at least 1,000 commands per cell,
one cold command and 32 warmups. A/A uses the same frozen parent ELF for both
roles. It has 240 cells. All twenty case-wise median gates and complete evidence
integrity must pass before any of the 240 A/B cells. The inherited ranges stay
throughput and CPU/op 0.95–1.05, P99 0.85–1.15. A complete failing A/A ends this
one declared experiment as inconclusive; no A/B, retry, changed threshold,
A/A correction or exclusion of adverse values follows.

A full 480-cell run has at least 720 seconds of measured time. The minimum
sample requirement may make a cell longer, particularly for larger sources;
there is no favorable cutoff. P99 below 10,000 commands is descriptive, and
meeting that floor alone is not a stability proof. Exact nanosecond histograms,
process CPU clocks, original RSS/PSS and driver sample capacity remain. TCP
client and server costs are separate. Embedded measurements contain the public
driver and validation. Whole-process memory is not allocation counting, and
no baseline subtraction is used.

## Independent Write and Sync recovery contract

Before any A/A, both products run Embedded/TCP × Write/Sync × RESP2/RESP3:
**16 independent recovery flows**. The eight embedded flows each close and
reopen twice internally. Each of the eight TCP flows has three owned server
phases and three gate-driver invocations, giving **32 recovery-driver processes
in total**, separately identified from the four optimized Rust oracle runs and
all performance cells.

Each flow loads the same real 128-step write source, verifies the source-cache
hit and executes 32 acknowledged EVALSHA INCRs. A separately cached script then
writes once and raises an ordinary Lua error; that accepted prefix must remain.
EVALSHA_RO of the writing source must fail without an extra write. The last
pre-close native value is exactly 33. After normal reopen, the native value
must still be 33 while the ephemeral source cache is empty. EVALSHA must report
NOSCRIPT without altering it. Reloading and invoking the script yields 34,
and a second normal reopen must retain 34. Every request's exact argument bytes
and full raw response are preserved and independently decoded by the analyzer.

Each RESP2/RESP3 flow has its own data directory and identity. The TCP driver
verifies the actual INFO process ID; RESP3 explicitly checks HELLO's protocol
reply. **Normal TCP close uses the product's public SHUTDOWN NOW operation** on
a separately recorded control connection, then requires empty EOF and process
exit 0. The frozen service does not register SIGTERM as that lifecycle path.
SIGTERM or forced kill is permitted only to clean up a failed owned process and
never counts as successful normal recovery. The raw command, shutdown bytes,
EOF, exit status and server logs are kept for every TCP phase. Readiness uses
a deadline over byte reads, never an unbounded blocking readline after one
readable event. A partial announcement or shutdown reply remains on failure.

The non-timed recovery driver additionally creates a new JSONL journal for each
invocation. Each request, complete response, TCP receive chunk and phase
boundary is written and flushed immediately. A timeout, panic or external kill
can leave a final partial line, but earlier acknowledged commands and received
bytes do not depend on a final stdout summary. Passing requires both the full
final summary and an independently checked complete journal: monotonic event
sequence, exact request/reply bytes, reconstructed TCP chunks, and a strict
ordered event contract. Transport setup must precede the first phase; each
phase must enclose exactly its own requests before a successful result and
completion. Partial journals remain failure evidence and never authorize A/A.
This instrumentation belongs solely to the independent recovery gate; it does
not enter any measured hot command.

These checks establish only the observed acknowledged-prefix and normal-reopen
contract. They do not supply Write/Sync throughput, crash or physical power-loss
evidence. Memory performance is never extrapolated into durable-write speed.

## Build, functional gates and attribution

The inherited builder uses Rust/Cargo 1.100.0, complete default capabilities plus
sentinel/vector/timeseries/probabilistic, O3/LTO-off/debug0/CGU128, the same
absolute source/target/common paths and the identical Cargo.lock. It additionally
requires the exact full feature sets for the service, core, omnilua and
lua-stdlib. At this frozen product pair the service has default/probabilistic/
sentinel/timeseries/vector; JSON remains an enabled core feature without a
separate service `json` flag. The builder checks the frozen tree and complete source manifest, records actual
Cargo artifacts/rustc invocations and freezes the runtime ELF identities.

Before recovery and measurement, each arm compiles the shared lua_runtime
public integration target under the actual measured product's features/profile,
lists six unique tests, and executes the two cached-identity tests separately.
All four executions require one exact named pass, zero failures/ignored tests,
five filtered tests and unchanged executable bytes. The oracle's runtime core,
service, omnilua and lua-stdlib feature/profile records must match that product
arm. Each of the four actual rlib paths, byte lengths and SHA-256 hashes must
equal the measured build's snapshot taken before oracle compilation; matching
features and compiler flags alone cannot pass. Both sides of this comparison
and the actual rustc flags are retained, including a mismatch receipt. This optimized gate does
not relabel the earlier O0 gate as O3 evidence.

There is one independent runner with one inherited exclusive resource lease.
Products build serially; functional gates, recovery flows and measurement run
serially. Frozen executable hashes and common source hashes are rechecked.
Execution, source-identity, correctness, recovery or analysis errors retain
partial raw evidence and stop. Exceptional command exits retain explicit
timeout/error state and log hashes; failed study exits also write an evidence
inventory when storage remains available. Complete failing A/A remains an inconclusive
result without A/B. The inherited analyzer rechecks all histogram/CPU math and
planned observations; the new wrapper also checks every source identity,
actual command duration, frozen case inventory and native terminal value.

## Preparation and invocation

Only source preparation, Rust formatting, Python AST parsing and lightweight
controller/evidence controls may run locally. They do not execute the product
or prove performance. The following command belongs in the isolated workflow
after fetching the two exact production objects and installing Rust 1.100.0:

```sh
python3 tools/redis_compat/lua_remote_ci.py \
  --repository "$GITHUB_WORKSPACE" \
  --parent c390072ffdecf14382b3b8bde7f8c5929cbe1e28 \
  --candidate 2afc8ddad56f3693881347242249506f7ea93fef \
  --label evalsha --evalsha-study \
  --output "$RUNNER_TEMP/lua-evalsha-performance-evidence" \
  --driver-source "$GITHUB_WORKSPACE/crates/nazo-state-server/examples/lua_path_bench.rs" \
  --runner-source "$GITHUB_WORKSPACE/tools/redis_compat/lua_research.py" \
  --analyzer-source "$GITHUB_WORKSPACE/tools/redis_compat/lua_research_analyze.py" \
  --modes memory \
  --workloads evalsha_read_8,evalsha_read_128,evalsha_read_512,evalsha_ro_8,evalsha_ro_128,evalsha_ro_512,evalsha_write_128,eval_const,fcall_const,get \
  --blocks 6 --seconds 1.5 --min-samples 1000 --warmup-samples 32 --seed 15804
```

Always upload the whole evidence tree, including unsuccessful/partial runs.
Server/driver/startup/recovery ELF bodies may be omitted if their retained
runner identities are clearly distinguished from uploaded binary bytes. Do not
omit raw responses, shutdown receipts, source files, source manifests, build
logs, histograms, analysis or failure evidence.

## Independent preparation review, retained before first measurement

Version 1 was held before execution after independent review found four harness
issues: a service `json` feature mistakenly borrowed from the later tool tree,
partial shutdown replies not retained on timeout, recovery observations held
only until final stdout, and a blocking readline after partial readiness. The
original eleven input files, reviewer report, initial controls and the actual
partial-line/partial-timeout counterexamples are retained. None was a product
failure or a performance observation.

Version 2 corrects only those preparation/evidence contracts, applies the
existing `as_chunks::<2>()` strict-lint convention, and strengthens the runtime
identity/exception receipts. The seven source bodies, twenty measured cases,
products, hot driver loop, six balanced pairs, duration/sample requirements
and A/A bounds are byte-for-byte or value-for-value unchanged. New journal,
partial-line and shutdown controls are lightweight tool tests; the only local
processes they launch are Python pipe fixtures, never a product/server/benchmark.
Actual product build and functional/performance results remain runner work.

The version 2 review additionally reproduced a journal acceptance defect:
moving all successful phase boundaries before all requests still passed the
flattened request check. Version 3 requires the exact event ordering described
above and adds that counterexample as a rejecting control. It also compares
the four oracle rlibs with the measured build's actual pre-oracle identities,
with controls for changed bytes, changed size, a substituted path and ambiguous
artifact selection. Version 2 source bytes and the independent counterexample
remain retained. These are preparation changes only; the measured sources,
hot paths and frozen protocol remain unchanged.

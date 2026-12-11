# Session D: completed FCALL host ownership cost and idle process memory

Declared 2026-12-11 before any execution. The exact machine-readable protocol is
`tools/redis_compat/retention_protocol.json`. Production is frozen at bootstrap
`1f3b0a9b364a73c8e0af93e94f136ab02427d8b7` and the independent completed-host
cleanup `2c9fce10fab9b58639c53729483a731b8a9a3239`. This study does not measure
the later test-helper commit as if it were the production delta.

## Source basis and questions

The three production hunks only retire `RunDetails.command`, `name` and
`admission` after a stored function finishes, and make STATS recheck completion
while holding the details lock. `Library.live` continues owning its VM and
functions. The extra completion lock is conditional on a stored function;
EVAL does not take that new lock.

`script::vm::invoke_inner` builds Lua tables for source keys and argv. It writes
base `KEYS`/`ARGV` only for EVAL. FCALL passes the two tables as callback
parameters. Runtime `Function::call_inner` uses `with_saved_stack`, which
restores the stack top, and `RootedValue::drop` removes external roots. These
facts do **not** prove immediate Lua GC, clearing all backing stack slots,
string-pool eviction or allocator return to the OS. The candidate retires one
host copy; the study must not call that release of every payload allocation.

Two distinct state questions therefore have separate panels and independent
A/A gates. They share only their exact full-feature build pair and serial
runner. Each cell owns a fresh process/server. A gate failure in one panel does
not supply a calibration to the other panel or trigger a retry.

## Hot completion cost

Use the unchanged public driver loops with Memory, EmbeddedCommands and TCP,
`fcall_const`, `fcall_loop`, `fcall_calls`, `eval_loop` and ordinary `get`.
Six balanced pairs per case, 1.5 seconds and at least 1,000 commands per cell,
one cold command and 32 warmups. Both the whole A/A evidence panel and every
one of its ten case-wise median gates must pass before any hot A/B cell.

The inherited bounds are unchanged: throughput and CPU/op 0.95–1.05, P99
0.85–1.15. A/A contains 120 cells; passing it permits another 120 A/B cells.
Every reply, terminal value, complete histogram and raw CPU clock remains
recorded. P99 below 10,000 commands is descriptive only, and meeting that
count alone does not prove a stable tail. A failed gate retains all 120 A/A
cells and prevents hot A/B.

## Idle memory with multiple live library VMs

Each fresh process loads sixteen distinct libraries, each with one function.
Each function is called exactly once with its own 256 KiB binary argument:
`byte[i] = (i * 73 + library_index * 17 + 19) mod 256`. All 256 byte values
occur, including NUL and invalid UTF-8; the library-dependent pattern prevents
all libraries from receiving the same string value.

The callback returns only the input length and `redis.sha1hex(args[1])`. It
does not save arguments in an upvalue, global or native key. The driver checks
the complete length/digest reply, drops temporary payload/request objects and
leaves all sixteen library VMs alive. `FUNCTION LIST` and `FUNCTION STATS`
verify the exact library/function roster and no running function before fill
and again **after** the last memory snapshot. They do not overwrite the last
FCALL in each library. No command, forced GC, allocator trim, function flush or
second FCALL occurs between the final fill and the last snapshot.

Read the full target process `smaps_rollup` at scheduled offsets 0, 100 and
500 ms after final reply validation and dropping payload temporaries. Record
actual capture start/end offsets, complete raw text, RSS and PSS. TCP also
records the driver process separately; Embedded includes the entire public
driver, validation records, reply buffers and allocator state. The sixteen
call latencies are diagnostic observations, with no stable P99 or throughput
claim. There are no artificial extra calls to manufacture a hot-performance
gate for this memory state.

**New prospective memory attribution gate:** the 24 A/A cells (two paths,
six pairs, two roles) must all be valid and complete. At the predeclared
scheduled **500 ms** sample, each path's paired-median target RSS and PSS
peer/parent ratios must both lie in **[0.95, 1.05]**. Only then may all 24
idle A/B cells start. This gate was explicitly authorized for this new idle
protocol; it is not described as an inherited throughput/P99 gate. The 0 and
100 ms snapshots remain auxiliary and cannot be chosen instead when the
500 ms result is unfavorable.

Use original complete-process values and paired ratios. Do not subtract a
pre-call/idle baseline, count PSS as allocations, or infer an exact 4 MiB
release. Public connections, the VM GC, persistent Lua/string pools, process
mapping layout and the allocator can affect both the measured value and its
variance. A/A passing improves this comparison's interpretability; it does
not eliminate these boundaries.

## Build and evidence

Both products use the inherited complete default capability set plus explicit
sentinel/vector/timeseries/probabilistic, Rust 1.100.0 and O3/LTO-off/debug0/
CGU128. Actual Cargo artifacts, features, profile/dependency signatures,
compiler invocations, immutable ELF identities and source hashes are retained.
The common public driver is linked against each actual server library using
the same absolute source/target paths. The original correctness evidence is
inherited separately; every new observation still validates its real public
replies and the full state contract.

The hosted runner builds once per role and runs both studies serially under
one inherited resource lock. The hot and idle processes, observations,
summaries and gates stay separate. Any error preserves raw partial data and
stops the job. A completed but nonpassing A/A marks only that study
inconclusive and starts no A/B for it. All adverse values remain. No local
product compilation or observation is authorized by preparation of these
files, and no result is asserted until the exact workflow actually executes.

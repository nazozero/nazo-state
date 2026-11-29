# Early adversarial execution contract

Source: `prototype/src/bin/adversarial.rs`. Freeze and push the source before
executing it. This document specifies expected invariants, not measured results.
The root research manifest will bind actual receipts to the frozen source.
All code is safe Rust 1.100.0 / Edition 2024. No experiment here establishes a
performance ranking or unrestricted multiwriter algorithm.

## 1. Overlapping writer requests with paid admission

Modes `conflicts2` and `conflicts4` use two or four writer threads competing for
the exact same seven-member group. A `Mutex` contains both the single-writer
group capability and the committed-operation count. Each writer obtains the
permit, derives `v = count + 1`, publishes `[v,v+1,...,v+6]`, updates the count,
then releases the permit. Three concurrent reader threads validate complete
snapshots and reject any tuple not equal to that nonuniform pattern.

Each writer attempts 8,000 publications. With no timeout the final count must
equal 16,000 or 32,000, each per-writer receipt must contribute its actual
commits, and the final group must encode that count. These values do not wrap
`u16`. Reader tuples exercise different field values; checking only an XOR sum
or identical fields would be a weaker control. The invariant still detects
only the chosen history family, not every possible implementation bug.

The receipt counts one writer-lock acquisition per publication and records
aggregate/maximum observed acquisition wait with timers included. This is a
diagnostic stress cost, not a precise latency benchmark. The extra final-count
inspection lock is outside the reported publication-acquisition count. The
readers use the separately proved single-writer Release/Acquire group path;
the admission mutex prevents competing writers from violating that premise.

This demonstrates compatibility with **serialized conflicting-writer
admission**. It does not solve same-cell lock-free ownership or give writers
disjoint-access parallelism. Removing the mutex without a replacement proof
is outside the construction. Writers check a seven-second work deadline;
timeout makes the case fail instead of silently accepting a partial run.

## 2. A writer parked between installation and seal

Mode `paused` starts from seven zeros and prepares `[100,101,...,106]`, which
requires at least one unsealed correction cell before its group seal. The
writer executes exactly the first correction installation, sends an installed
notification, and parks on a channel. A different thread then performs 10,000
whole-group reads and must obtain the old all-zero group every time with no
retries. Only afterward does it send permission for the writer to finish. The
post-release read must equal the new group.

This distinguishes the Local Seal state machine from an odd sequence counter
whose reader spins while its writer is suspended. It verifies one concrete
stalled-writer read-progress property; it is not a universal wait-freedom
claim, since continuously changing writers can cause validation retries.
Channel receives have two/five-second deadlines. A case-level process timeout
also protects against a regression inside a reader retry loop.

## 3. Native held generations under actual allocation pressure

Mode `memory` uses the paid native bridge from `NATIVE_LIFETIME.md`, width four,
64 KiB per native payload, and 32 retained full snapshots. A separate reader
thread obtains the initial Arc array, sends an acquisition notification, then
pauses before checking its payload. The writer continues replacing the group
and reusing its two scalar handle banks.

After 32 publications, 132 distinct native objects remain live: versions
0 through 31 retained by the main thread plus current version 32. The paused
reader duplicates ownership of version zero, so it does not add four distinct
objects. The output therefore distinguishes held Arc handles from live native
objects. Exact live payload bytes are `live_objects * 65536`; this excludes Arc
headers, registry storage, arrays, allocator metadata and other process memory.

The test next allocates 64 MiB and writes at 4,096-byte intervals so the pressure
allocation is physically touched rather than merely reserving virtual address
space. It validates every retained payload, drops the main guards, resumes the
paused reader and verifies unchanged native addresses and payloads. Expected
live-object counts are 132 while all versions are held, eight after the main
guards are dropped, four after the paused guard is released, and zero after
registry roots and readers are dropped. Actual drop counters enforce these
counts; allocation/deallocation alone does not establish OS page return.

At each phase the program reads `/proc/self/smaps_rollup` when available and
reports Rss, Pss, Private_Clean, Private_Dirty, Anonymous and Swap in KiB. Missing
fields are `null`, never invented zeros. These are process snapshots that
include runtime, stacks, allocator retention and shared mappings. They are not
precise per-object allocation counters. Releasing payloads may leave resident
pages cached by the allocator; the output preserves that observation rather
than demanding an immediate RSS reduction.

Pressure is bounded to the explicit 64 MiB allocation plus roughly 8.25 MiB of
retained payloads and ordinary overhead. This is an early memory-pressure test,
not an out-of-memory experiment or a claim of robust reclamation at arbitrary
retention. The paused guard has a seven-second receive deadline.

## 4. Replay and budget

Build with the frozen Cargo.lock:

```sh
cargo +1.100.0 build --release --locked --bin adversarial
timeout 10s target/release/adversarial conflicts2
timeout 10s target/release/adversarial conflicts4
timeout 10s target/release/adversarial paused
timeout 10s target/release/adversarial memory
```

Run from `research/hardware-local-seal/prototype`. Each case also asserts an
elapsed duration below ten seconds, but the external timeout is necessary for
a deadlock or infinite-reader-loop regression. `all` is convenient for local
inspection; separate invocations give independent ten-second budgets and a
clean process for the memory snapshot. Output is compact JSONL; no large traces
or bulk allocation data need to enter the repository.

Existing focused tests retain generation-exhaustion and unsafe-wrap controls,
preparation panic, commit-on-drop, and postcommit destructor panic. Those
receipts remain separate from these real threaded execution receipts. Do not
sum them into an invented exhaustive coverage number.

## 5. Dynamic-layout counterexample remains binding

An unchanged sampled word is not proof that the sampled *set of words* is
still the complete query. The parent's `DYNAMIC_APPEND.md` already gives a
four-to-five-vertex history in which an obsolete footprint accepts an incorrect
value after later updates. Nothing in the fixed-group stress cases tests or
repairs that failure. A future migration must validate representation identity
and preserve old storage until protected attempts finish, or use another
proved admission rule. A scalar seal and a surviving native Arc solve neither
requirement automatically.

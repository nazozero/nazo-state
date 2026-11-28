# Packed-cell concurrency models

**Result:** the Acquire/Release variant is rejected as a general linearizable
multi-cell snapshot algorithm. Independent review found an IRIW execution with
two disjoint writers and two readers that accept opposite snapshots. The local
conservation tests below passed but did not establish a global order. The
sequentially consistent variant remains the qualified reference. See the
executable axiomatic witness and its limits below.

## Frozen first-round design

This model suite was designed independently, before reading peer candidate
reports. It models a fixed set of inline integer cells; it is not the generic
nazo-state engine and does not model allocation, references, TTL or real disks.
The algorithm combines established ordered two-phase locking with stamped
double collect. No originality is claimed for that combination.

Each cell is one atomic 64-bit word: payload bits 0..31, nonwrapping generation
bits 32..62, lock bit 63. A writer takes cells in ascending index, retaining the
old words. It computes changes only after all locks were acquired, then releases
each word with generation + 1. Prepublication abort restores the old words.
A reader takes two complete collections and accepts only identical unlocked
words. Reads do not write shared synchronization state.

Two ordering variants will be checked: all sequentially consistent operations;
and Acquire loads, AcqRel successful CAS, Acquire failed CAS, Release unlock.
The finite model uses one acquisition attempt and one read attempt. A conflict
or unstable collection returns `None`; retry loops and progress are not modeled.

Planned positive models: one writer and an equal-pair reader; overlapping
two-writer conservation; disjoint writers; prepublication abort; publication
only after a modeled durable-completion event. Planned negative controls:
unversioned ABA, independently unlocked publication, publication before durable
completion, and load-then-reclaim without reader lifetime protection.

A pass means no counterexample in the stated Loom search; it is not an unbounded
proof, an architecture test, a persistent-memory proof or a progress guarantee.

## Sources

- [Loom model builder](https://docs.rs/loom/0.7.2/loom/model/struct.Builder.html)
  documents preemption, branch and permutation bounds.
- [Loom's modeled atomics and limitations](https://docs.rs/loom/0.7.2/loom/)
  describe which operations the exploration can observe.
- [Rust's atomic memory model](https://doc.rust-lang.org/std/sync/atomic/)
  follows the C++20 atomic model, with documented Rust-specific translation.
- [Rust memory orderings](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html)
  distinguishes matching Release/Acquire synchronization from the common total
  order provided by SeqCst.
- [Batty et al., *Clarifying and Compiling C/C++ Concurrency*](https://www.cl.cam.ac.uk/~pes20/cppppc/popl079-batty.pdf)
  gives an authoritative formalization and compilation analysis of the C/C++
  memory model.

## Reproduction

```sh
cargo +1.100.0 test --manifest-path research/concurrency/models/Cargo.toml --locked -- --test-threads=1 --nocapture
```

Run one named test with its name before `--`.

For the second recorded run:

```sh
NAZO_MODEL_PREEMPTIONS=3 cargo +1.100.0 test --manifest-path research/concurrency/models/Cargo.toml --locked -- --test-threads=1 --nocapture
cargo +1.100.0 clippy --manifest-path research/concurrency/models/Cargo.toml --all-targets --locked -- -D warnings
```

The default preemption bound is 2. `NAZO_MODEL_PERMUTATIONS` changes the default
Loom permutation parameter of 50,000. Every run prints the actual number of
closure executions, configured bounds and result. There is no duration cutoff.
Loom's loop tests the permutation cap before executing that numbered iteration;
with checkpoint interval 1, a capped run executes 49,999 closures. The initial
models below did not hit that cap or the 256-branch limit; the later IRIW searches
did hit the permutation cap. Maximum modeled threads is 4 for the initial suite
and 5 for IRIW, including the parent thread. Reader loads have
explicit model-only yield points. No fairness or retry-loop property is inferred.

## Recorded results

Executed with `rustc 1.100.0 (0ef1bc386 2026-11-09)`, Loom 0.7.2 and the committed
lockfile. The initial suites finished with **14 passed, 0 failed, 1 ignored**. Expected
assertion failures are counted as passing negative-control tests. Clippy with
`-D warnings` passed. Host test-run time was 2.28 s for bound 2 and 11.46 s for
bound 3; those are verification durations, not engine performance measurements.

| Model | Executions, bound 2 | Executions, bound 3 | Outcome |
|---|---:|---:|---|
| Equal pair, SeqCst | 17 | 32 | No counterexample |
| Equal pair, Acquire/Release | 47 | 93 | No counterexample |
| Reversed reader order, Acquire/Release | 43 | 68 | No counterexample |
| Overlapping writers, SeqCst | 701 | 4,961 | No counterexample |
| Overlapping writers, Acquire/Release | 5,087 | 29,059 | No counterexample |
| Disjoint writers, Acquire/Release | 2,624 | 17,371 | No counterexample |
| Prepublication abort | 47 | 93 | No counterexample |
| Modeled sync before publication | 52 | 108 | No counterexample |
| Independently published words | 36 | 52 | Intended fractured-pair counterexample |
| Publication before modeled sync | 3 | 3 | Intended early-visibility counterexample |
| Load then reclaim without reader protection | 3 | 3 | Intended lifetime counterexample |
| Relaxed flag plus separate payload | 3 | 3 | Intended missing-publication counterexample |

Two initial tests are deterministic finite traces rather than Loom explorations:
unversioned ABA and an old-version prepared-transaction serialization cycle.
After independent review, the suite contains 16 ordinary/expected-failure tests
and 2 ignored diagnostics. The added SC IRIW test passed its capped search; the
added RA axiomatic-witness test passed separately. The final source passed
rustfmt and Clippy with `-D warnings`.

## Independent-review counterexample: IRIW

Two disjoint writers publish x=1 and y=1. Both cells start at 0. Reader Rxy
double-collects in `[x,y]` order and accepts `[1,0]` twice. Reader Ryx collects
in `[y,x]` order and accepts `[1,0]` twice (logical x=0,y=1). Generations do not
change within either reader's observations, so both validations succeed.

The first reader would require `Wx < Rxy < Wy`; the second requires
`Wy < Ryx < Wx`. These constraints form a cycle. Acquire/Release only relates
each reader to the writer it observes; it does not create the common order
between the two independent publications needed to forbid this execution.

The concrete witness in `negative_iriw_axiomatic_witness` includes 16 events:
two initializations, each writer's Acquire load / AcqRel reservation CAS /
Release publication, and each reader's four Acquire loads. The chosen
reads-from edges are:

| Reader | First collection | Second collection |
|---|---|---|
| Rxy | x from Wx's publication; y from initialization | Same sources |
| Ryx | y from Wy's publication; x from initialization | Same sources |

Each location's modification order is initialization, locked word, published
word. The executable checker verifies acyclic happens-before, all reads-from
locations, write-write/write-read/read-read/read-write coherence and immediate
predecessor RMW reads. It then verifies equal unlocked double collects and the
impossible global-order cycle. All payloads are atomic and there are no consume
operations, non-atomic accesses, fences or SeqCst operations in the RA witness.
This is a checker for the listed constraints of **one fixed RA-fragment
witness**, not a general C++ axiomatic-model implementation or an architecture
execution.

| Additional Loom search | Actual executions | Preemption bound | Permutation parameter | Outcome |
|---|---:|---:|---:|---|
| IRIW, SeqCst | 49,999 | 2 | 50,000 | No counterexample before cap |
| IRIW, Acquire/Release | 49,999 | 2 | 50,000 | No counterexample before cap; expected-failure test initially failed |

Both searches took 24.70 seconds together. The RA search's failure to find the
axiomatic execution is not evidence against it: it hit its cap, and Loom also
documents missing classes of cross-atomic reorderings. Its source is retained
as ignored `exploratory_iriw_acquire_release`; running it is a counterexample
search, not an acceptance gate. **Exclude the AR variant from equivalent
linearizable-snapshot performance comparisons.** SC uses a common atomic order
and the original double-collect argument, though the capped IRIW run remains
bounded checking rather than proof.

### Negative traces and what they establish

1. **Independent publication:** writer stores new A, pauses before new B; reader
   double-collects `[new A, old B]`. Stable words alone do not make a multiword
   commit atomic. Reserving the complete footprint before the first publication
   prevents this specific trace.
2. **Unversioned ABA:** reader loads A=0; complete transaction sets both cells to
   1; reader loads B=1; complete transaction sets both to 0; reader loads A=0;
   complete transaction sets both to 1; reader loads B=1. Both collections are
   `[0,1]`, although only `[0,0]` and `[1,1]` were committed. Per-cell generations
   distinguish the two collections, provided they never wrap.
3. **Early durable publication:** reader observes the new value before the
   modeled successful-sync event. Acquire/Release does not repair the event order.
   The positive test proves only an in-memory ordering implication given that
   event; it does not implement WAL recovery, storage barriers or power loss.
4. **Unprotected reclamation:** reader loads identity 0; writer replaces it with
   identity 1 and reclaims 0; reader still holds 0. No invalid pointer is actually
   dereferenced in this model. Atomic pointer publication alone does not protect
   the pointee's lifetime.
5. **Relaxed separate payload:** reader observes `published=true` but payload 0.
   A visibility flag needs an appropriate synchronization relation to publish
   other memory. This control is about separate fields, not proof of a packed
   scalar algorithm's minimal ordering.
6. **Prepared old-version cycle:** T1 reads y=0, prepares x=1 and validates y;
   T2 commits y=1; T3 observes x=0,y=1; T1 publishes x=1. Serialization would need
   T1<T2<T3<T1. The deterministic test enumerates all six transaction orders and
   rejects each. This follow-up was added after the first-round design freeze.
   Retaining an old version for readers does not by itself preserve a writer's
   read dependencies through delayed publication.

### Failed falsification: all-Relaxed packed cells

The first all-Relaxed packed-cell test was written to expect a counterexample.
It did **not** find one: 37 executions with a yield before the collection, then
49 with a yield before every load at preemption bound 2. The expected-panic test
therefore failed. This is retained as an ignored, explicitly exploratory test:

```sh
cargo +1.100.0 test --manifest-path research/concurrency/models/Cargo.toml --locked exploratory_relaxed_packed_collect -- --ignored --nocapture
```

This observation does not establish Relaxed correctness or license removing
Acquire/Release. Loom documents that it cannot emulate all permitted same-thread
and cross-atomic reorderings. Independent review subsequently rejected even the
Acquire/Release variant by IRIW, demonstrating why the earlier local passes
were insufficient. The benchmark kernel must not substitute either rejected
variant for the accepted sequentially consistent reference.

## Bridge to the hardware kernel

Reviewed against `../kernel/src/lib.rs` after the independent model design was
frozen. Packed bits, no-wrap rule, complete ordered reservation, per-cell
generation bump, abort restoration and memory orderings match. Important gaps:

- The kernel retries weak CAS while retaining earlier reservations; the model
  tries strong CAS once and releases earlier reservations on conflict. Successful
  publication traces share the reservation invariant, but retry progress,
  starvation and partial-reservation waiting are not verified by this model.
- The kernel invokes a real `FnOnce`; the model stages fixed arithmetic after
  reservation. The model's explicit guard drop exercises abort restoration;
  actual panic unwinding is covered by the kernel's native unit test, not Loom.
- The kernel rejects exhausted generations during acquisition. The model checks
  all generations after reservation and before any publication. Both prevent a
  wrap or partial publication, but exhaustion interleavings are not explored.
- The kernel stops the second collection at its first mismatch; the model reads
  the entire second collection. Accepted attempts check the same words. The
  model includes reversed read order; caller-order argument remapping in the
  kernel is ordinary sequential code.
- The kernel's single-cell read is one unlocked load. That operation is exercised
  by the positive sync-order model. The main conservation models use multi-cell
  collections.
- Neither implementation models dynamic keys, generic borrowed values, TTL,
  generation recycling, real disk persistence or memory reclamation. An engine
  incorporating those features needs additional models and proofs.

## Follow-up: split SC stamp and payload

After matrix 2 finished, two additional finite Loom models were executed for
`../kernel/src/split.rs`. They use separate `AtomicU64` stamps and `AtomicU32`
payloads, with SeqCst for every atomic operation. Writers reserve the entire
ordered footprint, stage changes, store **all payloads**, then publish **all
unlocked generations**. Readers collect all stamps, all payloads and all stamps,
accepting only identical unlocked stamp collections. Abort restores acquired
stamps without storing payloads.

| Split model | Executions | Preemption bound | Permutation parameter | Outcome |
|---|---:|---:|---:|---|
| Two writers on `{0,1}` / `{1,2}`, three-cell `b=a+c` snapshot | 715 | 2 | 50,000 | No counterexample |
| Prepublication abort with a concurrent reader | 17 | 2 | 50,000 | No counterexample |

Both models completed below the cap and 256-branch limit, in 0.60 seconds total
on Rust 1.100.0 and the same Loom lockfile. Only these two models were run for
this addition; no broad sweep was repeated. Formatting and Clippy with
`-D warnings` also passed. The suite now contains 18 ordinary/expected-failure
tests and 2 ignored diagnostics.

```sh
cargo +1.100.0 test --manifest-path research/concurrency/models/Cargo.toml --locked split_ -- --test-threads=1 --nocapture
```

The bridge restrictions above still apply: one strong-CAS reservation attempt
in the model versus weak-CAS retry while retaining reservations in the hardware
kernel; no progress guarantee; explicit prepublication guard drop rather than
actual panic unwinding; fixed scalar identities and no reclamation or persistence.
The model uses the kernel's 63-bit nonwrapping stamp representation but these
small runs do not approach exhaustion. Its publication section, like the kernel,
must remain free of fallible/user work after the first payload store because
rollback restores only stamps. These local finite checks supplement the separate
SC global-order proof; they do not supersede the IRIW lesson or establish a
generic-value algorithm.

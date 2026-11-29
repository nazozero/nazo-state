# Primary-source boundaries for native publication research

Read on 2026-11-29. This is a focused source audit, not an exhaustive novelty
search or an independent performance replication. No third-party algorithm
is claimed as a Nazo-State invention. Repository sources below are fixed
where a commit was verified; papers are linked rather than copied into the
repository. The research implementation remains Rust 1.100.0 / Edition 2024.

## 1. Foundational sources

| Primary source | Inspected material | Constraint on a new claim |
|---|---|---|
| [Michael, Hazard Pointers, IEEE TPDS 2004](https://research.ibm.com/publications/hazard-pointers-safe-memory-reclamation-for-lock-free-objects), DOI 10.1109/TPDS.2004.8 | IBM publication record; acquisition structure cross-checked with later original papers below | Per-reader reservations and validation before dereference are established. A root hazard is not a new reclamation method. |
| [Linux RCU documentation](https://www.kernel.org/doc/html/latest/RCU/whatisRCU.html) | Removal/reclamation distinction and core read-side API | Publishing absence and establishing that all old accesses ended are different events. Read-mostly benefits depend on the actual RCU environment. |
| [Ramalhete and Correia, Hazard Eras implementation](https://github.com/pramalhe/ConcurrencyFreaks/blob/485de30fbfc5c81b6012980c7cac431fa4365a2b/CPP/papers/hazarderas/HazardEras.hpp) | `get_protected`, `protectPtr`, `retire`, `canDelete`; commit resolved through file history | Birth/retire eras, per-thread era slots, and interval-overlap reclamation predate this work. |
| [Wen et al., Interval-Based Memory Reclamation, PPoPP 2018](https://www.cs.rochester.edu/u/hwen5/papers/wen-ppopp-2018.pdf), DOI 10.1145/3178487.3178488 | Sections 2–4, especially persistent-object IBR and lifetime intervals | A reservation covering a bounded time interval, including immutable persistent structures, is established prior art. |
| [Guerraoui et al., Efficient Multi-Word Compare and Swap, DISC 2020](https://drops.dagstuhl.de/storage/00lipics/lipics-vol179-disc2020/LIPIcs.DISC.2020.4/LIPIcs.DISC.2020.4.pdf) | Model, conflict argument, deferred cleanup, persistent extension | Deferred cleanup can combine publication and ABA protection. The DAP k-CAS lower bound is not a universal bound on unconditional assignments or single-root replacements. |

The Hazard Eras PDF fetch was unavailable through the retrieval interface in
this audit; the authors' implementation was read directly and pinned to
`485de30fbfc5c81b6012980c7cac431fa4365a2b`. The original IBR paper independently
describes the HE lifetime construction and attributes it to those authors.
This entry does not claim that the unavailable PDF was read.

## 2. ArcSwap's actual acquisition mechanism

Fixed release: [ArcSwap 1.9.5](https://github.com/vorner/arc-swap/commit/c88f8bfad9e013fad3fd6e2bba26ac6b975edb55),
verified from the release commit and Cargo.toml. Read
[`src/strategy/hybrid.rs`](https://github.com/vorner/arc-swap/blob/c88f8bfad9e013fad3fd6e2bba26ac6b975edb55/src/strategy/hybrid.rs).

Its fast path samples the shared pointer, registers a reader debt, and confirms
the pointer. Writers may pay an outstanding debt by taking a counted
reference. A fallback supports acquisition when the fast slots are unavailable
or interference occurs. Converting a guard into fully owned shared access has
different costs from a short borrowed guard. Thus removing an Arc increment
from the common read path is already a baseline capability, not proof of
novelty.

The source explicitly distinguishes equal addresses from pointer provenance:
on a successful confirming sample it uses the confirming pointer. The release
also fixes a cross-instance reuse/type-confusion bug. A new protocol must bind
reservation evidence to the correct storage/domain and allocation identity;
pointer-address equality alone cannot justify an unsafe dereference.

## 3. Recent work changes the comparison frontier

### Crystalline, PLDI 2024

[Nikolaev and Ravindran, A Family of Fast and Memory Efficient Lock- and
Wait-Free Reclamation](https://doi.org/10.1145/3658851), with
[author preprint](https://arxiv.org/abs/2108.02763) and
[implementation](https://github.com/rusnikola/wfsmr/).

The publication distinguishes lock-free, restartable wait-free, and general
wait-free variants, and treats asynchronous reclamation and balanced
reclamation work. Its discussion of multiple data structures is pertinent:
a claimed progress property for one domain does not automatically survive
unrelated domains repeatedly advancing a shared clock. This audit read the
publication's model and related-work discussion; it did not run its code.

### Immutability-based hazard validation, PLDI 2025

[Lee, Kim, and Kang, Leveraging Immutability to Validate Hazard Pointers for
Optimistic Traversals](https://jhyeon.kim/papers/pldi25.pdf), DOI
10.1145/3729247. Read the algorithm and its validation argument, Sections 2–4.

The strategy validates traversal through marked immutable nodes by checking
an earlier reachable unmarked node. This makes “one earlier witness validates
several immutable edges” an existing technique. It does not directly validate
Q's mutable permutations or independently changed routing geometry.

The authors provide Rocq/Iris artifacts, not Lean. Their repository is fixed
here to [`53fdc1648c17c5527c2499ed0ad10d55c01e1344`](https://github.com/kaist-cp/smr-verification/tree/53fdc1648c17c5527c2499ed0ad10d55c01e1344).
The README maps the Harris-list proof to
`theories/hazptr/{code_harris_find,proof_harris_find}.v`; `closed_proofs.v`
and `client.v` expose the instantiated specifications and safety clients.
The actual `proof_harris_find.v` was also inspected: its `RetireChain`
predicate records immutable marked links, and `harris_find_spec` uses the
hazard specification's shield set/validate rules before invoking the inner
find proof. The listed build uses Coq 8.19.0 and development Iris. The proof
build was not rerun. The artifact uses a
specified toy language/allocator, so its theorem is not automatic acceptance
of arbitrary Rust code or a different memory-ordering protocol.

### Publish on Ping, PPoPP 2025

[Singh and Brown, Publish on Ping](https://arxiv.org/pdf/2501.04250),
DOI 10.1145/3710848.3710890. Read its acquisition/reservation design and
explicit POSIX-signal assumptions.

Threads record reservations privately and publish them when reclamation
requests a signal-based response. This moves common read-side communication
to reclamation. It relies on operating-system mechanisms, whose costs and
progress assumptions are part of the result. It cannot justify silent-reader
reclamation in a portable Rust-only protocol without those mechanisms.

### Concurrent Deferred Partial Tracing, PLDI 2026

[Kim, Park, Kwon, and Kang, Revisiting Partial Tracing for Safe, Efficient, and
Concurrent Garbage Collection in Unmanaged Languages](https://jhyeon.kim/papers/pldi26.pdf),
DOI 10.1145/3808310. Read Sections 4–6 and the appendix's safety/termination
statements. Author paper and the conference entry identify the published
PLDI 2026 work; the current implementation is [kaist-cp/cdpt](https://github.com/kaist-cp/cdpt).

CDPT combines phase consensus, precise roots, partial tracing, and HP-backed
local roots. Its phase barrier addresses a collector missing roots while
local HP slots change. Short phase-critical sections may be left after
protecting the pointers retained longer. This is directly relevant prior art
for replacing common per-object root-count RMW with a paid acquisition phase.

The inspected [README](https://github.com/kaist-cp/cdpt/blob/7645d32594d641db70f3160a8841e492472014e0/README.md)
is fixed to `7645d32594d641db70f3160a8841e492472014e0`. Its explicit limitations
include no custom finalizers and no unboxing once an object becomes a heap
edge. Consequently it does not by itself fulfill arbitrary non-Clone T
ownership return and observable custom Drop semantics. The appendix states a
finite-critical-section premise for collection termination. Source inspection
of `src/internal.rs` confirms `pin_freshly` publishes the local epoch,
executes an SC fence, confirms the global epoch, and invokes `phase_barrier`
on the relevant first phase observation; `phase_barrier` scans and marks local
HP roots. This audit did not rerun its artifact and does not assert a
machine-checked CDPT proof.

## 4. Language and persistence contracts

- [Rust atomics](https://doc.rust-lang.org/std/sync/atomic/): conflicting
  unsynchronized accesses with a non-atomic participant are undefined
  behavior. Validation after a native read does not erase the race. Live docs
  were 1.100.1 when opened; research builds are pinned separately to 1.100.0.
- [Rust `File::sync_data`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data)
  and [Linux fsync/fdatasync](https://man7.org/linux/man-pages/man2/fsync.2.html)
  are inherited platform references from #33's inspected durability proof.
  A persistent-memory fence is a different interface from file synchronization.
  Crash-safe name creation and physical device guarantees require their own
  evidence.

## 5. Claim discipline for the current candidate

No claim of novelty follows merely from immutable roots, hazard slots,
deferred reference counts, lifetime intervals, per-thread registration, root
CAS, or local legal permutations. A defensible new result must identify a
precise representation or transition rule not supplied by these sources, prove
its invariants, and charge acquisition, layout interpretation, publication,
retirement, retained memory, and ownership return together.

The potentially useful project-specific target is a maintained, smaller
interpretation closure that shares one correctness witness between Q's exact
physical representation and P's native publication/lifetime protocol. The
compatibility note derives its obligations and counterexamples. It does not
claim that this target has already been implemented or that prior art is
exhausted.

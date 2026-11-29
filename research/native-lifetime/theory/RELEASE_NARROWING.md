# One SC admission, Release-only capability narrowing

This is a second, independently derived ordering candidate for the native
support-cut prototype. It follows the actual hardware observation that the
all-SC point path contains three `xchg` operations: Root announcement,
Root-to-Entry projection, and clearing the slot. The observation is a prompt
for this proof, not evidence that weaker ordering is correct.

The SC implementation remains the reference. This note proves a conditional
mixed SC/Release argument under the C++20 rules used by Rust atomics. It is
not a claim that an SC-interleaving checker verifies weak memory.

## 1. Exact candidate: weaken only monotone exits

Keep the following sequentially consistent:

* every initial `Root` announcement, including retries;
* both current-root loads in protected acquisition;
* successful and unsuccessful root compare-and-exchange operations;
* the collector's participant-slot scans and predecessor cuts;
* participant-slot ownership claim/release synchronization.

Change only these certificate stores to Release:

* `Root(v) -> Entry(o)`, after all accesses to the View have finished;
* final `Root(v) -> Empty` or `Entry(o) -> Empty`, after all native/layout uses
  covered by the guard have finished.

A later new `Root` announcement is SC again. It is not a continuation of the
weaker-order segment. There is one slot owner at a time, and handoff to a new
owner includes a happens-before edge. The prototype's SC claimed-flag release
and successful claim supply that edge. Thus all modifications to one slot are
happens-before ordered, even across owner reuse.

The permission chain within one admitted segment only shrinks. A stale Entry
guard cannot expand into an old root, and one projection cannot move to a
different slot. Those are semantic premises, not consequences of Release.

## 2. Normative facts used, with a frozen C++20 reference

Rust's [atomic documentation](https://doc.rust-lang.org/std/sync/atomic/)
states that its orderings follow C++20, without consume. The fixed reference
for this argument is [N4861, atomics.order](https://timsong-cpp.github.io/cppwp/n4861/atomics.order),
especially paragraphs 2–5, together with
[intro.races](https://timsong-cpp.github.io/cppwp/n4861/intro.races), paragraphs
10–12 and 15–18.

The needed facts are: each slot has a modification order compatible with
happens-before; a Release store read by an Acquire load synchronizes with it;
SC operations have a total order S compatible with strong happens-before;
and two SC operations on one atomic obey their coherence order in S.
Reading from a modification followed by another modification makes that load
coherence-before the later modification. These are used below rather than
assuming all weaker operations also occupy the SC total order.

The distinction matters. C++20 explicitly does not require S to respect every
ordinary happens-before edge in a mixed-order program. This proof therefore
uses the direct same-thread SC order, root coherence, and slot coherence; it
does not silently restore the stronger pre-C++20 assumption. The standard's
historical rationale is documented in
[P0668R5](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2018/p0668r5.html).

## 3. An SC admission is a floor for a later SC slot scan

Let A be a slot's SC Root announcement and let L be a collector's SC load of
the same slot. Suppose `A <_S L`. Let M be the modification from which L gets
its value.

**Admission-floor lemma.** M cannot precede A in the slot's modification
order, regardless of whether M is SC, Release, or initialization.

Proof: if `M <_mo A` and L reads from M, the definition of coherence-order
makes L coherence-before A. Both L and A are SC, so N4861
`atomics.order/4.1` requires `L <_S A`, contradicting the premise. QED.

The result is stronger than comparing the word value: Empty can occur many
times, but a scan after A cannot read an **earlier** Empty modification. It
may read a **later** Empty or Entry modification. This is why an unbounded
numeric generation is unnecessary for this specific floor argument.

If the scan reads a later segment's store M, that segment's SC announcement
A' precedes M in modification order. If M is the announcement itself, its
read-from edge places A' before L in S. If M is a later Release store, the
coherence-order transitive rule again places A' before L in S. Thus a scan
cannot import a segment while placing its admission after the scan in S.

## 4. Why the relevant admission is before the collector scan

Consider an old view p that is eligible for this collection. Let V be a
reader's successful SC validation load of p, and let D be the SC root CAS
that first removed that allocation identity from current. Protected expected
roots are not republished, so root coherence implies `V <_S D`.

Let C be the collector's successful SC load of its current cut root r. For
p to be an old predecessor eligible at that cut, the root's SC modification
order puts D before C. The collector's slot scan L follows C in the same
thread. Its reader's SC Root announcement A precedes V in the reader thread.
Consequently,

\[
A <_S V <_S D <_S C <_S L.
\]

Same-thread sequenced-before edges between SC operations are strong
happens-before edges, so no mixed-order assumption is hidden here. The floor
lemma applies to this acquisition. A later new acquisition placed after L
in S cannot successfully validate p after D; it can only acquire r or a later
root. The prefix-support lemma in `LIFETIME_CUTS.md` already covers every
eligible old object accessible through those newer roots by marking `S_r`.

An unvalidated Root announcement still authorizes no dereference. It can
conservatively keep a matching descriptor alive, or be ignored if unknown
under the support-cut theorem. It cannot turn a stale pointer into a borrow.

## 5. A Release shrink either preserves the cover or ends the old accesses

The SC collector load L can therefore observe A or a later slot modification.
There are four relevant cases:

1. **L reads A (Root).** The collector marks that root's complete native
   support and retains its descriptor. Missing a later shrink is conservative.
2. **L reads a Release Entry projection.** The exact object remains marked.
   All prior accesses to the view are sequenced before the Release store,
   which synchronizes with the SC/Acquire scan. Therefore those accesses
   happen before any descriptor destruction sequenced after L. No future
   view access is permitted by the narrowed guard.
3. **L reads a Release clear.** Every access authorized by that guard is
   sequenced before the clear. The acquire scan imports those accesses
   before reclamation. The old capability has ended.
4. **L reads a later segment.** All accesses from earlier completed segments
   are sequenced before that segment's SC announcement, and before any later
   Release store it contains. Reading its SC announcement or Release store
   supplies the acquire synchronization for those prior accesses. Its own
   surviving support is handled by its Root/Entry certificate and the cut.

This proves both required properties. The collector does not overlook a
continuing permission, and an omitted permission's earlier non-atomic native
or layout accesses happen before destruction. Merely arranging a plausible
wall-clock schedule is not enough for the latter obligation.

**Restricted Release-narrowing theorem.** Under the exact ordering and API
premises in section 1, replacing only projection and final clear stores by
Release preserves the descriptor/native safety and the ownership partition
of the SC support-cut construction. Root publication and ownership-chain
rules are unchanged. The theorem applies to arbitrary numbers of sequential
borrow segments and properly synchronized slot-owner handoffs.

No existing scalar Release-prefix proof is being reused to cover conflicting
writers. The new argument relies on SC admission floors plus monotone native
permission reduction. The scope remains immutable views, expected-root-only
inheritance, fresh native births, no resurrection, and one exclusive collector.

## 6. Negative controls that delimit the result

### 6.1 Release-only initial admission is insufficient

Initially current is old and the reader slot is Empty. The reader performs
`slot.store(Root(old), Release)` followed by an SC current-root load that
returns old. Another thread removes old with an SC root store/CAS and then
does an SC slot scan returning the initial Empty. The SC order can be
`reader validation < removal < scan`. The initial slot announcement is not
an SC member, so the coherence edge from the scan to that announcement does
not force the contradictory SC order used by the floor lemma.

With no read-from edge from the announcement to the scan, Release/Acquire
does not synchronize those operations. This is the relevant store-buffer
counterexample: the reader can authorize access while the remover misses its
announcement. It remains possible even though root accesses and the scan are
SC. All-Release admission is a rejected candidate, not a portable optimization.

### 6.2 Relaxed projection/clear lacks the final-use edge

If a scan reads a Relaxed Entry projection, it need not acquire the preceding
ordinary reads of the view. Reclaiming that descriptor then lacks the required
ordering from those reads to lifetime end. Similarly, reading a Relaxed clear
need not order the last native use before destruction. A later validation
cannot repair this missing edge. C++20's release sequence does not include
an arbitrary following plain store merely because it came from the same
thread; treating a Relaxed clear as part of the initial SC store's release
sequence would be an invalid argument here.

These are language-memory-model failures; the model's witness records the
missing happens-before relation, rather than executing undefined Rust code.

### 6.3 An Acquire-only collector scan has no SC floor

Downgrading the slot scan to Acquire also removes the relevant endpoint from
the SC coherence constraint. It can read pre-admission Empty without acquiring
the announcement. A different fence protocol might repair this, but it is
outside this candidate and must not be silently introduced by the benchmark.

### 6.4 More general shrinking is not automatically allowed

Publishing a certificate in a different slot can be missed by a distributed
scan; increasing a permission can resurrect an object already reclaimed;
an unsynchronized new owner can break the single-slot modification history.
The negative controls in the first model remain necessary.

## 7. Expected hardware question and evidence boundary

On the already inspected x86-64 lowering, SC pointer stores use `xchg` and
Release pointer stores use ordinary `mov`. If the actual optimized new loop
retains the intended operations, this candidate should reduce a point guard
from three hot-path `xchg` operations to one, and a full snapshot from two to
one. It still writes the participant slot, and SC admission can still cause
store-buffer and coherence costs. No PMU traffic reduction follows from
instruction inspection alone.

The implementation must retain an all-SC control with the same data layout,
lookup, workload, allocation, and collection policy. Freeze source and inspect
the actual benchmark loop before interpreting timings. A faster micro-path
does not by itself establish a faster complete state engine, and a slower
result would identify another physical cost rather than invalidate the
conditional ordering proof.

`../model/check_release_narrowing.py` is a restricted relation checker. It
enumerates read-from choices, coherence edges, happens-before closures, and
possible SC orders for small litmus graphs, plus longer slot-history floors.
It does not model the entire Rust program, every C++ axiom, arbitrary pointer
reuse, allocator behavior, or real ARM/POWER execution. Its accepted outcomes
are finite supporting controls, not a Loom/GenMC/herd7 result.

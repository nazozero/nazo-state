# Independent review: Release narrowing and native ownership return

**Verdict:** no confirmed memory-safety or ownership-transfer blocker was found
in the reviewed candidate, subject to the exact API and ordering restrictions
below. The Release-only exit optimization is accepted for controlled hardware
comparison with the all-SC implementation. This is a source and proof review,
with a discriminating independent test; it is not whole-program formal Rust
verification, a general SMR result, or approval to merge the main branch.

## Reviewed artifacts

| Artifact | SHA-256 at this review |
| --- | --- |
| `prototype/src/lib.rs` | `e556332fc5198599cb94ea6c3ea7db794a922803de5147c36c4caab03d18c522` |
| `theory/RELEASE_NARROWING.md` | `7a7601d17b905c4d33bf8477918614e05c1650198cbf23343382be58a88b6b2b` |
| `model/check_release_narrowing.py` | `ea44ac9a9663d83011254edf6ca56969f3df0215fab53446ec9074e3cd27982b` |
| `prototype/tests/return_review.rs` | `fb8740773ce147363753036fb25a1e0417555c05d1413131ff2d16d9377a9709` |

These are the actual working-tree bytes reviewed, not a presumed future
checkpoint. If the frozen candidate differs, its changes require rebinding
this review or a recorded follow-up. The base algorithm's review and remaining
limits are in `INDEPENDENT_REVIEW.md`. Rust tests below used 1.100.0 and Edition
2024. No benchmark, instruction-lowering, RSS, or PMU result is certified by
this review.

## 1. Mixed SC/Release proof

The independent audit checked the stated normative premises against the fixed
C++20 draft [N4861, atomics.order](https://timsong-cpp.github.io/cppwp/n4861/atomics.order)
and [intro.races](https://timsong-cpp.github.io/cppwp/n4861/intro.races). In
particular, it did not assume that the SC order respects every ordinary
happens-before relation in a mixed-order program.

For SC admission `A`, SC validation `V`, successful SC removal `D`, collector
SC cut-root validation `C`, and that collector's SC slot load `L`, a relevant
old Root gives `A <S V <S D <S C <S L`. The same-thread SC edges use strong
happens-before; root allocation identity and coherence provide the other
edges. If `L` read a slot modification preceding `A` in modification order,
then `L` would be coherence-ordered before `A`. N4861 `atomics.order/4.1` would
require `L <S A`, a contradiction.

Hence the scan cannot lose a continuing capability by reading an Empty from
before its SC admission. It may read the admitted Root, its later Entry
projection, its final clear, or a later synchronized slot segment. Observing
the Root is conservative. Observing a Release projection/clear provides the
Acquire edge from previous ordinary uses to subsequent destruction. Observing
a later segment also imports the completed earlier uses through the slot's
sequenced and synchronized history.

The proof's distinction between the modification identity of an Empty and its
word value is correct. Repeated zero values do not require a numeric generation
counter for the admission-floor argument. Existing address-ABA and confirming
pointer-provenance obligations remain those of the base hazard acquisition.

The actual source retains SC order on initial Root announcements and retries,
both root loads, root CAS success/failure, collector cuts and both kinds of
slot scan, and slot-owner claim/release. `NARROW_ORDER` changes only projection
and final clear stores, including the participant's final clear. The participant
then releases its `claimed` flag with an SC store; a future successful SC claim
supplies the owner-handoff synchronization. No guard expansion or cross-slot
handover was added.

### Checker review and rerun

The checker enumerates sources of slot reads in fixed litmus graphs, builds
sequenced-before, direct synchronizes-with, happens-before, strong
happens-before and coherence relations, and checks existence of an SC order.
The strong-happens-before sandwich rule is applied only in graphs without
consume, where ordinary and simply happens-before coincide. Its transitive
coherence treatment is valid for these ordinary-read/write graphs. It does
not purport to implement the full Rust/C++ model or arbitrary RMW/fence cases.

An independent rerun completed successfully:

* The accepted SC-admission/Release-exit cases, two sequential borrows, and
  all-SC control had no missing final-use happens-before obligation.
* Release admission and Acquire-only scanning admitted the expected stale
  initial-Empty witness.
* Relaxed projection and Relaxed clear admitted the expected missing-use-edge
  witnesses. These are language-model failures, not executed unsafe Rust tests.
* The longer history check covered 62 slot-history shapes, 17,454 candidate
  source/order placements, and 1,755 accepted placements, with no source before
  the required SC-admission floor.

The finite checker is supporting evidence for the stated proof. Its model
does not include arbitrary allocator reuse, actual Rust pointer provenance,
whole-program control flow, or real ARM/POWER executions. Those omissions are
explicitly disclosed in its output and in the proof note.

## 2. Actual ownership-return code

The audit checked `Removal`, `remove_owned`, `narrow`, and `try_recover` in the
source hash above, together with the unchanged ownership partition in `collect`.

`remove_owned` removes an exact Entry from the protected expected directory.
It publishes a new View with no fresh birth Owners, and grants a ticket only
after a successful expected-root CAS. Root protection remains installed until
the same slot is narrowed to that Entry. Failed CAS destroys only unpublished
metadata and grants no ticket. There is no post-publication user callback or
unprotected gap in this handover.

`try_recover` checks Domain identity before indexing or collecting, then runs
normal collection while the ticket still protects the target. This preserves
the target Owner whether it is in a retained birth View or the orphan pool.
The method proceeds only if the exact Owner is present in the pool.

The second SC scan excludes only the consumed ticket's own slot. It rejects
another matching Entry, and rejects a matching retained Root whose immutable
directory contains the target. It dereferences only View pointers from the
collector-owned inventory. Unknown valid roots cannot contain the target:
normal collection's cut occurs after its removal and future publication cannot
resurrect that Entry. Unknown stale announcements cannot acquire a removed
View. The single collector keeps the inventory stable throughout this scan.

After a successful scan, the implementation removes the unique raw Owner into
`ManuallyDrop`, clears the ticket without invoking user destruction, and only
then constructs the Box that yields `(K,V)`. The target cannot be freed twice,
lost between inventories, or made uniquely owned while another permitted
borrow remains. All identity tests in this stage avoid user hashing/equality.
The consumed ticket cannot have a safe Rust reference used after that move.

For the Release feature, the second scan retains SC order and therefore uses
the same admission-floor and last-use Acquire argument as normal reclamation.
Downgrading it to Acquire would require a new proof and is outside this review.

## 3. Independent inherited-Root test

`tests/return_review.rs` is separate from the implementer's four ownership-return
tests. Its target is the second scan's Root branch, which is not established by
testing a paused borrower of the target's birth View alone.

The test creates `r0={a}`, then `r1={a,b}` where `r1` merely inherits `a`. A
reader holds Root(`r1`), and a remover publishes `r2={b}` with a ticket for `a`.
Explicit ordinary collection asserts that `r0` was reclaimed while `r1` was
retained. Thus `Owner(a)` has moved to the pool even though `r1` can still
borrow `a`. `try_recover` must return the live ticket.

The same reader then narrows Root(`r1`) to Entry(`b`), and remains holding that
different Entry. Recovery of `a` must now succeed. The test checks the original
nested allocation address, mutates the recovered owned payload, and verifies
that each non-Clone native value is destroyed exactly once. This distinguishes
whole-Root retention, exact Entry retention, and real native ownership return.

Both commands passed independently with one test and zero failures:

```text
cargo +1.100.0 test --manifest-path research/native-lifetime/prototype/Cargo.toml --test return_review
cargo +1.100.0 test --manifest-path research/native-lifetime/prototype/Cargo.toml --test return_review --features release-narrowing
```

This review does not duplicate or certify the root process's full test suite;
that process records its complete verification separately.

## 4. Explicit boundaries and nonblocking API point

`RemoveError::Missing` currently means absent in the consumed snapshot. There
is no root validation on that early return, so it must not be described as a
new current-state absence observation at the method call. The successful remove
and conflict paths do validate through the CAS. This distinction is recorded
in `OWNERSHIP_RETURN.md` and should remain explicit in any public API description.

A paused Root or matching Entry can postpone recovery indefinitely. Dropping
the ticket abandons the extraction request and leaves future destruction to
the Domain. A native Drop panic from unrelated ordinary garbage inside
`try_recover` may unwind the consumed ticket; removal remains committed and
the target remains Domain-owned. No successful ownership return or transactional
rollback is reported on that panic path.

The outer `K,V` move on successful recovery is permitted only after borrows
end. The API preserves native nested allocations and requires no Clone; it
does not promise a fixed outer address after return or a Pin contract. Existing
Domain-drop panic leak limits, finite participant registration, metadata-copy
costs, root-CAS conflicts, and lack of Q-region or durable integration remain.

Nothing in this review proves hardware superiority. The two-scan extraction
path is a deliberately small implementation choice, not an established lower
bound, and the Release feature must be measured against the identical all-SC
path with source and generated operations fixed.

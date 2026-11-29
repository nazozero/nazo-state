# After C4: disjoint publication and the lifetime of commit interpretation

Status: **unimplemented research boundary**. This note adds conditional proofs and
hand-derived finite counterexamples, not a new algorithm, model-checker receipt,
timing result, or progress guarantee. The implemented control remains C4 at
`d48efac4d9cd8680fefe8e925ee2285ef158db4e`; its audit checkpoint is
`49869dabe17e96b02232cbd8f3b3feb538220005`. No prototype or experiment is changed.

## 1. The existing contract itself forbids two same-base successes

The current operation compares **the entire expected View identity**. Each
successful publication creates a fresh View, including a commit whose changes
leave the application-level associations unchanged. An already superseded View
is not republished.

**Proposition 1 — same-base exclusion, proved under this contract.** Two proposals
using the same expected View `v` cannot both succeed, irrespective of their write
sets.

**Proof.** Order their successful linearization points. The first changes current
from `v` to a distinct identity. At the second point, current cannot be `v`, since
View identities do not resurrect while the protected expected allocation remains
live. Its expected-View predicate is false. This contradicts success. ∎

This is an outcome restriction, **not** a lower bound requiring one physical CAS
location or one shared cache line. A distributed representation might implement
the same restriction at different cost. It cannot make both proposals succeed
and still claim to preserve this interface. In particular, validating only the
values of modified keys loses the effect of unrelated or no-op publications on
the expected-version predicate.

A representation by a vector of shard-version identities must preserve the
whole-vector equality predicate, by component validation or an equivalent
certificate. This does not require physically rereading every component in every
possible implementation. Every success must advance at least one logical version
component, even if it changes no application value.
Changing how a whole version is represented does not remove its global
precondition.

## 2. The explicit alternative interface and its actual independence condition

An additional operation could retain a complete atomic snapshot but validate only
an explicitly declared read footprint `R` and write footprint `W`. This is a
**different transaction API**, not a replacement with the same success/conflict
semantics. Private computation and arbitrary `FnOnce` work still execute once;
conflict does not authorize replaying them.

For a minimal investigation, footprints are sets of fixed logical shards. `R`
must cover every dependency of the decision: ordinary reads, absence checks,
predicate/range reads, relevant layout metadata, and write preconditions. Merely
declaring the keys finally written is insufficient. A full-snapshot read used by
the computation may therefore make `R` global.

Two transactions are semantically independent under the sufficient condition

\[
W_A\cap(R_B\cup W_B)=\varnothing,\qquad
W_B\cap(R_A\cup W_A)=\varnothing.
\]

For example, from `(a,b)=(0,0)`, transaction A reads `b=0` and writes `a=1`, while
B reads `a=0` and writes `b=1`. Their writes are disjoint. If both return success
while relying on those reads, neither serial order explains both observations.
Atomic publication of each transaction alone does not fix this validation error.

A simple descriptor implementation could acquire/validate all locations in
`F=R∪W`, using an unchanged new value for read-only components. Disjoint `F`s give
a stronger sufficient condition for physically separate decisions. Shared
read-only footprints can be semantically harmless yet still interfere in that
implementation; avoiding that interference is another obligation. The existing
whole-View operation remains the global-validation case.

## 3. Two finite witnesses that a distributed publication must survive

Let an immutable descriptor `T` contain, for each affected shard, its expected
Root and proposed Root. Its atomic status changes once from undecided to committed
or aborted. A physical shard word can contain either a plain Root or `T`. Resolving
`T` selects its expected Root before commitment and its proposed Root after
commitment. This is an abstract specification for the witnesses, not sufficient
implementation pseudocode.

### Witness A: unchanged physical words do not validate an atomic snapshot

Both physical words contain `T` throughout. Its old roots are `(A0,B0)` and its
new roots `(A1,B1)`.

| Step | Event | Logical state or reader result |
| --- | --- | --- |
| 1 | `T` is undecided; reader resolves shard A | `(A0,B0)`; reader obtains `A0` |
| 2 | `T.status` becomes committed | `(A1,B1)` |
| 3 | Reader resolves shard B | Reader obtains `B1` |
| 4 | Reader rechecks both physical words | Both still equal `T` |
| 5 | Raw-word validation accepts | Returns `(A0,B1)`, which never existed |

Protecting the allocation of `T` does not freeze its status. Even independently
safe native borrows of `A0` and `B1` do not make this a consistent snapshot. The
validation object must include the complete **interpretation closure**: the
descriptor identity, immutable alternatives, and decision state, or an equivalent
validation of the resolved logical roots.

Memoizing one decision for `T` only fixes this particular fracture. It does not
establish a common cut across different descriptors: if `T1` writes `a=1`, then
`T2` reads that `a=1` before writing `b=1`, a reader combining an earlier `a=0`
with the later `b=1` still returns a state that never existed. Aggregate validation
must account for these cross-descriptor dependencies.

### Witness B: one shard's retirement does not retire a shared descriptor

Assume `T` has committed and remains physically installed in shards A and B.

| Step | Event | Remaining physical support |
| --- | --- | --- |
| 1 | Both shards still contain `T` | A and B can expose `T` to new readers |
| 2 | A is cleaned and advanced to a later Root | B still contains `T` |
| 3 | An anchor-only rule treats A's cut as `T`'s death and frees `T` | B is unchanged |
| 4 | A new reader loads B and resolves its word | Dereferences freed `T` |

This is a descriptor-lifetime failure even if every native Entry and every
shard-local View has a correct C4 partition. The shared descriptor has support
from a different physical structure.

Closing present support is also insufficient if an installer can recreate it.
A helper may read `T` as undecided and pause before `CAS(old,T)`. Another helper
aborts `T`, restores installed words to `old`, and retires it. The delayed CAS can
then install `T` again unless the acquisition protocol forbids or safely repairs
that step. A helper hazard only delays freeing while held; clearing it with `T`
left in a shared word does not close future reader access. This is a finite
extension of Witness B, not a claim that standard MCAS protocols have this bug.

These are hand-derived traces. They have not been run as a new finite-state
model or native test.

## 4. A useful conditional composition target

The following lemmas isolate what would suffice without pretending to provide
the missing descriptor protocol. Start with an SC abstract execution; no C2
Release narrowing is automatically inherited by new descriptor transitions.

### 4.1 Atomic decision

**Conditional lemma.** Suppose a descriptor protocol ensures:

1. Every validated footprint location has the expected logical Root when acquired;
   all required locations remain conditionally acquired at the decision point.
2. Only the one-way commit decision changes the transaction's logical Roots.
   Installation, abort, and cleanup preserve the specified logical values.
3. A decision cannot succeed after any required validation has been invalidated;
   stale installers and helpers cannot violate this or resurrect retired metadata.
4. All descriptor/Root accesses have separately established lifetime protection.

Then the successful decision is an atomic publication of all `W` components.
Disjoint acquired footprints can use different decision words; atomicity alone
does not require one global decision location. This follows by interpreting
pre-decision state through expected Roots and post-decision state through proposed
Roots. It does not prove that the four premises can be implemented cheaply, or
that the resulting implementation is lock-free.

### 4.2 Complete snapshots without a numeric generation

Assume each `read_resolved_root(s)` is linearizable and can grant a protected Root
identity, with lifetime admission and confirmation already proved. The descriptor
may require separate temporary protection during resolution. Returned pointers
must have valid confirming provenance. An individual logical shard Root is never
republished after replacement, and protection prevents its allocation being freed
and reused.

Acquire one protected Root for each shard. After all grants, validate every
resolved logical Root again. Accept only if all identities match, retaining the
grants through validation.

**Conditional lemma.** An accepted vector is one complete atomic snapshot.
Let `g_s` be the first grant's linearization point and `v_s` its validation point.
Equality plus non-repetition makes shard `s` stable throughout `[g_s,v_s]`.
All grants precede all validations, so these intervals share
`[max_s g_s,min_s v_s]`. The vector exists in that common interval. ∎

This needs no wrapping numeric tag under the stated identity/protection premises.
It can retry forever under continuous writes. It also charges at least this
construction's per-shard grants and validation reads, fixed slot capacity for all
simultaneously retained Roots, and whatever descriptor protection/helping needs.
It is not a constant-cost replacement for C4's one-Root snapshot. Witness A fails
its resolved-Root validation at A. Constructing the assumed safe logical reads and
aggregate validation across concurrent descriptors remains an implementation
obligation; remembering each descriptor's status once does not establish it.

### 4.3 Native ownership is separable from descriptor ownership

Restrict a first experiment to native allocation identities with a fixed shard
assignment. A new View inherits only from that shard's actual predecessor plus
fresh allocations. There is no live cross-shard migration or duplication of an
identity. Require each successful decision to transfer the corresponding C4
responsibilities exactly once, and each failed/private proposal to retain unique
cleanup responsibility until it is safely destroyed.

Under these premises, the disjoint union of the per-shard C4 partitions is a
global native partition:

\[
\mathcal A_D=
\biguplus_s\left(S_{s,\mathrm{current}}
\uplus\!\biguplus_{i\in J_s}D_{s,i}\uplus C_s\right),
\]

with the same explicit local cut bundles and RAII destruction batches as C4.
This is a set/ownership composition lemma; its premise includes safe transfer at
the commit decision. Full-snapshot permission is the union of the protected
shard-Root supports. Moving a live native identity from A to B would invalidate
the simple proof: A's removed set could announce death while B still supports it.

The descriptor does **not** automatically belong to this native partition. Its
responsibility must cover every shard word that can still expose it, readers and
helpers, and every remaining capability to install it. Likewise, prepared native
births and proposed Views can become shared with helpers before the final
decision; the one-writer C4 private-cleanup proof cannot simply be copied.

## 5. The next precise research object

The useful next object is a **once-only ownership transfer for a commit's complete
interpretation closure**, coupled to closing every publication and reinstallation
path. A candidate must establish all of the following before performance work:

- The old whole-View contract still rejects the second same-base proposal. Any
  local-validation operation is separately named and states its read dependencies.
- Atomic full snapshots reject Witness A; cross-shard metadata reclamation rejects
  Witness B and its delayed-installer extension.
- Descriptor decision, cleanup, retirement, native-birth failure, and owning return
  keep one destruction responsibility at every intermediate step and under the
  chosen ordinary-unwind contract.
- Fixed participant permissions suffice for the actual helping/interpretation
  depth, or their additional capacity and acquisition costs are made explicit.
  Native birth registration is not silently reintroduced as a descriptor registry.

A smallest next model could use two shards, two transactions, one full-snapshot
reader, one collector, and pauses before installation, decision, cleanup, and
retirement. It should keep both interface contracts as separate controls. This
note has not implemented that model and claims no removal of C4's publication
bottleneck.

## 6. Primary-source overlap and priority boundary

[Harris et al., DISC 2002, *A practical multi-word compare-and-swap operation*](https://www.microsoft.com/en-us/research/publication/a-practical-multi-word-compare-and-swap-operation/)
already permits nonoverlapping updates to proceed concurrently using single-word
CAS. Descriptor-mediated atomic publication is therefore prior art, not an
original result here.

[Guerraoui et al., DISC 2020, *Efficient Multi-Word Compare and Swap*](https://drops.dagstuhl.de/storage/00lipics/lipics-vol179-disc2020/LIPIcs.DISC.2020.4/LIPIcs.DISC.2020.4.pdf)
explicitly connects deferred descriptor cleanup with epoch reclamation and
addresses stale conditional installation. Its lower bound concerns lock-free,
disjoint-access-parallel MCAS: some execution needs CAS on at least `k` distinct
locations for a `k`-word operation. It is not a universal bound for this native
state engine or a proof of one global CAS bottleneck.

The unresolved question here is the cost and correctness of composing such
publication with C4's native ownership partition, protected projection, and full
snapshot contract, while accounting for descriptor lifetime itself. No global
novelty or hardware advantage is claimed.

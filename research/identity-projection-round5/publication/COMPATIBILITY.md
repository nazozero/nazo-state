# Validated adaptive covers: a scoped P/Q compatibility result

## Evidence and claim boundary

The Q parent is #34, commit
`1778a60935b851e463d02cc05b3a7b50d20b8fd3`. The P parent is #33,
`f0c662d9da699985c03b158c7d0ae39c21e8d9f7`, specifically
`theory/INDEPENDENT_REVIEW.md`, `theory/LINE_GROUP.md`,
`theory/NATIVE_LIFETIME.md` and `prototype/src/group.rs`. The latter inherits
#25 `35379f847c97405391c0cd38ada2b287a19476a8`.
These are immutable published inputs. A read of #33 and the repository's
issue index on 2026-11-29 found no newer published P checkpoint. The active
integrated issue #37 is not a substitute for a P publication proof.

The result below extends the *argument* of P's release-prefix lemma from a
fixed read footprint to an adaptively chosen certificate cover. It does not
claim that double collection, version validation, copy-before-redirect, or
tag-based relocation is new. It does not establish general multiwriter
publication, arbitrary native-pointer reclamation, wait freedom, or an
implemented concurrent version of Q's map. The executable model is a small
reads-from abstraction, not a Rust/C++ axiomatic memory-model checker.

## 1. Why unchanged dictionaries still require a routing proof

Let an exact key `k` remain present with the same native value throughout a
physical move from region A to region B. All *logical* dictionary outputs
are unchanged. Consequently a seal-coverage test that considers only changed
logical dictionary rows is vacuous. Yet this execution returns a false miss:

1. Reader reads the old routing certificate `route(k)=A`.
2. Writer copies the stable handle to B, redirects the certificate to B,
   then removes the handle from A.
3. Reader scans A after removal and returns absence without revalidating
   the certificate.

There is no linearization point for this miss: the key is always present.
Cache-line co-location does not change the argument; a line is not a
multiword atomic snapshot. A constant bound on survivor moves also does not
rule out this history. The routing relation itself must have a publication
contract, even when logical contents do not change.

This is closely related to the relocation false-miss problem identified in
MemC3 (NSDI 2013, section 3.2). That paper combines tags, a separately found
displacement path, backward vacancy propagation and version validation.
Those mechanisms are relevant controls, not original results of this work.

## 2. Definitions

An execution has a single writer's totally sequenced installation order
`W1,W2,...`; `S_j` is the physical state immediately after prefix `j`.
Initialization is prefix zero. Each atomic *word* has a stable address during
the query. The complete word includes all generation/phase bits the protocol
uses, not just its decoded key tag or occupied bit.

A deterministic query program `D(k, S)` reads words adaptively: the next
address, candidate mask, termination decision and answer may depend on `k`
and previously read words. Its visited addresses form a *cover*. This cover
can include routing, absence and move-certificate words, candidate handles,
the capacity root and overflow metadata. A *coherent-prefix contract* says
what the program means on every admitted `S_j`. For a logically unchanged
relocation it must return the same exact answer on every prefix. For a
transactional update, a P decoder or another proved protocol must make each
prefix represent the appropriate old or new logical state.

The cover need not contain every physical field. It must contain every
mutable field that actually controls this query's path or answer. A field
that supplies an address through a native pointer also creates a lifetime
obligation before that address is accessed.

## 3. Adaptive release-prefix lemma

### Premises

1. One writer performs all installations in a total sequenced-before order.
2. Every installation is a Release store of a complete atomic word.
3. For each address, no complete stored word repeats during the admitted
   object lifetime/generation horizon. Fresh nonwrapping generations suffice. Merely comparing tags,
   pointers, occupancy, or decoded values does not suffice.
4. The reader obtains its first sample of each visited address by Acquire
   load, records it, and reuses that sample on any subsequent visit. Every
   branch and candidate selection uses only these first samples plus fixed
   input. No unrecorded mutable side channel selects an address or answer.
5. After *all* first sampling and adaptive traversal are complete, the reader
   validates *every* visited address, in any fixed order, by Relaxed loads of
   the complete words. It accepts only if every word equals its first sample.
   An early negative terminal still validates its visited cover.
6. Every visited address remains valid throughout collection and validation.
   Any native key/value access is separately protected and obeys Rust's data
   race rules. Validation is never treated as a cure for an earlier unsafe
   dereference.
7. For the semantic corollary, the coherent-prefix contract holds, and `D`
   terminates for this input on every admitted prefix.

### Statement

Every accepted first-sample trace is exactly the trace that `D` would execute
against some single writer prefix `S_j`. Therefore its candidate selection,
negative answer, or exact handle result has the coherent-prefix meaning.

### Proof

For an accepted trace, let `F` be the finite set of sampled addresses.
Associate each sample with the installation it reads from. Let `W_m` be the
latest such installation in writer order, treating initialized cells as
rank zero. If `m=0`, initialization supplies the desired prefix.

The first load reading `W_m` is Acquire, so `W_m` and every earlier writer
installation happen before every validation load: all validations follow the
entire first collection. For any `c` in `F`, let `W_j` be its latest store at
or before `m`. Atomic write-read coherence prevents its validation load from
reading a source older than `W_j`. By equality and per-address nonrepetition,
the validation source equals the first sample's exact source. That source
is at or before `m` by definition, so it must be `W_j`.

Thus every sampled word equals `S_m` restricted to `F`. Induct on the
deterministic query's instruction/branch trace. Its input and initial branch
are equal; at each visited address its recorded sample equals the value in
`S_m`, so it makes the same next decision and reaches the same next address.
It follows the identical finite trace and returns the identical answer.
The adaptively chosen nature of `F` does not affect the prefix argument.
QED.

This proves a coherent-prefix observation. A complete history theorem must
also define real-time/non-overlap requirements. Under the parent's
synchronization-respecting single-object history contract, the same
compatible-prefix interval argument applies: the interval comprises prefixes
between the latest sampled source and the next overwrite of any visited
word. It is not an unrestricted physical-clock or multicomponent
linearizability claim.

### What is and is not saved

The lemma does not require an independently stored *global* version solely
to make a small adaptive query's snapshot coherent. P's per-word information
can supply the necessary provenance when all its premises are met. It does
not remove that information. If the visited cover has `r` distinct atomic
words, the simple implementation uses `r` first loads plus `r` validation
loads, local storage for `r` address/sample pairs, branching and retries.
Those local pairs are transient query state, not a maintained per-key Locator.
For a fixed small region the code can specialize this storage; a general
growable query may need more temporary space. Native protection, full-key
comparison, allocator cost and the dependency chain remain additional.

SIMD comparison of local loaded samples is compatible. Racing plain SIMD
loads over mutable non-atomic storage are not justified by this theorem.
Nor may overlapping atomic loads of different widths be substituted without
an independently valid Rust access model.

## 4. Necessary route/certificate obligations for Q

### Single-store terminal coverage lemma

Suppose two admitted coherent physical states `S-` and `S+` differ in only
one atomic word `f`, and the deterministic query `D(k, ...)` returns different
logical answers in those states. Then its complete first-sample path must
read `f` in **both** states. If one path did not, every word it reads would be
identical in the other state. Induction on its decisions would produce the
same path and same answer there, a contradiction.

Consequently a protocol whose final single store changes a set of query
answers must place that store in the intersection of those queries' complete
accepted covers immediately before and after commit. This is a necessary
condition, not a sufficient construction. It applies to nonlinear adaptive
negative terminals as well as P's fixed linear decoder rows. It is a direct
decision-tree indistinguishability derivation; worldwide priority is not
claimed.

The intersection is over atomic *words*, not cache lines. Two readers can
touch the same 64-byte line but different words and fail this condition. If
several changing keys have disjoint tile-negative covers, a single-store
atomic group publication needs an enlarged observable cover, suitable
redundancy, or another protocol. This does not rule out multi-store atomic
publication with a different read/repair grammar.

For a representation-only relocation the logical answers do not change, so
the lemma is vacuous. Section 1's false miss still requires the separate
coherent-prefix and validated-adaptive-cover obligations. These two facts
explain why a seal proof for logical values alone is not a routing proof.

| Q feature | Required P-compatible obligation | Cost still charged |
|---|---|---|
| Negative tag/certificate test | Validate every word whose value permits early absence; conservative approximate positives require exact candidate checks | Certificate loads, equality mask, validation, exact collisions |
| Local relocation | Every coherent prefix admits the query decoder; include routing state in coverage even if logical contents are unchanged | Handle/tag movement, stamp or encoded residual writes |
| Candidate-slot reuse | Exact key/handle and phase must belong to the same accepted state; full stored versions must not ABA | Slot generations, validation, reuse admission |
| Arbitrary full keys | Fingerprints select candidates only; equality checks the complete immutable protected key | Full key memory/dependency cost and collision chains |
| Capacity split/merge | Collect and validate routing/capacity identity; keep visited old/new regions alive; prove both query and writer transformation semantics | Temporary regions, root updates, old-region retention |
| Stable non-Clone value | Transfer or duplicate safe handles, not native value bytes; protect acquisition before first dereference | Allocation, guards/retention, exact destruction |
| Conflicting writers | Establish conflict admission and a suitable installation order before using the lemma | CAS/locks/helping or another proved protocol |
| TTL cleanup | Expiration visibility and physical reclamation have distinct linearization/lifetime rules | Clock read, expiry metadata, cleanup work |

P's present scalar word contains 16-bit base, 16-bit delta, 31-bit generation
and one seal bit. An arbitrary pointer, full `u64` hash or complete key does
not fit into the 16-bit payload by declaration. A bounded 16-bit stable-handle
experiment is legitimate if the registry and lifetime costs are counted.
It is not a general native map implementation.

The current Q sequential prototype may move `Box` owners safely under
exclusive `&mut self`. Concurrent transient duplicate handles cannot both
be owning `Box` values. A separate ownership protocol, retained immutable
nodes, or another proved borrowing discipline is required.

### Application to the proposed four-line tile

The round-five candidate fixes a 64-byte header containing 24 `u16`
descriptors (occupied, three-bit region eligibility and twelve-bit filter),
with overflow/count fields in the remainder, and three owner lines of eight
stable `Box<Node<K,V>>` owners each. A header projects exact object identities
for candidate selection and bounded augmenting-path discovery. The current
implementation is sequential; `Box` transfers rely on exclusive borrowing.

A hypothetical concurrent conversion cannot simply cast that header to
atomics while continuing plain SIMD loads. A 48-byte descriptor array spans
six aligned eight-byte words. Using whole-word atomic loads would require
each update to preserve the exact whole-word representation and generation
contract. The twelve-bit tags already occupy their declared bits: adding
P's base/delta/generation/seal fields changes capacity, encoding or storage.
This is a concrete representation tradeoff, not a free annotation.

The candidate mask is only the first stage. The selected owner word, complete
key/hash, overflow link and any root used during resizing must have matching
publication/lifetime semantics. P's scalar Local Seal can supply a logical
decoder for a fixed bounded handle-vector experiment, but independent
per-field reads of that vector are not an atomic header snapshot. Its
whole-union snapshot or a separately proved adaptive decoder is required.

The admissible movement bound of two survivors concerns endpoint layout.
Making the copy/redirect/remove prefixes safe can require temporary duplicate
handles and extra stores. Those stores and temporary ownership are not
included in the sequential two-move theorem and must be measured separately.
The constructive compatibility contribution here is to identify a sufficient
validation condition and the exact extra proof obligations, not to assert
that the implemented four-line map already meets them.

## 5. Counterexamples retained by the executable model

`adaptive_cover_model.rs` checks exact small traces using integer object IDs.
It neither dereferences pointers nor executes undefined behavior.

1. **Omitted route validation:** the always-present key moves A→B; old route
   plus cleared A produces a false negative. Validating only candidate words
   accepts it.
2. **Only the final route store is Release:** reading a later Relaxed source
   erasure does not import the earlier route redirect. Both collections can
   retain the old route while observing erased A in the abstract reads-from
   model. Requiring every installation Release rejects this combination.
3. **ABA after a round trip:** root/route values can return to their original
   value while a selected leaf changes. Value-only validation can accept
   samples that never formed a coherent prefix. Exact fresh versions reject
   them. The model compares complete versioned words in the positive case.
4. **Rolling validation:** validating the root before the candidate is first
   read allows a later writer move to invalidate the already checked route.
   All first loads must precede all validation loads for this lemma.
5. **Erase-before-redirect:** even a perfectly coherent prefix may omit an
   always-present key. Double collection cannot repair an invalid physical
   intermediate state. This is a distinct construction failure.
6. **Lifetime gap:** loading a valid handle, then freeing it, then attempting
   to dereference or increment its reference count is unsafe. Detecting the
   changed route afterward is too late. A finite symbolic schedule records
   the violation; no unsafe Rust is run.

All positive model counts concern only the generated source choices and
explicitly modeled release-prefix imports. They do not establish exhaustive
weak-memory coverage, machine performance or a complete native dictionary.

Reproduction (Rust **1.100.0**, Edition **2024**, no dependencies):

```sh
rustc +1.100.0 --edition 2024 -D warnings \
  research/identity-projection-round5/publication/adaptive_cover_model.rs \
  -o /tmp/q34-adaptive-cover-model
/tmp/q34-adaptive-cover-model
```

The checked initial campaign has three positive traces and nine accepted
source assignments, including two early-negative terminals. It finds one
nonprefix false miss for each of omitted-route-validation, route-only-Release
and value-only-ABA controls, plus the three explicit schedule witnesses.
These intentionally tiny counts are not multiplied into a broad verification
claim. `model-receipt.json` binds the source and compiler used for this run.

## 6. Smallest useful next concurrent experiment

### A possible shared observation in the grouped forty-bit construction

The later grouped representation proposal partitions the 24 positions into
eight class intervals described by one packed count word. Physical class
membership carries three future route bits per resident, with forty explicit
count bits describing the intervals. The following is a compatibility
hypothesis, not an implemented native protocol.

A query already reads the packed counts to determine its class interval.
Consequently that word lies in every such query's cover. If forty of its 64
bits encode the counts, the remaining 24 could carry a version or local
commit stamp. A suitable protocol could therefore avoid a *separate version
location*. It would still pay for those version bits, atomic updates,
validation, retries and generation exhaustion/reuse. Reusing an observation
location does not make publication free.

Raw counts are insufficient as versions: deletion followed by reinsertion
can restore the same counts while changing the owners and their ordering.
The complete packed value must meet the no-repeat premise, or an alternative
proof must handle its repetitions. A 24-bit finite stamp requires explicit
exhaustion or a proved safe reuse rule. It is not permission to wrap under a
paused reader.

There is also a direct intermediate-state counterexample. Let class `c`'s
old count word select an interval containing key `k`. During an update,
copy `k` from the first position of that class to a position just beyond the
old interval, then clear its old position before the count word commits the
expanded interval. A reader using the still-old count word scans its entire
declared interval and misses `k`, although `k` is logically present throughout.
Even a perfectly validated old count can accept this coherent bad prefix.
The count word's common-cover property alone does not encode the old/new
interpretation of the moved tags and owners.

Keeping the old representation accessible until a commit, then validating
the complete relevant cover with protected lifetimes, is a candidate repair
direction. It does not authorize duplicate owning `Box` values, unprotected
pointer dereferences, racing plain SIMD loads or immediate reuse. P's
adaptive-prefix lemma requires atomic word accesses and an admitted decoder
for every coherent installation prefix; the native owner protocol remains
an independent obligation. The executable publication model's erase-first
witness is the abstract analogue of this interval counterexample. No grouped
native publication implementation or correctness claim is made here.

First preserve the sequential projection as the dictionary oracle. Then
publish only bounded stable integer handles in a fixed two-to-four-region
universe. Freeze the exact atomic word layout and all coherent move prefixes;
derive which encoded cells a negative terminal must observe. Test the
adaptive validated-cover reader with a writer paused after every installation,
with forced stamp exhaustion and exact fingerprint collisions. No online
generation wrap is admitted.

The mandatory controls are an equally specialized atomic packed control if
the logical descriptor fits one word, a same-footprint atomic sequence
counter, and the same native ownership scheme behind an `RwLock` when native
values are added. A pure membership query can be measured separately, but it
must not be presented as complete native lookup. A copy-before-redirect
prototype is a compatibility control, not itself a new algorithm.

This experiment should proceed only once the sequential physical family has
a useful complete-path result or a precise theoretical question requiring
concurrent evidence. Existing locks should not be wrapped around every new
candidate and then credited as a Local Seal breakthrough.

## Sources

- [P fixed independent review](https://github.com/nazozero/nazo-state/blob/f0c662d9da699985c03b158c7d0ae39c21e8d9f7/research/hardware-local-seal/theory/INDEPENDENT_REVIEW.md)
- [P native lifetime boundary](https://github.com/nazozero/nazo-state/blob/f0c662d9da699985c03b158c7d0ae39c21e8d9f7/research/hardware-local-seal/theory/NATIVE_LIFETIME.md)
- [Q fixed recovery and counter-results](https://github.com/nazozero/nazo-state/blob/1778a60935b851e463d02cc05b3a7b50d20b8fd3/research/cache-line-orbits/RESUME.md)
- [Rust atomic memory model](https://doc.rust-lang.org/std/sync/atomic/)
- [Crossbeam epoch: pin before loading a shared pointer](https://docs.rs/crossbeam-epoch/latest/crossbeam_epoch/)
- [Linux RCU: separate removal and reclamation](https://www.kernel.org/doc/html/latest/RCU/whatisRCU.html)
- [MemC3, NSDI 2013, sections 3.1–3.2](https://www.cs.cmu.edu/~dga/papers/memc3-nsdi2013.pdf)

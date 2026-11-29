# Independent review of dynamic keys and membership exceptions

Date: 2026-11-29, Asia/Shanghai. Reviewed theory:
`theory/DYNAMIC-MEMBERSHIP.md`, SHA-256
`8d3582d7be07616d980180dd44e62398f86a4d425859d088a13c956c9f961c06`.
This review independently derives the invariants and boundaries below.
It does not claim an executed test, benchmark or proof-kernel check.

**Verdict:** the dynamic closure theorem and displayed costs are valid for
the stated fixed finite label universes and explicit current-exception
representation. No mathematical correctness blocker was found. Two wording
clarifications requested in review were incorporated: key lookup cost also
applies to raw reads and point mutations, and dense-exception traversal is
the displayed evaluator's cost rather than a universal lower bound.

## 1. The key index and algebra carry different information

The authoritative state is the set of exact keys, each with its current
labels, residual and owned payload. Integer intersection cardinality
`N_hj` determines the ring coefficient `H_hj=ι(N_hj)`, but the reverse
map is generally not injective. In characteristic two, two records may
cancel numerically while remaining two distinct live objects.

The theorem correctly uses `E=H-H0` only for numeric sum reconstruction.
Removing an exception with zero ring coefficient cannot remove records,
discard their payloads or establish that an intersection is empty. No
integer count can be recovered from parity alone. This separation remains
valid over rings with zero divisors, since the proof does not divide.

## 2. Independent local invariant derivation

Write `x_k=r_k+p_j`, `s_h=sum r_k` in column `h`, `H0=AD`, and `z=Dp`.
Then the exact column sum is `s_h+(H0p)_h+(Ep)_h`.

**Insertion.** A new `(j,h)` record of specified value `v` gets
`r=v-p_j`. The residual sum changes by `v-p_j`; the incidence coefficient
changes by `+1_R`, contributing `+p_j`. Their sum is exactly `v`.
The new record does not inherit earlier row mutations retroactively.

**Deletion.** Removing residual `r` changes the residual column by `-r`
and its incidence contribution by `-p_j`. The logical column therefore
loses exactly `r+p_j`. Numeric repair does not require reading or cloning
an unrelated native payload. Returning the deleted logical value is a
separately stated API choice.

**Same-column reclassification.** Moving from row `j` to row `j'` uses
`r'=r+p_j-p_j'`. The residual column changes by `p_j-p_j'`; incidence
changes contribute `-p_j+p_j'`. They cancel, preserving both the record's
logical value and the column's logical sum.

**Cross-column reclassification.** The old column loses `r+p_j`; the new
column gains `r'+p_j'=r+p_j`. Equal source/destination labels must combine
their effects on the same state entries. Treating the operation as two
different records would be incorrect; the theorem does not do so.

**Point mutation.** Updating residual and its current residual-column sum
by the same delta preserves the decoder. An absolute assignment must use
the current logical value to determine the delta, including its row tag.

**Feedback.** A descriptor change `p_j+=delta` changes a logical column
by `ι(N_hj)delta`, exactly the sum of `delta` over current row-`j` members
in that column. The update `z+=D[:,j]delta` preserves `z=Dp`, while `E`
and `s` remain unchanged. Consequently the source column of the next action
includes all previous actions and current membership edits.

Every successful operation preserves all invariants. Induction establishes
the arbitrary-history result without adding a past-operation list. It also
explains why this dynamic topology transition can be local: the changed
record and supplied labels identify the needed source information. It is
not a free reconstruction of an arbitrary unknown basis.

## 3. Empty rows, empty maps and cancellation

An empty row may acquire a nonzero tag by observing a nonempty source
column elsewhere. That is harmless provided later insertion uses
`r=v-p_j`. The theorem explicitly does so.

Deleting all initial members leaves `H=0`, hence `E=-H0`. With old tags
nonzero, the reference and exception terms must cancel in every empty
column. Dropping exceptions merely because their associated records are
gone would produce phantom sums. Retaining a sparse map of **current
deviations from the fixed reference**, including missing reference
incidences, is essential.

For a complete grid over GF(2), diagonal extra records give `E=I` and
`H=J+I`. Its full rank at even size does not force expensive queries:
each row of the exception has one current entry. Conversely a currently
empty map can have dense `E=-J`. Thus number of live keys, matrix rank and
exception support are distinct parameters. An authoritative empty-column
count could permit a different decoder to return zero directly; the
explicit evaluator's scan is not an impossibility theorem.

## 4. Fixed schema and migration costs are not hidden

The state retains `|K|` residual values, `a` tags, `b` residual summaries,
`rho` image values and the current exception coefficients, plus all exact
key, label, ownership, index, capacity and public-factor costs. Every
key-based access pays the actual key-index cost. Membership edits also pay
exception-map search, mutation and relevant allocation/deallocation.

The fixed label universes bound the possible exception addresses by `ab`,
but do not bound a particular column's exception degree by a constant.
Unbounded label creation is not covered by this theorem. Discovering,
validating or replacing a reference factorization is not free.

For reference replacement, `E'=E+H0-H0'` and `z'=D'p` are correct while
residuals, logical values and tags remain unchanged. A rank-one reference
difference can change all `ab` explicit entries. Same-space feedback basis
transport avoids new raw source information, but still has descriptor,
arithmetic and subsequent support costs. The field-only supplementation
bound for `D'p` is correctly not asserted over arbitrary rings.

## 5. Native and concurrency boundary

The construction can carry exact owned keys and non-Clone payloads without
making bulk numeric changes inspect those payloads. Stable addresses still
depend on actual storage, such as separately owned boxes; algebra alone
does not keep map entries in place. Returned payload ownership, exact drops,
duplicate/missing-key rejection and address preservation require executable
checks against the concrete implementation.

The theorem concerns successful sequential operations. It does not establish
atomicity across partial metadata updates, panic/allocator-failure staging,
borrow validity during concurrent mutation, linearizable multiwriter
feedback or durable recovery. A batch mixing membership and feedback needs
an explicit ordering/snapshot contract because feedback sees current
membership. TTL can supply a key for deletion, but expiry discovery and
non-resurrection are not consequences of the incidence identity.

## 6. Required executable discriminators

A new source-frozen witness should exercise: exact duplicate/missing keys;
multiple keys at one intersection; algebraic cancellation while records
remain live; deletion and reinsert with nonzero tags; empty rows and a fully
empty map; equal-label, same-column and cross-column reclassification;
arbitrary point assignments; current low- and high-degree exceptions;
non-Clone ownership and surviving boxed payload addresses. Its direct
control must read the same keys and implement the same operation semantics.

These checks supplement the parameterized proof. Their execution status
and any performance comparison belong to separate source/evidence receipts,
not this mathematical review.

## 7. Subsequent static implementation and measurement-path audit

The author subsequently froze the following source for read-only review.
This section adds a static audit only; no Rust command or measurement was
executed by this reviewer.

| File | SHA-256 at review |
| --- | --- |
| `dynamic/src/lib.rs` | `19a28aad6d6a46bf7b31f1df598752486bceca9f6bf5fbd6da27b569aa0addeb` |
| `dynamic/src/main.rs` | `19e1eb4db532d2acea9339c2e0a87e5ca3483dc6c659a05b866e37a4a5eea968` |
| `dynamic/README.md` | `92eff38cc358dc5125b952346e2094c2d2ed87ab16dacaaa440f04dff9530269` |

No static correctness blocker was found. Insertions check duplicate keys
before allocating or changing metadata. Missing removal/set/relabel returns
without metadata changes. Labels are precondition-checked; transactional
panic recovery is not claimed. Both relabel implementations correctly
combine old/new effects when a column or row remains the same. Point
assignment repairs the cache from the residual delta rather than applying
the new absolute value directly.

`Factored::new` materializes all baseline exceptions for an empty map;
populating the initial grid removes them. This real construction and its
set allocations occur in reported setup, rather than being assumed free.
Its `image` is always the XOR of row tags, while its per-column exception
sets encode parity deviations. The full HashMap remains authoritative for
identity/cardinality. Native tests include an empty map with nonzero tags,
fresh insertion, two distinct keys whose incidence parity cancels, same-
column and cross-column moves, duplicate rejection and exact Drop counts.
The ownership test's expected count of 99 accounts for 97 initially owned
objects, one rejected object, and one subsequently reinserted object.

The baseline uses ordinary row tags, exact logical column sums and per-row
sets of actual odd column incidences. It avoids both payload scans and
updates to unaffected columns; this is a substantive semantic peer rather
than a deliberately raw full-array control. Both variants use the same
deterministic `BuildHasherDefault<DefaultHasher>`, exact u64 key equality,
entry layout and insertion/removal trace. This controls hash placement;
it is not a production hash-flood-defense recommendation.

The literal correctness oracle stores current logical values and labels
without tags or incidence caches, scans the source column, and changes
the actual selected row values. It is independent of both fast numeric
representations. Timing uses the source-tested eager variant as its expected
state outside timing; each final key, label, value, payload ID and column
is compared. Operation returns, lookup observations and columns contribute
to the running checksum. Black boxes surround each operation and mutable
state. Compiler/binary confirmation remains a separate evidence gate.

The configured exception degree is only the initial degree. The trace
keeps at most `(rows*columns/16).clamp(32,512)` insert/remove slots and at
most 64 original-key relabel anchors. Each current relabelled anchor changes
at most its old and new intersection parity, irrespective of how often it
was moved. Thus the bound on current deviations is a real property of this
restricted workload, not an arbitrary-membership guarantee. The main driver
independently replays successful key-label changes outside timing and emits
initial, maximum and final total exception support and maximum column
degree. Initial degree must not be relabelled as steady-state degree.

At maximum initial degree, true membership parity is zero. The eager
baseline initially has no affected-column work, while the displayed
factored query scans dense exceptions. Churn can change this situation,
which is why actual degree and request counts are retained. This deliberate
negative case is necessary to the scientific interpretation.

Insertion allocation and removed-Box deallocation occur inside timed
operations. Expected state, input list and request trace remain resident;
their costs are outside candidate footprint fields. BTree node storage,
HashMap control bytes and allocator overhead are explicitly unknown.
Throughput and clock-heavy latency are separate modes. There is no source
claim of full allocation bytes, physical counters, stable tail latency,
concurrent publication, durable transactions, TTL or growing label domains.

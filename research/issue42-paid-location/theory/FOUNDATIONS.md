# Paid observations, native placement, and transportable expiry evidence

Date: 2026-11-29. Parent: #37 at
`1913b57fa0e561acf9b83e95c1f75e26e9434886`; current task: #42.

Status: hand-derived proofs plus a separate, bounded specification checker.
Sections 1–3 specify the implemented-control review target. Section 4 develops a
new **unimplemented source-envelope alternative** beyond the parent's exact
incoming-deadline transport. It is not a claim of worldwide originality, a new
concurrency protocol, or measured performance. Its algebra is elementary
conservative abstraction; its useful research content is the exact observation
boundary, the physical implementation opportunity, and a matching debt example.

## 1. Three different meanings of sharing

Fix an exact native state, one current-key operation, and its guard. A machine
implementation exposes observations through loads, computed values and branch
results. Keep three objects distinct:

1. The semantic information available after those observations.
2. The executed operations producing and using that information.
3. The physical addresses/cache lines and dependencies of those operations.

If one loaded control word already contains sufficient information for two
answers, an implementation can avoid a second **load** by retaining and decoding
that word. It still pays for decoding and any extra stores. If two different
loads hit the same cache line, it may save a line fill but has not automatically
removed either load, a dependence, or a coherence acquisition. If an abstract
record transfer moves bytes containing a deadline, the compiler may still need
additional value-dependent work to interpret that deadline. These distinctions
are inherited from Q's physical cost model, not new CPU laws.

### 1.1 The exact obstruction for ordinary lookups

Consider two legal states with identical keys, hashes, placement, values and
stored lower gate `L=3`. A query inspects record `a`, whose deadline is 9 in both
states. The only unobserved difference is `b`'s deadline: 4 in state S and 8 in
state T. At `now=5`, S has a due resident and T does not. The current-key answer
for `a` and every inspected control word are identical.

Therefore an algorithm using only those observations cannot soundly infer a
new group gate greater than 5, remove every due group member, or certify that
no group member is due. The same argument applies to a negative query that
rejects every fingerprint without reading either native deadline. That query
can correctly return "key absent"; it simply has not also computed group expiry.

This proves an information limitation for this observation set. It does not
force a separate array, a particular number of CPU instructions, or a permanent
second index. A different physical representation may expose the missing
information in a word that the lookup already needs, but must charge how it is
maintained. Arbitrary TTL is independent of arbitrary Key/Hash, so it cannot be
recovered from the key hash alone without such a representation premise.

### 1.2 The positive direct-native opportunity

A direct table whose slot contains `Record { hash, key, value, deadline }` removes
the separate `directory -> owner ID -> record` or `directory -> Box -> record`
link. Once a slot is selected, record fields are addressed by a known offset.
This is a genuine address-dependency deletion relative to those representations.
It is also an established flat-table technique, not by itself a new algorithm.
The complete cost can reverse because large records enlarge the table, increase
movement/growth bytes, and dilute compact rejection metadata. The strongest
control must therefore preserve the same hash, exact Eq, guard and TTL contract
and include negative lookups, growth, churn, destruction and large values.

A protected physical four-slot group can share the *destination computation*
between native placement and its expiry gate. The actual destination is already
known while inserting or moving a record, so a second key-to-group search is
unnecessary. Gate loads, time conversion and stores remain charged. The group's
native `Option<Record>` ownership also makes a separate slot-owner registry
unnecessary; the occupied slots are the actual payload support, not redundant
inventory.

## 2. Direct ordinary reads and equal-width positive coordinates

### 2.1 Fresh-read equivalence

The old ordinary path constructs a temporary prepared handle with no hint and
immediately resolves it. Under the same stable Key/Hash premise, replace this by:

```
hash key -> select shard -> acquire shared guard -> find exact key
         -> check native deadline -> call FnOnce -> release guard
```

The absent hint's only legal first-resolution action is the exact directory
lookup. Its stored post-resolution coordinate is unobserved when the temporary
is destroyed. Deleting those temporary fields and stores preserves the result
and lifetime contract. This is ordinary dead-state elimination, not an
algorithmic lower-bound improvement. Whether the old compiler already deletes
it is an actual-ELF question. Direct code must keep the old control in the same
executable and may sample `Instant::now()` only when a finite deadline is found,
as the original does.

### 2.2 One-word encoding and its actual domain

Let a resident Box coordinate be `(c,s)`, `0 <= c < C`, `0 <= s < 4`.
Encode `e=4c+s+1` and decode `c=(e-1)/4`, `s=(e-1)%4`.
Let `B` be the nonzero byte size of a physical cell. Here `B >= 4`.
The valid Vec allocation premise gives `C B <= isize::MAX`. Hence

```
1 <= 4c+s+1 <= 4C <= C B <= isize::MAX < usize::MAX.
```

Every intermediate product and sum is nonnegative and bounded by the final
value, so valid coordinates cannot overflow. The proof covers actual coordinates
returned by the map. It does not grant validity to arbitrary user-supplied pairs.
The encoding is injective by Euclidean division. A vacant/nonexistent lookup
uses `None` and valid `e` uses `Some(NonZeroUsize(e))`.

For an arena with nonzero-sized `Slot`, `0 <= id < len <= isize::MAX / size_of(Slot)`
gives `1 <= id+1 <= isize::MAX`. A zero-sized generic V does not invalidate this
premise: occupied/vacant state and the cached hash keep Slot nonzero-sized.
Rust guarantees `Option<NonZeroUsize>` has the size/alignment of `usize` [R1].
The complete handle also includes the shard/key references and a fixed `u64`
hash; a fat `&str` therefore changes its width. The observed 32B/40B widths are
64-bit-target facts, not formulas for every pointer-width target.

### 2.3 Why the narrow token needs no generation

Under a newly acquired guard, use the coordinate only as a positive candidate.
Validate bounds, occupancy, full hash and exact borrowed-key equality. If any
validation fails, perform the ordinary exact lookup; never cache absence. Then
check the native deadline and retain the guard through the complete callback.
A concurrently removed and reinserted equal key may legitimately return its new
value. This is a **current-key** operation, not an old-incarnation operation.

Numeric encoding does not supply borrow permission, no-reuse identity, permanent
pinning, a durable payload origin, or an atomic multi-key snapshot. If the query's
Hash/Eq identity can change while the prepared handle lives, its captured hash
is no longer valid; the inherited stable-query-key premise remains mandatory.

## 3. Closure of the minimal direct-native control

The control's state should have one unique `Option<Record<K,V>>` per resident
slot, compact fingerprints/continuation observations, exact overflow counts,
and the same chosen group gate `L_g`. Under the existing exclusive shard guard:

- All exact-key operations use full Eq even under complete hash collisions.
- Native movement is an ownership transfer. The source becomes vacant exactly
  once and the destination becomes occupied exactly once; V need not Clone or
  Unpin. Movement occurs only after callback borrows finish.
- A same-group slot permutation preserves group membership, so it preserves any
  valid gate without reading deadlines. Fingerprint/gate fragments must remain
  in their proper physical fields instead of following unrelated packed bits.
- For a group membership transition `S'_g=(S_g\D_g) union I_g`, the parent law
  `L'_g=min(L_g,min phi_g(deadline(x)) for x in I_g)` is sound. Known-empty
  destinations can start at infinity. Incoming evidence is interpreted under
  the destination anchor. Each cross-group move must be visible to this rule.
- Growth starts fresh physical groups and routes every actual resident into
  them. Its full native bytes and temporary/retained capacities are paid. A
  native container's internal unseen moves do not satisfy this premise.
- Exact sweep and native deadline authority remain unchanged. An expiry gate
  grants a skip, not native ownership or permission to free an active borrower.

Transactions keep the existing declared exact-key set, globally ordered guards,
one observation time, exactly one callback invocation, staging before mutation,
and all changes published before releasing the first guard. P's whole-View CAS
precondition is a different contract and must not be imported by accident.
Persistent payload origins remain scoped to the exact key and committed
lifecycle decision; neither slot index nor a coincident transaction epoch alone
is a substitute. Recovery may rebuild physical gates only after resolving the
logical resident set under the inherited stable-codec contract.

These invariants are a review specification, not evidence that a source file
already satisfies them. The implementation audit must bind the actual source.

## 4. New alternative: transport source envelopes without inspecting each deadline

The parent's exact incoming law reads each incoming native deadline. That is
sufficient, but **not necessary for a sound conservative gate** when stronger
source-group evidence is already available. This distinction creates a concrete
next candidate whose possible cost elimination can be measured separately.

### 4.1 Same-anchor source transport

A source group s has gate `L_s <= phi(deadline(x))` for every resident x. For any
actual moved subset `I_(s,d)` routed from s into destination d, the same bound
holds for each incoming member. Thus

```
L'_d = min(L_d, min { L_s : I_(s,d) is nonempty })                 (1)
```

is sound for retained destination members plus all arrivals. Fresh empty groups
start with `L_d=M`. An incoming record created by the user, or whose deadline
changes, still needs exact incoming encoding or another independently proved
bound; it is not covered by its old source envelope after arbitrary shortening.

**Proof.** Retained members obey old `L_d`. Every arrival belongs to a source
whose bound applies to that exact member before the ownership transfer, and its
deadline has not changed. Taking the minimum bounds every successor member.
Pure source departures impose no new constraint. Guards must prevent observers
seeing a native move without its gate transition. QED.

The discovered routing incidence `s -> d` is already an output of placement.
If all records of s are processed together, its gate need be decoded once.
Folding at each record is valid, but one fold per distinct incidence edge can
save duplicate work only if that edge set is discovered/stored at charged cost.
This is not an assumption of a free per-source destination deduplication oracle.

### 4.2 Best destination bound from a differently anchored source

Use the parent's clipped nanosecond encoding
`phi_a(t)=max(0,min(M-1,t-a))` for finite times and `phi_a(infinity)=M`.
Over this mathematical integer-time domain, define

```
T_(a,b)(l) = inf { phi_b(t) : phi_a(t) >= l }.
```

Its closed form is

```
T_(a,b)(0) = 0,
T_(a,b)(M) = M,
T_(a,b)(l) = phi_b(a+l),                  0 < l < M.              (2)
```

For interior l, `phi_a(t)>=l` is equivalent to `t>=a+l` (or infinity), and
monotonicity makes `a+l` the minimum finite witness. The extreme cases follow
because 0 imposes no constraint while M excludes every finite deadline. This
also proves (2) is the strongest scalar destination lower bound based on l
alone in this model. In an actual `Instant` implementation use checked addition;
if the finite threshold cannot be represented, falling back to 0 is sound but
is not claimed optimal. No addition or conversion is needed when anchors match.

Replace every L_s in (1) by `T_(a_s,a_d)(L_s)` for differing anchors. Repeated
conversion remains conservative; rounding/clipping may lose precision. Copying
an unconverted source integer is wrong: with `a=0`, `b=100`, `l=10` and
`deadline=10`, the source code is 10 while the destination code is 0. Copying
10 would overstate the bound and could skip that due resident.

### 4.3 Strongest componentwise bound for the disclosed observation set

Suppose the observation consists only of source lower bounds, actual routed
source/destination membership, and any retained destination bound. No source
exact-minimum witness, individual deadline, or extra correlation is known.
For an incoming-only destination in the shared-anchor code domain, (1) is the
largest universally sound scalar bound when the minimum incoming bound is an
admissible code.

Choose one incoming resident from the minimizing source, assign it that code,
and assign all other residents admissible codes at least their respective
bounds. This is an indistinguishable legal predecessor whose destination
minimum attains (1). Any larger certificate fails. Empty destination support
is the separate exact-infinity case. Richer source witness/identity information
can strengthen the optimum and must be explicitly charged.

This proof supplies an observation boundary. The result is a specialization of
standard conservative abstraction and the parent's certificate-intersection
criterion [R3], not a new universal algebra or a CPU lower bound.

### 4.4 Two exact positive families

1. `L_s=M` proves every member has no finite deadline. Copying that envelope
   remains exact under arbitrary redistribution and avoids per-resident native
   deadline interpretation. It is a stronger fact than a stale finite bound.
2. If all incoming source bounds are exact and each source's residents have its
   same encoded deadline, transport preserves the exact destination minimum.
   This includes the single-deadline cohort case; no extra false scans arise.

The general API need not restrict TTL to these families: (1) remains correct for
arbitrary unchanged deadlines. Only the no-precision-loss conclusion is
restricted. The actual compiler may already have fetched the deadline bytes as
part of a Record move; saved semantic inspections/conversions are not inferred
saved cache misses. Same-build assembly and full grow-plus-following-sweeps
measurements must decide whether the candidate removes net CPU work.

### 4.5 The necessary debt counterexample and its amended bound

Use native deadlines 9 everywhere, now 5. Group A has a previously stale gate
1; B,C,D have exact gates 9. Move a far-future member from A into B, fold A's
gate, and move that member back. B stays nonempty with only deadline 9, but its
gate remains 1. Repeat with C and D. No deadline has changed. All four groups
now fail their gates and cause false scans. The old parent charging lemma that
counts only deadline extension/deletion invalidations is insufficient here.
Repeated routed mixing can spread one stale source envelope across the table.

A valid replacement charge counts **group precision-loss events**, including a
transported arrival whose bound is lower than the native incoming value. In an
injective, unclipped encoding, after exact refresh a group cannot have a false
scan until an operation makes its bound nonexact. Assign the next false scan
to one such event since that group's last refresh; the scan resets exactness.
A single batch may damage many destination groups and must receive that many
charges. The bound counts scans; the sum of actual group occupancy and native
work for those scans remains paid. Initial stale groups require initial debt
and clipping remains outside this amortized statement.

Thus source-envelope transport can eliminate immediate per-record deadline
computation, but general superiority does not follow. A new experiment must
measure relocation plus subsequent sweeps under shared deadlines, sparse mixed
TTLs, stale-source contamination, sustained churn and large inline values. It
must retain the exact-incoming direct-native control and must not alter completed
C1–C5 records. This alternative is not silently included in #42's first control.

## 5. Compatibility with P, Q and I

P supplies the separation between native death responsibility and the lifetime
of publication interpretation. #42's guards already provide the needed scoped
borrow and transition exclusion; adding P's Roots/descriptors would introduce a
new contract and costs. A gate or numeric hint cannot close descriptor support,
including a delayed installer's capability to republish a descriptor.

Q supplies a physical observation and update-support model, and warns that a
bit encoded in layout can add more ranking/repair work than an explicit bit.
The direct-native control therefore retains explicit routing/fingerprints and
established exact Eq. It does not spend its saved owner-ID dependence on a new
permutation decoder before testing the complete path.

I's adaptive leaf criterion conditions correctness on all states left possible
by the actual observations, including future summary repair. Sections 1 and 4
apply that principle to a noninvertible min certificate. Additive cancellation
cannot remove arbitrary native identity or invert min. The useful extension is
choosing a less precise, still sound certificate whose transport is computable
from evidence placement already exposes, then charging when precision is needed.

## 6. Evidence and references

`check_foundations.py` independently enumerates the finite source-envelope
observation fibers, computes their strongest scalar bounds from concrete states,
and compares them with (1). It also checks (2), machine-width coordinate boundary
cases, and the two explicit counterexamples. Its output is
`../audit/foundations-finite.json`: 1,600 transport fibers over 57,600 concrete
states; 200 anchor/lower-bound combinations with 2,850 compatible deadline checks;
116 coordinate boundary checks. These are different scopes, not 61,766 native
engine tests. No timings or previously completed experiments are rerun.

- [R1] Rust std [`NonZeroUsize`](https://doc.rust-lang.org/std/num/type.NonZeroUsize.html)
  and [`Vec`](https://doc.rust-lang.org/std/vec/struct.Vec.html), retrieved
  2026-11-29. Live docs identify 1.100.1; exact 1.100.0 URL retrieval failed.
  The claims used are documented long-standing niche and byte-capacity
  guarantees; actual engine compilation still requires exactly Rust 1.100.0.
- [R2] Abseil, [Swiss Tables Design Notes](https://abseil.io/about/design/swisstables),
  primary design for hash partitioning, compact controls, candidate filtering
  and full equality. These components are established controls.
- [R3] Cousot and Cousot, POPL 1977,
  [Abstract interpretation](https://www.di.ens.fr/~cousot/COUSOTpapers/POPL77.shtml),
  primary author publication record for sound approximations on ordered abstract
  domains. No novelty is claimed for min as a conservative abstract domain.
- Parent proofs: `../../round5-integrated/theory/CERTIFICATE_REPAIR.md`,
  `OBSERVATION_GATES.md`, `RELOCATION_GATES.md`, and `ARENA_LOCATORS.md` at the
  fixed #37 checkpoint. Current P/Q/I source pins and reviewed scope are recorded
  separately in `../audit/PQI_REFRESH.md`.

# From exact summaries to sound observation gates

Status at C3: new hypothesis and proof, no implementation or timing yet.
This is the next response to the C2 physical failure, not a retrospective
explanation assigning hardware events that were unavailable.

## 1. What the complete API actually observes

The authoritative state D retains every exact key, native value, and deadline.
Reads test the native deadline at their single observation time. A complete
sweep of a selected shard removes every resident whose deadline is at most its
observation time and returns the exact removed count. The API does not require
the internal cell summary to expose its exact minimum between sweeps.

C1–C3 nevertheless maintain an exact minimum witness after each mutation.
That is a stronger representation obligation than this observation requires.
C2 shows the cost matters: at 65,536 keys, pair-derived sparse expiry costs
30,434ns/cycle versus 10,924ns for the same layout with a cached minimum.
These are within-build exploratory medians, not cache-miss counts.

The proposed change preserves all exact authoritative state. It replaces the
auxiliary invariant by a one-sided certificate and pays for repair at the
observation that actually needs it. This is not compression of arbitrary V,
nor a claim that a current query quotient is closed without residual state.

## 2. A monotone encoding with explicit overflow behavior

Choose one runtime Instant anchor a per region map. Let M=2^63-1, reserved
for infinity. For a finite deadline d define

```
phi_a(d) = 0                              if d <= a
           min(nanoseconds(d-a), M-1)     otherwise
phi_a(infinity) = M.
```

Finite observation times use the same finite map. This map is monotone, never
wraps, and never maps a finite deadline to M. Clipping creates false candidates,
never authorization to skip a due record. Exact Instant comparison remains
the authority whenever the gate does not reject a cell.

For each cell C retain L with

```
0 <= L <= min_{r in C} phi_a(deadline(r)),
```

where the empty minimum is M. L may be stale and smaller than the minimum.

**Gate theorem.** If phi_a(now) < L, no resident in C has expired.

Proof: a resident with deadline d<=now would satisfy
L<=phi_a(d)<=phi_a(now), contradicting the gate. The proof covers saturation,
deadlines before the anchor, empty cells, arbitrary keys and native payloads.
It requires no probabilistic assumption about hashes. QED.

## 3. Closed transitions and the paid repair boundary

Under the existing exclusive region reservation:

* Insert or replace/renew to deadline e: set L'=min(L,phi_a(e)).
* Delete: keep L unchanged.
* Renewal to a later deadline therefore needs no upward repair. A shortened
  deadline must lower the gate before publication when necessary.
* If a sweep fails the gate, inspect authoritative native deadlines, remove
  all due records, and reset L to the minimum encoding of survivors.
* A growth/recovery pass constructs fresh cells and their gates from the
  exact retained records. It does not serialize a runtime anchor or address.

Each transition preserves the inequality. Deletion only removes constraints;
replacement removes one constraint and adds one. A completed native scan
restores equality. Hence induction plus the gate theorem gives exactly the
same live map, owned removals, transaction results and swept records as an
eager exact-minimum implementation. The number of examined records is an
algorithm cost and may differ. A gate alone does not authorize native frees:
the same existing guard still excludes outstanding borrowed references.

The shard's own wake-up hint must also remain conservative. An unscanned cell
with finite L>phi_a(now) supplies a future lower bound a+L nanoseconds.
L=M proves there is no finite deadline and supplies no finite wake candidate. Failed checked
addition must fall back to immediate reconsideration, never infinity. A due
cell's actual scan can supply its native future minimum directly. Saturated
or pre-anchor values may require repeated scans; they cannot create a false
negative or wrap into a distant future epoch.

**Restricted false-scan charging lemma.** In the injective, unclipped time
domain, after an exact cell refresh, every later cell scan that finds no due
resident can be charged to a distinct intervening mutation that invalidated
the old exact minimum by removal or extension. After the scan, equality is
restored; without a further invalidating mutation, a failed gate implies a
real due record. Thus the number of such false scans is at most the number of
invalidating mutations. Several mutations before the observation can share
one repair. This is a bound on scans, not on the time of arbitrary allocation,
key discovery, region locking or destruction. Clipping is explicitly outside
this charging claim, while remaining inside the correctness theorem.

## 4. Same-line physical proposal and competent controls

The complete native record already retains full hash and exact key. Four
inline u64 words therefore need not repeat all 256 hash bits. A proposed
64-byte cell retains four Box owners and four 48-bit inline fingerprints;
the remaining four 16-bit portions store a 63-bit gate and continuation bit.
Full native hash and key are checked after a fingerprint match. All 64 bits
of metadata remain in the same physical descriptor line on the admitted
eight-byte-pointer target. No pointee deadline is needed to reject a cell.

Packing, fingerprints, conservative caches and lazy repair are established
techniques. The new-to-project question is whether this particular sound
transition family removes paid work on the complete state-engine path. It
has not established worldwide originality or a performance advantage.

The mandatory same-layout eager control uses the same 48-bit fingerprints,
anchor and packed field, but keeps the encoded minimum exact after updates.
It must receive the same direct-insert/unchanged-deadline invalidation rules.
The C3 61-bit explicit argmin, the side-array cached minimum, and Baseline
remain separate controls. Charge all mask/reconstruction operations, loss of
fingerprint bits, full-hash verification, anchor conversion, writes, false
candidate scans, allocation and exact destruction. Compare complete operations
and record every reversal; no metadata-size argument substitutes for time.

Conservative continuation flags could similarly survive deletions, but would
accumulate false-positive probe work like tombstones. That separate change is
**not** included in this experiment: overflow multiplicities and exact route
maintenance remain. Removing them without charging probe debt would confound
the expiry gate and repeat the old mistake of counting only saved metadata.

## 5. Relation to the latest I, Q and P checkpoints

I's fixed source `5ea541e1f539a662b3a74b5e3faacbdf90167472`, especially
`research/issue24-round5/theory/TRANSITIONS.md`, requires both present-output
information and the `C P_J` information needed to repair an exact future
cache. The cache-repair counterexample remains valid. This experiment changes
the cache specification to a sound certificate while retaining the native
state needed at the eventual observation. It does not contradict that theorem
or use the current minimum as a complete future-state quotient.

Q R2 `eebc84266b024631b0f0bb3d098c53e8f38a846f` distinguishes exact native
identity from physical representation and uses stable Box addresses to lift
an arbitrary-residue family. C3 already absorbs that ordering lift to remove
Key:Ord. The proposed fingerprint packing likewise preserves exact identity;
it changes candidate-discovery work and must pay for the weaker filter.

P source `eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b` and evidence checkpoint
`fe55efb4384404f890d3439da1e720752330c47c` use a support inclusion under a
protected root cut. The general useful pattern is a sound implication under
a declared transition domain, not a universal scalar epoch. Physical origin
support is clock-free; a lower expiry bound cannot replace borrower admission.
Our payload-origin plus lifecycle-residual log can rebuild gate metadata, but
still must validate complete frames and synchronize effects before visibility.

## 6. Prior-art and acceptance limits

Swiss tables explicitly combine hash fingerprints with empty/deleted/full
metadata and verify full equality after filtering. See the primary design:
https://abseil.io/about/design/swisstables . Classical timer structures and
hierarchical timing wheels already study the costs of deferred expiration;
see Varghese and Lauck, SOSP1987, DOI10.1145/37499.37504. This gate is not
claimed as a new timer wheel, a new fingerprint technique, or a new generic
cache theorem. The proposed physical combination and its exact full-engine
cost must stand on separately frozen source, adversarial tests, and measured
matched controls.

Before execution: independently check the monotone encoding/saturation proof;
add exact-boundary, renewal, empty-cell, full-collision and native ownership
tests; freeze the two controllers and their command budget. No performance
claim is accepted at this proof checkpoint.


## C4 implementation contract before measurement

H1/H2 are eager/lazy inline gates; H3/H4 are eager/lazy u64 side arrays with
identical 48-bit fingerprints and anchor conversion. H3/H4 leave the unused
inline gate at infinity and do not maintain a second copy. All gates preserve
exact overflow multiplicities and the original native guard/publication path.
Both eager and lazy modes batch gate repair across one exclusive cell sweep;
the final no-due pass supplies its exact native minimum. Skipped encoded gates
are reduced before at most one checked native wake conversion per shard.
Ordinary H0 pair/single/61-bit controls retain their C3 sweeper; cross-generation
absolute time is not used to identify an isolated improvement.

`renew-extend` is a new strictly increasing finite-deadline workload, unlike
C1–C3's randomly drawn early/late ranges. Its global counter begins above every
initial per-key offset and advances through warmup as well as measurement.
`stale-expire` is an adverse complete path: replace a value with an already-due
deadline, replace it live before cleanup, then sweep. Lazy gates may inspect a
cell where an eager gate can reject it; the exact removal count is zero.
The original actual-expiry cycle remains. All three costs and ordinary read,
miss, transaction and churn paths must remain visible in the final decision.

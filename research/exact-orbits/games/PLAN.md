# Certified finite safety kernels: frozen plan

Parent task: Issue #26; fixed parent `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
This subdirectory is independent of the earlier researchers' branches.

## Hypothesis and controls

For a fixed deterministic decoder and a finite complete physical-state family,
the greatest safety kernel can be represented by a successor for every winning
state/request and a decreasing deletion rank plus a spoiling request for every
losing state. A separate checker can validate this certificate without trusting
the kernel implementation or its procedural move generator.

Positive controls: the complete inherited K4 family; the two frozen #16 SAT
witnesses `(4,2,0)` and `(4,3,1)`; the repaired three-state example. Derive the
K4 winning invariant again by starting with **all** endpoint-injective layouts,
not by imposing the inherited empty-star-center invariant.

Negative controls: the three-state static-coverage example and the same
endpoint decoder with a zero-survivor-movement budget. Separately check the
decoder-independent last-hole collision; a negative fixed-decoder game is not
an impossibility theorem about every decoder.

## Exact model

At completed sequential operation boundaries, each occupied slot contains a
residue and an uninterpreted payload attached to an exact identity
`key = 2 * residue + home`. Survivor moves count exact identities, including
when equal residues carry different opaque payloads. A visible residue/empty
array decodes at most one selected exact-key array. No hidden control history,
mutable selector, or payload-dependent decoding is permitted.

Each key has `get`, `put`, `remove`. `put` replaces a present payload, inserts
an absent key when space exists, and returns full otherwise. `remove` returns
the removed payload or absent. Read, replacement, absent deletion and capacity
failure preserve the physical skeleton. This parametric skeleton model must be
lifted explicitly to arbitrary payloads; it is not a finite enumeration of
payload values. Intermediate writes are unobservable at this stage.

## Execution and recovery

Use exact Rust 1.100.0, Edition 2024, safe standard library only. Rust reads an
explicit finite transition graph and emits certificates. Python builds graphs
procedurally; a separately written checker reconstructs **all** permitted
endpoints by exact keyset and survivor-position comparisons.

No SAT solving or performance claim is involved. Every build/check invocation
has a 45-second command budget. Persistent evidence is compact: source, full
successor/rank certificates, source/input hashes and verification receipts.
Frozen inputs are recovered by exact Git object identities, not live branches.
Root alone commits/pushes and updates Issue #26.

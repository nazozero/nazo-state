# Complete safety certificates for exact physical representations

This is the finite verification component of Issue #26. It implements the
classical greatest safety fixed point and independently binds it to exact
physical layouts. It does not synthesize a decoder or claim a new safety-game
algorithm. Its contribution here is a complete certificate interface, explicit
semantic checking, and recovery of the inherited K4 invariant without assuming
that invariant during the first enumeration.

## Results

| Fixed model | Physical states | Winning states | Losing deletion layers | Winning state/request pairs |
|---|---:|---:|---|---:|
| All K4 endpoint layouts, one survivor move | 163 | 151 | 12 in layer 1 | 2,718 |
| Inherited K4 star-invariant family | 151 | 151 | none | 2,718 |
| All K4 endpoint layouts, zero survivor moves | 163 | 0 | 88, 66, 9 | 0 |
| Frozen SAT anchor `(m,U,d)=(4,2,0)` | 16 | 16 | none | 192 |
| Frozen SAT anchor `(4,3,1)` | 128 | 128 | none | 2,304 |
| Three-state static coverage | 3 | 0 | `B`, `C`, `A` | 0 |
| The same graph with `B -> C` | 3 | 3 | none | 3 |

Each key has `get`, `put`, and `remove`, so these counts include unchanged-state
requests: successful and unsuccessful reads, replacement, absent removal and
full-capacity failure. Earlier K4 reports counted only insertions/deletions that
change membership and therefore reported 846 requests. The counts above are
not a disagreement with that report.

The chosen deterministic strategy reaches 99 of the K4 family's 151 physical
states from empty and covers all 57 logical keysets. The two SAT strategies
reach 16/16 and 126/128 physical states respectively, covering all their logical
states. Thus neither static coverage alone nor a forced single representative
per logical set is the acceptance criterion.

The complete compact certificates, including every selected successor and all
deletion ranks/spoiling requests, are in `certificates/`. They are about 41 KB
in total. The independently reconstructed transition graph is not duplicated:
its full canonical stream is hash-bound and reproducible from the sources.

## Certificate theorem

Let `P` be a fixed finite set of observationally valid physical states. At `p`
the environment chooses a legal request `a`, then the implementation chooses
an endpoint in the **complete** admitted transition set `T(p,a)`. Define

```
W_0 = P
W_(t+1) = {p in W_t : for every a, T(p,a) intersects W_t}.
```

A certificate partitions `P` into rank-zero states `W` and positive-rank
states. For each `p in W`, it supplies one endpoint in `W` for every request.
For every positive-rank `p`, it supplies a request whose every admitted endpoint
has a strictly smaller positive rank. Empty endpoint sets satisfy that last
condition.

The first condition supplies an indefinitely usable strategy inside `W` by
induction on request histories. The second condition supplies an adversary
forcing failure within at most `rank(p)` further requests by induction on rank.
Thus `W` is exactly the greatest winning set. This proof does not trust the
algorithm that produced the certificate. The checker additionally verifies that
the supplied ranks are the earliest simultaneous deletion rounds:

```
rank(p) = min_a (1 + max_{q in T(p,a)} rank(q)),
```

where actions containing a rank-zero successor are omitted and `max(empty)=0`.
This formula is applied only to states with positive rank. Rank-zero states are
checked by their complete winning strategies.

`kernel.rs` performs simultaneous deletion; it does not mutate the current live
set while computing one round. Its worst-case explicit-graph work is
`O(|P| (|P| + requests + edges))` and its stored graph is
`O(|P| + requests + edges)`. Constructing that graph can be much more expensive
than solving it. No cost of state enumeration is hidden by the polynomial
explicit-graph bound.

## Semantic binding and independent checking

The generator and checker use different endpoint constructions:

* `build_games.py` erases or inserts the request record and explicitly tries
  zero or one physical survivor relocation through an empty position.
* `check_certificates.py` compares **every pair** of selected physical states,
  requiring the exact post-request keyset and counting positions of surviving
  exact keys. It imports neither the generator nor the Rust solver.

For `d <= 1` these conditions exactly characterize a sequential physical path.
The one moved survivor's destination cannot be occupied by an unmoved survivor.
For deletion, erase first and then move that survivor into an available hole.
For insertion, move the survivor into an old hole first, then insert into the
remaining required hole. Zero-move cases are immediate. Intermediate layouts
are unobservable in this model; concurrent and crash-visible paths require a
different transition relation.

The checker binds the **entire state universe** independently. It enumerates
K4 arrays directly from residue/position home bits, rather than importing the
generator's edge-assignment enumeration. For SAT controls it reads exact frozen
Git blobs and verifies their hashes. Each visible residue/empty array must have
one exact-key interpretation; repeated residues are retained. Thus a purported
proof cannot silently omit a hard state, add a decoder collision, or omit a
legal transition to manufacture a false loss certificate.

All accepted graph hashes must equal the independently reconstructed stream.
Six deliberately corrupted certificates are rejected: an out-of-range chosen
endpoint, a changed physical universe, a nondecreasing/incorrect loss rank, a
nonexistent spoiling request, an unbound graph hash, and an omitted request.

The static three-state control separately binds its exact transition relation.
Every logical edge has some physical realization, but the unrepaired graph has
no winning state. This tests the distinction between static surjection and
indefinitely sustainable updates.

## Exact native identity and payloads

A skeleton stores exact IDs only in the analysis representation. The physical
model stores residue plus an opaque payload, with home inferred from the
visible arrangement. No home bit is being hidden in the actual payload. Each
survivor relocation is attached to the **exact identity**, never merely to its
residue, so the two homes of one residue may carry different values.

Here is the parametric lifting argument. Assign an arbitrary payload `V_k` to
each live exact key `k`. A certified membership transition moves exactly the
record attached to each surviving `k`, erases the requested record, or inserts
the supplied new one. Therefore the endpoint decoder returns the same `V_k`
for all survivors. A read returns the decoded key's payload or absent.
Replacement changes only that key's payload and returns the old payload;
removal returns the erased payload; an insertion at capacity returns full.
These outcomes are computed independently and hash-bound in the receipt.
Induction establishes arbitrary-length sequential histories for arbitrary
opaque values. This is a mathematical argument, not a claim that the graph
kernel implements borrowed native values, `FnOnce`, TTL or durable storage.

## Initialization and recovery costs

The canonical empty array is winning in every positive layout fixture. Loading
any legal keyset by its certified insertions therefore enters the family in at
most four insertion steps and at most four survivor moves; the actual per-step
maximum is the declared `d`. The controller has no retained mutable state beyond
the current array. Its witness decoder and successor tables are fixed program
data and their finite sizes are fully present in these files.

For a saved completed-operation array already in the winning family, recovery
can scan four slots and apply its fixed decoder without moving records. Rebuild
from externally supplied exact key/value pairs uses the insertion procedure
above. No claim is made about recognizing or repairing an arbitrary partial
write, invalid array, or crash-corrupted snapshot. There is no hidden free path
from such a state into the winning family.

## What the last-hole evidence proves

The zero-move K4 game is a negative result for that specific fixed decoder. It
is not by itself an impossibility proof for arbitrary contextual decoders.

The separate inherited last-hole argument is decoder-independent under its
stated assumptions. If `2(U-1) >= m-1`, choose `m-1` distinct old exact keys that
avoid one residue `r`. A claimed full-capacity implementation must reach a
representation of that prefix. Its unique hole is the only placement for the
next record if no survivor can move or change. Two continuations insert `(r,0)`
and `(r,1)` with the same new opaque payload. The old records and payloads stay
unchanged, so the resulting complete physical states are identical, but the
required exact dictionaries differ. No fixed decoder can answer both correctly.

For `(m,U)=(4,3)`, the independent checker verifies the collision for all 24
placements of one chosen three-key prefix. The arbitrary-size conclusion comes
from the preceding proof, not that finite enumeration. Additional selectors,
noncanonical empty information, payload encoding, survivor movement or changed
capacity assumptions would change the model.

## Reproduce

From the repository root, with the frozen #16 Git objects available:

```bash
mkdir -p /tmp/nazo-issue26-games
/home/agent/.cargo/bin/rustc -Vv
/home/agent/.cargo/bin/rustc --edition=2024 -D warnings -C opt-level=2 \
  research/exact-orbits/games/kernel.rs -o /tmp/nazo-issue26-games/kernel
python3 research/exact-orbits/games/build_games.py \
  /tmp/nazo-issue26-games/kernel /tmp/nazo-issue26-games/certificates
python3 research/exact-orbits/games/check_certificates.py \
  /tmp/nazo-issue26-games/certificates
```

Use exact Rust 1.100.0. The historical `/home/agent/.cargo/bin` path is just the
recorded environment; another installation of the exact compiler is acceptable.
The Python checker uses only its standard library and must run without `-O`.
The run receipt records compiler identity and hashes; no binaries or large
derived transition tables are retained in Git.

## Inherited sources and limits

* [K4 construction, fixed #3 source](https://github.com/nazozero/nazo-state/blob/5fc11dd75f7d51daad150d85bee7c238cb87e671/research/data-layout/theory/FINITE_K4.md).
* [Exact finite model, fixed #16 source](https://github.com/nazozero/nazo-state/blob/01e9e2854fe21bc0289307db580907ab8b51921b/research/round2-math-foundations/FINITE_MODEL.md).
* [Safety interface at the parent checkpoint](https://github.com/nazozero/nazo-state/blob/e4743a0748e783bebbd7746edddb78c878ee7ef4/research/cross-track-audit/sources/DYNAMIC_REPRESENTATION_INTERFACES.md).

K4 and the SAT witnesses are inherited results; the largest kernel here is only
163 states. No unrestricted `(4,4,1)` verdict, arbitrary-universe representation,
new global priority, concurrency proof, proof-assistant formalization, or engine
performance conclusion follows from these controls.

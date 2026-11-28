# Origin certificates versus payload movement: a restricted lower bound

Research tracker: https://github.com/nazozero/nazo-state/issues/8

This note establishes a consequence of a deliberately restricted model. It does **not** claim a new theorem in the literature, impossibility for general dictionaries, or a performance bound for the production engine. The more general tradeoff with explicit state or record movement remains open in this research program; its originality must be assessed separately.

## Model

A region has `m=2g` fixed physical slots. Exact keys are `(home, q)`, where `home` is either 0 or 1 and `q` belongs to a finite residue universe `Q`, with `|Q|=U`. Both homes are valid for every residue. There is at most one record per physical slot; a record stores its unchanged residue and the caller's unchanged opaque native payload.

The following restrictions are all essential:

- **No explicit origin state (`b=0`).** No mutable directory, owner bit, auxiliary routing state, hidden counter or changing decoder parameter may retain origin information. Fixed read-only algorithm parameters are allowed.
- **No existing-payload relocation (`d=0`).** Insertion and deletion cannot move another live record, including during cleanup. Existing residues and payloads cannot be rewritten to encode information. Slot labels and the region itself stay fixed; resizing is outside this model.
- **Canonical empty slots.** Deletion replaces the entire deleted record's state with a fixed empty representation. Vacant bytes, stale values, tombstones and their history cannot carry information.
- **Opaque caller values.** A value cannot be altered or selected by the algorithm to encode origin. The proof chooses the same payload value for every key, so accidental information in user data is unavailable.
- **Exact read-only queries.** Both membership and retrieval must be exact, including unsuccessful queries; queries cannot rearrange records or modify state. Arbitrarily scanning the region and performing arbitrary computation are allowed. Thus the result does not depend on assuming a particular lookup algorithm or a probe budget.
- **Arbitrary operation sequences.** If a structure claims guaranteed capacity `c`, every sequence with at most `c` live distinct keys must succeed, including deleting all but any chosen record. This is a worst-case guarantee over keys and histories, not a uniform-random occupancy model.

A live count derived from occupancy does not help after reduction to a singleton: it is always one. An otherwise innocuous mutable field that distinguishes singleton origins would instead be auxiliary state and would violate `b=0`.

## Statement

Let `r=floor(m/2)+1` and let `P=2^m-2`. For

`U > (r-1) * P`,

no dictionary in this model can guarantee capacity `r`. Its worst-case guaranteed capacity is at most `floor(m/2)`. A static division into two halves achieves this capacity, making the capacity bound tight in this model for sufficiently large residue universes.

The displayed universe threshold is sufficient; it is **not** asserted to be the smallest possible threshold. For the even page-pair model, `r=g+1` and the condition is `U > g*(2^(2g)-2)`.

## Proof

### 1. Singleton decoding fixes disjoint allowed slot sets

Fix a residue `q` and the constant payload chosen above. Let `A_h(q)` be the set of physical slots in which a canonical singleton can correctly represent the key `(h,q)` under the fixed query decoder.

The sets `A_0(q)` and `A_1(q)` are disjoint. Otherwise the same complete physical singleton state would represent two different maps: membership for `(0,q)` must be true in one and false in the other. An exact decoder cannot produce both answers for that identical state. A guarantee even for one key requires both sets to be nonempty. Some slots may belong to neither set.

For **every reachable valid multi-record state**, a record of key `(h,q)` must already occupy a slot in `A_h(q)`. Delete all other records. The restrictions prohibit moving or modifying the survivor and erase all deleted state. The result is precisely the canonical singleton at its former slot. If that slot were outside `A_h(q)`, this required continuation would break correctness.

This step permits the multi-record query decoder to use all other records. Such contextual decoding cannot escape the argument because every deletion continuation must remain correct.

### 2. Complete partial allowed sets into binary partitions

The number of arbitrary pairs of disjoint partial sets is not `2^m`; slots can be unassigned as well. To obtain a binary bound correctly, complete each pair into a partition:

`P_1(q)=A_1(q)` and `P_0(q)=all_slots \\ A_1(q)`.

Then `A_h(q)` is a subset of `P_h(q)` for each home, and both partition sides are nonempty. There are at most `2^m-2` such labeled nontrivial partitions. Assigning the previously unused slots to side zero only enlarges the allowed sets; it cannot invalidate an impossibility derived for those enlarged sets.

### 3. Pigeonhole and distinct-slot contradiction

If `U > (r-1)P`, at least `r` distinct residues share one completed partition. Choose its smaller side, of size at most `floor(m/2)=r-1`, and call its home `h`.

Request the `r` distinct keys `(h,q_1), ... , (h,q_r)`. If guaranteed capacity `r` were achievable, after these insertions every record would have to occupy a distinct slot in its singleton-allowed set. By Step 1 all those sets lie within the same smaller partition side. That side contains at most `r-1` slots. The `r` records therefore cannot all be stored. This contradicts the guarantee.

### 4. Tight construction for the stated guaranteed capacity

Reserve `floor(m/2)` slots for home zero and the remaining slots for home one. Store an inserted key in any free slot of its home; query by scanning only those slots for its exact residue; erase a deleted slot canonically. No origin metadata or existing-record movement is needed.

Whenever total live count is at most `floor(m/2)`, neither home can have more records than its reserved capacity. Every such sequence succeeds, including arbitrary deletions and reinsertion. This proves tightness of the worst-case guaranteed capacity bound, not tightness of the sufficient universe threshold.

## Consequences and non-consequences

For `m=8`, the argument uses `r=5`, `P=254` and `U>=1017`. In a sufficiently large residue universe, a fixed pair of four-slot pages cannot guarantee more than four live keys while simultaneously having no origin state, no existing-record movement, canonical empty slots and exact read-only queries. It can still hold eight keys for favorable inputs. The result concerns guaranteed capacity over all valid sequences, not physical capacity or expected utilization.

H1's fixed-home primary page pair fits this restricted capacity limitation; the complete H1 map has an overflow table and lies outside this fixed-region model. H2/H1b deliberately store origin bits and therefore lie outside `b=0`; accepting eight records in a pair does not contradict this result. H3 relocates entries and stores directory state, so it is outside both restrictions. A tombstone, global placement seed that changes over time, side table, payload encoding, relocation on delete, or additional retained key bits also changes the model.

Public bijections make chosen residue/home examples straightforward to construct. For secret randomized hashing, the proof remains an existence statement for a fixed mapping; it does not claim an efficient attack against a secret mapping. Nothing here describes the probability of overflow for uniformly generated keys.

The result applies even if lookup scans all slots; it does not itself establish a cache-miss, latency or instructions bound. It does not address TTL, concurrency, transactions, durability, resizing, arbitrary generic keys or unconstrained dynamic dictionaries.

## Known-technique upper bound when one movement is allowed

Relax the movement restriction to at most one existing record relocation per update. A familiar two-stack/shared-array organization with swap removal gives a constructive bound; it is **not** offered as an original algorithm.

Store home-zero records in a packed prefix of length `n0` and home-one records in a packed suffix of length `n1`; the middle is empty. Keep `n0` as explicit origin state. If total live count `n` is available from the occupied-slot representation, then `n1=n-n0`. Queries scan the requested home run and compare exact residues.

Insert into the next free position at that home's boundary. This moves no existing record. To delete a home-zero entry, move the last prefix entry into the hole if needed, clear its former position, and decrement `n0`. For home one, use the suffix entry nearest the middle gap in the same way. At most one existing record moves; the surviving runs remain packed. Every home-count combination with `n0+n1<=m` is representable, including a full region and all records assigned to one home.

The explicit origin state is at most `ceil(log2(m+1))` bits per region, enough to store `n0`. This gives the conditional bound

`b_g(1) <= ceil(log2(2g+1))`.

This bit count is **not total structural memory**. It assumes occupancy and the total live count can already be obtained. If `n` is retained in an explicit counter, charge another `ceil(log2(m+1))` structural bits; if derived by scanning an occupancy bitmap, charge the bitmap and scan work instead. Also charge any alignment and capacity slack in a physical implementation. The bound counts moved native record objects, not a fixed byte cost independent of the payload type.

For full guaranteed capacity and the large-universe condition above, the current elementary bounds are `1 <= b_g(0) <= 2g` and `0 <= b_g(1) <= ceil(log2(2g+1))`: the first upper bound uses an explicit owner bit per slot; the second lower bound is only nonnegativity. This note has **not** determined either exact optimum. In particular, the no-movement proof cannot be reused to claim that `b_g(1)>0`.

## Small executable verification

Run:

```sh
python3 research/data-layout/scripts/verify_origin_movement.py
```

For `m=2,4,8`, the program exhaustively enumerates disjoint nonempty partial allowed-set pairs, checks the valid binary completion and smaller-side capacity step, constructs a pigeonhole witness at the sufficient universe threshold, checks the static-split capacity construction for every home-count combination up to the bound, and checks the two-run construction's insertions/deletions across every home-count combination up to full capacity. It emits a compact JSON summary.

This checks the finite combinatorial steps and witnesses. It is **not** an exhaustive search over all dictionary algorithms, and it is **not** a machine-checked proof of the singleton/deletion reduction. Those assumptions and the mathematical argument must be reviewed directly.

## Next research gate

For `b>0` or `d>0`, the preceding singleton sets can change with retained state or record relocation. The proof no longer applies directly. The next question is the minimum explicit origin state versus a bound on existing-payload movements under arbitrary churn, while charging every retained bit and every permitted state transition.

Before claiming any novel bound, audit permutation coding, dynamic succinct dictionaries, order maintenance and history-independent hashing. Specify whether state is per region or per record, whether empty bytes are usable, whether queries may mutate, whether movement is worst-case or amortized, and whether key selection is adversarial or random. Do not extend this restricted result without a new proof.

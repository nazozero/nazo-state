# Dynamic-directory model: separate root review

Date: 2026-11-29, Asia/Shanghai. This is an internal review by the root,
separate from the model author and the independent hand-critique author. It
is not external scientific review or approval to merge.

## Reviewed artifacts and actual execution

| Artifact | SHA-256 |
| --- | --- |
| `dynamic_directory.py` | `1a9ad6a814c75312e724527198afb821b355e0053a0afa8d3c2f946725ab534a` |
| `../results/dynamic-directory.json` | `a9e519e2b855ad3797a06efcda40adcd36d530ddb04126b3f69497b8b028846b` |

The root read all transition functions and graph-search code, reran the script
to a separate scratch output, and compared the complete JSON byte-for-byte.
The outputs matched. Reproduction command, using an output path distinct from
the retained result:

```sh
python3 research/math-physics-round2/models/dynamic_directory.py --output /tmp/dynamic-directory-rerun.json
cmp research/math-physics-round2/results/dynamic-directory.json /tmp/dynamic-directory-rerun.json
```

A separate one-off JSON audit recomputed reachable node sets, reconstructed
every physical-cursor and bounded-growth transition from plain tuples,
checked deletion decisions for all reuse consume edges, and checked the
identity, injectivity, cursor and completion conditions on all inventory
states/consume edges. This audit did not import the author's transition
functions. It agreed with the retained graphs: **13 graphs, 136 states and
170 transitions**. The primary model and its complete graph output, rather
than this one-off audit, are the preserved executable specification.

## Result-specific assessment

1. **Physical cursor plus arbitrary relocation fails.** The two-slot graph has
   seven states and twelve edges. The explicit path
   `(A@1,c=0) -> scan -> (A@1,c=1) -> move -> (A@0,c=1) -> scan ->
   (A@0,c=2) -> phase_end -> (A@0,c=0) -> move -> (A@1,c=0)` is a
   legal return to the same complete state. It performs cleaner and migrator
   work forever without changing A's identity or deadline. A separate
   four-macro-step derivation appears in `DYNAMIC_DIRECTORY_CRITIQUE.md`.
   This conclusion requires the model's bidirectional repeated relocation;
   it says nothing by itself about one monotone rehash.
2. **Capacity freeze is a real premise.** For maximum lengths 1, 2 and 3,
   the finite growth graphs are acyclic and their longest cleaner paths are
   respectively 2, 3 and 4 steps including finish. The unbounded-growth claim
   uses a different, explicit parameter induction: at `(length=k,cursor=k-1)`
   scan, then append before finish, reaching `(k+1,k)`. This is not inferred
   from three bounded graphs. Actual finite memory or a global capacity cap
   can stop growth; the example refutes a bound based only on initial length
   when growth is unrestricted, not the finiteness of a real machine.
   The author's hand proof also gives append-then-scan, which is legal and
   never enables finish between those two steps. Review corrected the author's
   initial wording that the JSON used that same order: its actual samples are
   scan-then-append. Both reach the next parameter state; neither sequence was
   silently substituted for the other or changed in the saved model output.
3. **Stale TTL hints are not automatically stale deletion authority.** A
   slot-only action without rechecking can remove a new future record.
   Rechecking the current deadline under the assumed atomic leaf action
   prevents this. Removing a replacement which is itself due is valid for
   `expire-current-due`, but fails a separate exact-incarnation deletion
   request. The six cases deliberately keep these two properties distinct;
   they do not claim a generation counter is necessary for all TTL indexes.
4. **Fixed logical inventory is a conditional positive control.** Inventory
   `(A1,B1)` has two unique tokens. A writer may cancel A1 and publish A2;
   migration may swap physical positions. An atomic resolve/check/delete
   operation consumes exactly one token and never deletes A2. The ghost
   outstanding mask tracks the initial stable incarnations, cancelling A1's
   obligation only when it is deleted or processed. All terminal states have
   no such outstanding obligation. A later due A2 may remain, as allowed by
   the stated contract. Both cases have 13 states and 26 edges.

## General proof and its missing implementation obligations

For a complete, duplicate-free fixed inventory I, the natural number
`|I|-cursor` decreases at every cleaner consumption and is unchanged by all
other actors. A stable initial due incarnation remains present with its
identity until its token is consumed; the ideal atomic lookup finds it and
the same action removes it. A writer-deleted old incarnation no longer has
that stability obligation, and a distinct replacement does not inherit it.
This gives at most |I| consumptions under continued cleaner steps.

The result assumes I was already captured completely and its atomic resolution
primitive actually completes. It does not implement either assumption. There
is no model of mapping-lock acquisition, a borrow held during migration,
forwarding chains, lost migration notifications, finite-generation wraparound,
directory retirement or durable restart. These are explicitly exposed in the
separate critique. A finite number of ideal consumptions is not an O(1)
uncoordinated lookup, wait-free implementation or bounded wall-clock latency.

The graph reductions stop after the target has been removed or the phase has
completed. They preserve the checked property, but omit later unrelated
activity; the saved graph is complete for this reduced state machine only.

## Prior-art assessment and decision

The root separately opened Dijkstra et al.'s original
[EWD630](https://www.cs.utexas.edu/~EWD/transcriptions/EWD06xx/EWD630.html),
especially section 4. Its changing-edge example hides a continuously reachable
object from one-location-at-a-time observation; the subsequent cooperation
uses a monotone colour discipline and a finite-phase ranking function. It is
a direct precedent for the general observation failure and cooperative remedy,
although its reachability problem is not TTL deletion. We do not claim the
phenomenon, a fixed inventory, or a monotone cursor as new research inventions.

**Decision:** accept the saved negative/positive models as restricted evidence.
No Rust directory implementation or performance run is justified merely by
these results. Any successor candidate must make membership capture, identity
resolution, protected access and retirement concrete and show an advantage
over the known alternatives under the same contract.

# Typed-cell updates with a maintained witness index

Issue [#28](https://github.com/nazozero/nazo-state/issues/28). This supplement
connects `identity.md`, `discovery.md`, and `prototype/src/lib.rs`. It proves
sequential completed-state behavior for the stated layout. The residual
matching ingredients are classical; no worldwide originality or complete
engine performance claim is made.

## 1. Exact state and operations

Fix `q` classes. Block `i` has one cell per class, occupancy mask `S_i`, and
exact capacity `c_i`, with `|S_i|<=c_i<=q`. Every occupied cell owns one
`Box<Record<K,V>>`, containing the full unique key, its native payload, and
its class. A token may occupy any block's cell of its class. Lookup compares
full keys. No hash, class count, or mask substitutes for exact identity.

The current prototype supports `1<=q<=10` using machine-word masks. Its
mathematical statements are for arbitrary fixed finite `q`; extending the
mask representation must charge bit operations and directory growth.

The operations expose a logical key/value map and capacity parameters, not
a promised physical home for each key:

| Operation | Exact requested change | Worst successful old-token relocations | Data/capacity blocks touched |
|---|---|---:|---:|
| `insert(record,None)` | Add the fresh exact record if feasible | `q-1` | `q` |
| `insert(record,Some(j))` | Increase `c_j` by one and add the record, placed anywhere | `q-1` | `q` |
| `shrink(j)`, already has slack | Decrease `c_j` by one | `0` | `1` |
| `shrink(j)`, initially full | Decrease `c_j` by one, preserve every token | `q` | `q+1` |
| `remove(key)` | Return exactly that owned record | `0` surviving tokens | `1` |
| `change_kind(key,t)` | Change that record's class; preserve its full key and native value | `q` | `q` |

These are upper bounds, not costs assigned to every call. An unchanged class
returns after lookup with zero updates. A rejected request leaves the layout
unchanged. Removal/drop and fresh allocation are not old-token relocations.
The movement metric counts endpoint block changes, not register copies of
an owning handle or every machine-word write.

Fresh-key checks, valid class indices, an existing named key, and a grow or
shrink capacity inside `0..q` are separate API admission conditions. The graph
admission proof below starts after those conditions have been satisfied.

## 2. Residual search and a complete admission test

At type `a`, a terminal block has an empty `a` cell and spare capacity.
An exchange edge `a->b` has a witness block with empty `a` and occupied
`b`. Assigning a carried type-`a` record there can displace its exact type-`b`
record for the next step. Breadth-first search uses type nodes and stores
one predecessor type and witness block for each reached node.

The search checks terminals before expanding a node. It may restrict exchange
witnesses to **full blocks**: a nonfull witness with empty `a` is already a
terminal at `a`, so continuing through it is strictly dominated. This rule
is valid for all current API calls because the search is run on a feasible
staged layout with the selected anchor treated separately below.

For a grow request, block `j` is excluded from ordinary edges and bucket
terminals. Its old mask and newly increased capacity give a virtual vacancy.
For retagging, the named record is removed only in the planning model; the
anchor's staged mask is `S_j` without its old class, giving a virtual vacancy.
In both cases `terminal()` checks this virtual anchor **before** ordinary
terminal buckets. The other buckets still represent the unchanged old
layout. No record is removed or capacity changed until the plan exists.

For shrinking a full block `j`, all occupied classes in `S_j` are BFS roots.
The chosen root identifies which exact old record leaves `j`. The source
block is excluded from all ordinary witnesses and terminals. An already
nonfull block needs no search: decreasing capacity by one remains feasible.

### Why failure is an admission certificate

Let `R` be the reached classes if the insertion search finds no terminal.
Any ordinary block that lacks a class in `R` must be full, or it would be a
terminal. It cannot contain a class outside `R`, or an exchange edge would
reach that class. Such a block already fills its entire capacity with `R`
tokens and cannot increase their count. A block containing all `R` classes
cannot increase their count either, because there is only one cell per class.
Thus no block can absorb the required increase of one `R` token.

For a grow/retag virtual anchor, failure means its staged mask contains all
of `R`, so even that anchor cannot absorb an additional `R` token. This
establishes completeness for insertion in the staged state. Retagging is
exactly such an insertion after removing the named token in that state.

For full-block shrink, `R` contains every old class of `j`. After its capacity
decreases, `j` must lose at least one `R` token. No other block can gain an
`R` token by the same argument, contradicting unchanged global class totals.
Therefore a legal smaller-capacity endpoint exists if and only if the search
finds a path. This is an ordinary residual/Hall obstruction specialized to
this fixed-class exact layout.

## 3. Witness distinctness, movement, and optimality

A shortest type path has no repeated type. If one block witnessed two edges,
it lacks the earlier incoming type and contains the later outgoing type in
the original state, so it also witnesses an edge directly connecting them.
That shortcut would give a shorter path. The terminal cannot be an earlier
exchange witness: it has spare capacity, whereas every nonterminal witness
may be taken full. Consequently the chosen path uses distinct blocks. It
can be executed with one carried owning pointer and no clone of `K` or `V`.

For a path with `ell` exchange edges, insertion relocates exactly `ell`
old tokens and changes `ell+1` path blocks. To see minimum movement, compare
any feasible endpoint with the old occupancy. In each block, pair gained
classes with lost classes; each such pair is a residual exchange. Unpaired
gains can occur only at an old vacancy and give terminals. Conservation with
one added class yields a residual path from the inserted class to a terminal.
Each exchange consumes a different lost old class cell, so its length is at
most the number of old tokens relocated by that endpoint. Nonfull exchanges
can terminate earlier. BFS is no longer than this path, and the carried-token
construction attains its length. This proves minimum **unweighted** old-token
relocation for insertion and grow-and-insert from every feasible old state.

For a full shrink, the analogous occupancy-difference flow has a departure
from `j` and an arrival at an old vacancy elsewhere. It gives a residual
path from some class in `S_j`, charging one departure for the source record
and one for each exchange. An edge witnessed by `j` can only lead to an
already-root class and is unnecessary. Thus multi-source BFS attains the
minimum number `ell+1` of old relocations. This argument can equivalently be
written on the bipartite type/block residual network; it does not assume a
known final permutation or a free source choice oracle.

Retagging needs an extra exact-identity argument. If the new class is already
empty at the named record's block, the virtual-anchor check implements the
retag in place, with zero endpoint relocations. Otherwise every base-insertion
path returned by the algorithm places the named record outside its old block.
A candidate optimal retag endpoint might instead keep the named record there
and move the old blocker of its new class. Swap those two same-class records'
endpoint placements: the blocker returns to its old block and the named
record takes the blocker's new endpoint. The total number of relocated old
records is unchanged. Therefore some unweighted optimum has the named record
leave, and minimizing the other relocations by the insertion BFS attains the
retag optimum. This swap need not preserve unequal identity weights; weighted
retag optimality is not claimed.

### Why grow and retag still use at most q blocks

For ordinary insertion a simple path contains at most `q` types and hence
at most `q` path blocks. Full shrink adds the separate source anchor, giving
at most `q+1` blocks and `q` old relocations.

For grow or retag, write `S*` for the virtual anchor's staged mask. It has
at most `q-1` occupied classes. Every path node expanded before termination
must lie in `S*`; otherwise the virtual anchor would have terminated the
search at that earlier node. If the terminal is the virtual anchor, the
path has at most `|S*|+1<=q` blocks and includes the anchor. If the terminal
is elsewhere, its type must also lie in `S*`, because virtual-anchor priority
would otherwise select the anchor. There are then at most `|S*|` path blocks
plus one anchor, again at most `q`. This priority rule is part of the bound.

For shrink the extra block is sometimes necessary. With two classes use
`j={A}, c_j=1`, `i={B}, c_i=1`, and `k={A}, c_k=2`. Shrinking `j` to zero
requires `A_j` to move to `i` and `B_i` to move to `k`: two old relocations
and three changed blocks. It would be incorrect to extend the grow bound
of `q` changed blocks to this operation.

## 4. Actual witness index and complete cost ledger

The index has `2^(q+1)` bucket heads. Bucket `2*mask+vacancy` contains exactly
the blocks with that occupancy and fullness status. Each block has one
membership represented by two `usize` links. The prototype computes its
bucket ID from its stored mask and exact capacity; it does not store an
additional bucket-ID field. Exact capacity remains necessary for future
updates even though current predicates use only a vacancy bit.

An edge query scans masks lacking its incoming and containing its outgoing
class, taking a witness from the full bucket. A terminal query scans vacancy
buckets lacking the requested class. When one anchor is excluded, inspecting
the first two IDs of a bucket suffices: if its head is the excluded ID, its
successor is the only additional candidate needed. No global block scan is
hidden inside that operation.

| Work/storage | Actual scope |
|---|---|
| Move discovery | `O(q^2 2^q)` mask/bucket work; independent of `N` at fixed `q` |
| BFS/path scratch | `O(q)` entries for visited flags, parents, queue, path and touched IDs; pairwise distinctness assertions add `O(q^2)` checks |
| Updating h data blocks | `h` removals and `h` insertions in bucket lists, plus their mask/capacity changes and actual token transfers |
| Index element buffers | `heads.capacity()*size_of::<usize>() + links.capacity()*size_of::<Link>()`, exactly what `index_bytes()` reports |
| Additional physical storage | Vec headers and spare capacity, block metadata, `Nq` optional owning-pointer cells, cell allocations, record allocations, complete keys/payloads, allocator overhead |
| Full-key lookup/absence check | Up to `Nq` cell probes and one full-key equality per occupied cell; equality's own byte/work cost is additional |
| Empty construction | Initialize directory and `Nq` cells: `O(2^q+Nq)` structural work plus allocations |
| `place_initial` | Each call checks uniqueness by a full lookup; repeated calls can have quadratic total construction cost |
| Append | Initialize q cells and one index membership; Vec growth can additionally move `O(N)` metadata |

The instrumentation distinguishes `mask_tests`, `bucket_reads`, nonempty
`candidate_reads`, `key_slot_probes`, `key_comparisons`, old-record moves,
data/capacity blocks touched, and index relink operations. These counters are
not CPU cycles or all memory accesses. In particular, `index_relinks=2h`
counts list operations, not word writes. Splicing a list also writes neighbor
links, possibly associated with block IDs outside the data path, and shared
bucket heads. Bounded data support is not a proof of a fully isolated physical
metadata footprint.

`append_empty` may relocate the `Vec<Block>` and `Vec<Link>` buffers. IDs and
stored links are indices, so this does not invalidate them; the separately
allocated cells and records retain their addresses. It still costs metadata
copying and allocation, outside the fixed-N update bounds. `Box` ownership
preserves live native record/payload addresses; it does not make allocation,
pointer chasing, object destruction, or retained lifetimes free.

The carried-record execution temporarily keeps an object outside the block
array and updates several list entries. Only completed operation boundaries
are proved here. Borrow behavior across concurrent mutation, multiwriter
publication, panic staging, exact TTL, and durable synchronization require
their own construction. The current prototype's safe Rust borrowing prevents
simultaneous ordinary `&V` and `&mut Layout` use; it is not a concurrent-reader
or persistence protocol.

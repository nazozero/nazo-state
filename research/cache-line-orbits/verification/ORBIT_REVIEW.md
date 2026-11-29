# Independent integration and metric-proof review

Reviewer role: the orbit-family subtask, distinct from the global map author
and the metric-move proof author. This is same-team reconstruction/review,
not external peer review or a proof-assistant result.

## Reviewed evidence

- Frozen Issue #26 family at
  `9ab062fb5cf074a67ec35a49772ce7c636f48e9d`, including its rank lift, ordered
  product, native prototype, orbit structure and root review.
- Generic owning fixture `prototype/src/lib.rs`, including the explicit-63
  strong control and the full-circle termination correction preserved in
  checkpoint `01fcd51`.
- `theory/METRIC_MOVES.md`, SHA-256
  `e999beafdda40423cbb78200d0d572d3b2cebb55b60520d3d259b5bb70296aea`.
- Local cell's compact/query-local source and independent finite acceptance,
  bound to its actual source/table hashes in `orbit_verification.json`.

## 1. Material correctness finding: all continuation flags can be positive

An exact zero crossing count is a sufficient miss-stop certificate. A zero
count somewhere in the ring is not guaranteed by a load factor below one.
The initial unbounded probe loops therefore admitted nontermination.

Take two four-slot cells. Let the routing hash be the integer itself and let
home be `(hash>>1)&1`. Execute:

1. Insert keys `0,4,8,12,16`: four fill cell zero and key 16 crosses into cell
   one, so crossing counts are `(1,0)`.
2. Delete keys `0,4,8`: cell zero has one record and cell one one record.
3. Insert `2,6,10,14`: three fill cell one; the fourth crosses into cell zero.

There are six records out of eight slots, but the exact crossing counts are
now `(1,1)`. A missing key cannot encounter a zero continuation certificate.
This applies to both embedded-flag and external-counter representations.

The author added `index == start` termination after advancing a probe to
`hash_slot` and `get_hashed`, and the same correction to the exact-word map.
The fixed loops inspect at most the cell count. The named two-cell regression
checks missing gets/removes and the subsequent insertion for all relevant
representations. The first executed timing artifacts retain their original
source binding; the correction is not retroactively claimed to have run there.

Placement still has a separate termination argument: reserve maintains fewer
than four directory fibres per cell on average, so some slot is free. A
full-circle scan is nevertheless required for negative lookup after arbitrary
delete/reinsert history. This is a counterexample to the zero-certificate
existence assumption, not to the exact counter definition.

## 2. Exact identity, explicit-63 fibres and address stability

The explicit-63 control intentionally groups all keys with equal `hash>>1`
into a native linked fibre. It compares full keys for lookup, replacement and
removal; different low hash bits do not become equal keys. The selected home
function depends only on the retained residue, so rebuilding with `q<<1`
preserves the routing obligation without recovering a discarded low bit.

Deleting a fibre head with successors replaces only the owning Box at that
descriptor; the successor's pointee does not move. Deleting an interior node
changes the preceding link. Neither action changes the fibre's crossing
obligation. Deleting the sole remaining node removes the descriptor, decrements
the counters on precisely the home-to-destination path, and reduces the fibre
count. Rebuild moves Boxes and retains all surviving native addresses.

The all-hash-collision test, the paired-low-bit test, native destruction counts,
and growth/shrink tests are relevant controls. The default Rust hashing/borrow
contract remains required: equivalent borrowed keys must hash equally. Lazy
TTL gives an exact visibility check at the matching native value; it does not
constitute a proactive expiration scheduler. The fixture declares `len` as
resident records, including expired ones.

The strong control is mandatory because the generic query path already uses
full-key equality after a residue match. Omitting an otherwise-unused hash bit
is therefore correct without the physical orbit. This rejected causal claim
is preserved in `ORBIT_HARDWARE.md`, alongside the distinct exact-u64 role
where the omitted bit really is part of the only stored key identity.

## 3. Independent reconstruction of metric Theorem 2

Theorem 2 is accepted under its stated fixed typed-cell and equal-weight
premises. Its proof needs all of these restrictions:

- One record per class in each block, class-homogeneous placement, and a
  previously saturated configuration.
- Only the anchor gains one unit of capacity; one fresh class is inserted
  without a required first placement at the anchor.
- All classes use the same nonnegative region metric and equal handle size.
- Physical line-set charges are monotone, and the slot lift is either fixed
  class-specific fields or separately established. Region distance is not
  silently treated as byte-address distance.

Applying Theorem 1 class by class leaves transfers from an originally present
class to a block originally lacking it. Conservation extracts a simple block
path from the fresh record's receiver to the anchor. Every internal block on
that path receives an originally absent class and exports an originally present
one; discarding every other transfer keeps those other identities unchanged.
Capacity and per-class occupancy are therefore preserved.

When the carried class repeats, redirect its earlier exact handle to the later
same-class destination. Intermediate blocks retain their original handles.
The new source and destination are fields already used by the original path,
so monotone line activation does not increase. The common metric's triangle
inequality bounds the shortcut by the removed path, even though its intermediate
edges carry other classes. For a repeated fresh class, place the fresh record
at the later destination and remove the prefix. This relies on the explicitly
stated unpinned/uncharged fresh placement premise.

The resulting path has distinct carried classes: at most q receiving blocks
and q-1 old handles. Starting from an optimum and never increasing cost proves
existence of an optimum in that bounded family. It does **not** prove that the
optimum can be found cheaply. The separate nearest-anchor-prefix counterexample
correctly defeats that particular finder; it is not a lower bound against every
geometric index. Unequal native byte weights invalidate the cross-class shortcut
argument, as the parameterized weighted-line counterexample demonstrates.

No correctness issue was found in this scoped proof. Its arbitrary positive
line costs are a mathematical model, not calibrated real CPU latencies.

## 4. Measurement interpretation required by this review

Local descriptor moves, embedded-flag writes, side-counter updates, native
allocations and reconstruction on growth must remain separately charged.
`refresh_flag` can touch descriptor lines along a probe path even if the
local family changes only one line. A low local transfer count is not a bound
on all physical writes by the whole map.

The old 23,328-byte table, compact 1,720-byte table and 512-byte query planes
are concrete representations of the same exact family, not independent claims
of a new global data structure. The new compact mutation/iteration APIs ensure
that the optimized exact-word variants actually use the smaller decoder for
the full lifecycle. The public executor still clears inactive residue words
so old/new APIs can be mixed safely. Further omission of those stores needs an
explicit per-representation contract, not an unreported local shortcut.

The query-local fast path requires all live residues to be distinct. Merely
knowing that the target residue has one match is insufficient; the minimal
three-record counterexample in the theory and checker supplies the missing
obligation. The compact decoder and bit planes correctly ignore inactive
residue bytes, including their arbitrary empty-word comparison outcomes.

Correctness acceptance does not establish a timing winner. The original
variable-length-key objective, dynamic latency tails, fragmentation under
long histories, isolation at multiple cores and complete durability remain
separate evidence requirements for a general engine claim.

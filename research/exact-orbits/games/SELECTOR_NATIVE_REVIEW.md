# Independent review of the selector-cell native prototype

Reviewed `../s4/selector_region.rs` after the mathematical certificate had
already passed the independent full-physical checker. No broad native request
matrix was repeated. The remaining concrete risk was whether the generated
runtime bitset and procedural update implementation realized that certificate.

## Constant binding

I independently parsed the twenty Rust `WINNING` words, initialized twenty zero
words, and for every rank-null physical state in the complete candidate set the
bit at

```
selector*625 + sum((4 if empty else residue)*5^slot).
```

All twenty words match, exactly 782 bits are set, and the 30 unused high bits
are zero. The Rust home-zero masks also exactly match the certificate. Source
and certificate hashes are in `selector-native-binding.json`. Thus an accidental
wrong bitset, a stale decoder table, or invalid extra visible state is excluded
by direct content comparison, not by trusting the generated comment.

## Endpoint generation and native application

`plan_insert` enumerates every direct insertion plus every one-survivor move
to an old empty slot followed by insertion into a remaining hole.
`plan_remove` first removes the requested exact key, then enumerates no movement
and every one-survivor move into a resulting hole. These are complete for the
model's d=1 budget. Both possible endpoint selectors are tested.

Crucially, `admitted` checks every planned key's exact home compatibility before
looking up the visible winning bit. A bare membership hit could reinterpret an
opaque surviving payload when the selector flips; this explicit compatibility
test prevents that error. Candidate arrays retain exact identities in temporary
planning data only. Persistent records contain residue and V, without home.

The chosen plan changes at most one survivor position. `move_survivor` therefore
needs only its first changed surviving key; the destination is an actual vacant
cell by the procedural generator. For insertion it moves first and inserts the
new record afterward. For deletion the actual value is taken first, opening
the same hole used in planning. The selector is updated at the end. No query or
decoder runs midway through those transient layouts, and mutation is exclusive.

`get` checks only the two allowed positions of the queried exact key, comparing
residues and returning `&V`. Opposite homes have disjoint allowed positions.
`put` on a present key uses `mem::replace` and returns the old V; full insertion
failure returns the supplied V. `remove` returns the actually erased V and
leaves unrelated values associated with their exact identities. No layout
decision reads V or requires Clone/Copy. There is no core heap allocation.

## Costs and review correction

For insertion, with n old records and h=4-n holes, the enumeration bound is
`h+n*h*h`. At n=0,1,2,3 this is `4,12,10,4`, so the tight enumeration maximum is
12 array candidates or **24 selector attempts**. An earlier review's 18/36
figures were loose upper bounds incorrectly called the maximum; they have been
corrected. Deletion requires at most 5 arrays or 10 selector attempts. The
reported observed maxima 19 and 8 are within these bounds.

The implementation actually stores a Rust bool, one byte; the mathematical
selector information is one bit. The 160-byte membership table is shared
immutable program data. `Region<u64>`'s reported 104 bytes include occupancy
representation and padding. None of those bytes should be silently excluded
from an engineering memory comparison.

The validation payload uses Box plus a drop counter. Preserving its heap
allocation address checks that moving the native payload does not clone or
reallocate that allocation. It does **not** mean the V object or record's slot
address stays stable; one survivor's enclosing record may move. The existing
drop accounting and request matrix are useful evidence for this prototype,
while concurrent borrow stability, torn-image recovery and durable publication
remain outside the mathematical model.

No correctness defect was found in the current native implementation after
the constant binding. This review accepts the finite cell implementation; it
does not extend the result to arbitrary residue alphabets or engine throughput.

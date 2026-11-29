# Dynamic keys and current intersection exceptions

Date: 2026-11-29, Asia/Shanghai. #24 continuation after the first round-five
measurement campaign. Status: proof draft submitted for independent review;
all executable claims require the separate source and evidence checkpoint.

The fixed-grid construction extends to arbitrary current keys and arbitrary
membership edits in fixed row/column label universes. Its cost is controlled
by the current intersection exceptions. It does not promise cheap arbitrary
label-universe changes or uniformly bounded exception degree.

## 1. State, arithmetic and the authoritative key index

Fix finite row labels j in [a] and column labels h in [b]. Let K be the
current finite set of exact keys. Each live key k owns a numeric value x_k,
row j(k), column h(k), and an optional unrelated native payload. Distinct
keys may occupy the same row/column intersection. Keys can be inserted,
deleted and reclassified. The actual key index, with exact equality, is the
authority for membership, cardinality and payload ownership.

Work over a specified unital commutative ring R. The construction needs only
addition, subtraction and multiplication, not division. Thus the identities
apply over fields, integer arithmetic when defined, or a declared wrapping
integer ring. Field-rank minimality claims from the other documents apply
only over a field. A machine implementation must declare its arithmetic;
XOR/AND u64 means 64 independent GF(2) lanes, not integer summation.

Let N_hj be the **integer** number of live keys in column h and row j, and
let H_hj=ι(N_hj), where ι maps integers into R. Choose a fixed reference
intersection matrix H0 with a supplied factorization

    H0=A D,        A in R^(b by rho), D in R^(rho by a).

The factorization need not be minimal. It is part of the charged schema.
Keep the current exception matrix

    E=H-H0,

with only its nonzero R-valued entries stored, plus

    x_k=r_k+p_(j(k)),
    s_h=sum_(k:h(k)=h) r_k,
    z=Dp.                                                 (1)

The field/ring value E_hj is not an integer cardinality. It may be zero
even when N_hj differs from a reference count by a nonzero multiple of the
characteristic. Removing that zero **algebraic** exception is correct for
numeric sums; it does not erase keys or authorize treating the intersection
as empty. Exact key membership remains separately represented.

**Lemma 1 (column identity).** For every current key set and values,

    column(h)=sum_(k:h(k)=h)x_k
             =s_h+A_h z+sum_(j:E_hj!=0) E_hj p_j.           (2)

**Proof.** Each row offset p_j occurs exactly N_hj times in the column sum.
Therefore its contribution is H_hj p_j. Substitute H=H0+E, H0=AD and
z=Dp. This remains valid when several keys have equal labels or E cancels
in R. No order of previous membership edits occurs in the identity.

## 2. Exact lifecycle and value operations

The following formulas use the current old state. Each successful operation
updates the key index and its mathematical state together. Error paths for
duplicate insertion or absent keys leave them unchanged.

**Insert a new key with specified value v and labels (j,h).** Set

    r=v-p_j,
    s_h+=r,
    E_hj+=1_R,                                            (3)

and insert the record. Remove the E entry if its new R-value is zero.
p and z are unchanged. The new key therefore starts with exactly v; old
bulk operations are not applied retroactively to a newly inserted record.

**Delete a live key.** Read its residual r and labels (j,h), then

    s_h-=r,
    E_hj-=1_R,                                            (4)

and remove the record. Payload ownership follows ordinary exact map removal:
return or destroy that one owned object, without cloning unrelated payloads.
If the API returns the logical numeric value, it is r+p_j. No such return
is required merely to remove the record and repair the residual summaries.

**Change membership while preserving the logical value.** For a key moving
from (j,h) to (j',h'), set

    r'=r+p_j-p_j',
    s_h-=r,        s_h'+=r',
    E_hj-=1_R,     E_h'j'+=1_R,                            (5)

then replace its labels and residual. Equal source/destination indices are
combined, rather than interpreted as distinct logical records. Moving
within one column gives a residual-sum change p_j-p_j' which cancels the
intersection contribution change -p_j+p_j'; that column's logical sum is
unchanged. Moving between columns removes/adds exactly the preserved value.

**Point increment or assignment.** Incrementing a live value by delta
changes its residual by delta and its current s_h by delta, with no E,p,z
change. Assignment v first obtains the current value r+p_j and uses
delta=v-r-p_j. Its key identity and labels are unchanged.

**State-dependent row feedback.** The compact operation feed(j,h,alpha)
adds alpha times the pre-operation column(h) to every currently live key
in row j. Compute the one delta from (2), then

    p_j+=delta,        z+=D_:j delta.                      (6)

No record, residual, s entry or E entry changes. A row with no live keys may
still change its tag; subsequent inserts compensate that tag in (3).

**Theorem 1 (dynamic closure without a history list).** Formulas (3)-(6),
the point rules, and exact key-index changes preserve (1)-(2) after every
finite successful operation sequence. Numeric data may be completely dense
and arbitrary. The stored exception matrix is exactly the current H-H0.

**Proof.** Insertion changes actual H by one incidence entry and adds the
same residual to its column summary; its logical value decodes to v.
Deletion reverses those effects. Reclassification conserves r+p_j and
moves exactly one incidence entry, giving (5). Point mutation preserves
labels and adds its delta to precisely one residual sum. Feedback adds its
delta once to every current member of row j by its tag, while (6) preserves
z=Dp. Every operation restores all invariants, so induction proves the
claim for arbitrary histories. Zero exception deletion removes a zero term,
not a record or a past-event certificate.

Membership edits change U and C at the operated record, but their required
new information is already supplied by the input or that record's lookup.
Reclassification compensates the corresponding U change in that one residual
and repairs the corresponding C change in its old/new summaries. This is a
local simultaneous representation transition, not an uncharged global
reconstruction of a newly selected basis.

In characteristic two, insertion and deletion both toggle the same incidence
coefficient, and two changes can cancel. In a general ring they are +1_R
and -1_R. Reusing a parity toggle for ordinary integer multiplicities is
incorrect. The ring choice must be visible in the executable contract.

## 3. The complete support and storage accounting

Let e_h be the number of nonzero E entries in observed column h, and
e=sum_h e_h. Let T_key denote the actual exact-key index operation cost,
and T_exc the selected current-exception-map update cost. Neither is a new
algorithmic primitive: a balanced map costs logarithmic work; hash access
requires its ordinary hash/equality/collision and allocation accounting.

| Operation | Extra numeric work after key/descriptor parsing |
| --- | --- |
| Raw point read | one residual and one tag |
| Native point increment/set | one residual and one s value, plus set's old-value read |
| Insert/delete | constant tags/residual/s work and one exception update |
| Reclassify | at most two tag reads, one residual change, two s changes and two exception updates |
| Column h | support(A_h)+e_h control/feedback terms and one s read |
| Feed(j,h,alpha) | column(h) work, one tag change and support(D_:j) feedback changes |

Every key-based operation, including reads and point increments/assignments,
adds T_key. Insertion/deletion/reclassification also add one or two T_exc
costs, including actual allocation, deallocation and membership-index work.
The value-storage bound is |K|+a+b+rho+e ring values, in addition to exact
keys, labels, payloads, exception addresses, container capacity and static
A,D descriptors. For GF(2) incidence exceptions, a set of current odd
exceptions need not store a separate coefficient value, but its addresses
and set metadata still count.

A long history can keep e bounded when edits cancel. An adversarial history
can produce e_h=a, causing the displayed explicit-exception evaluator to
traverse a full control row. This is not a lower bound for every decoder:
an exact empty-column count or a compressed exception row can permit a
shortcut. The cost is tied to current state and the chosen representation,
not unbounded past events; that does not guarantee a small current state.

For a complete initial grid with one key per (j,h), H0=J. Over GF(2), adding
one extra key to each diagonal produces E=I and full-rank H=J+I at even
size. Every column query still needs just z=sum p and one p_h exception.
Deleting each extra key removes that exception. Arbitrary membership is
therefore compatible with full-rank, constant-support examples, although
arbitrary exception degree is not controlled by this example.

Deleting every initial grid member yields H=0 and E=-H0, often a dense
exception matrix. Column sums must be zero even when old tags are nonzero:
the H0 and E contributions cancel. Keeping H0 while incorrectly dropping
exceptions for absent members is a concrete stale-membership bug. A later
insert must again start at its explicitly supplied value.

## 4. Changing the reference factorization has a real cost

Choosing a new H0'=A'D' preserves logical keys, residuals, tags and s, but
requires

    E'=E+H0-H0',        z'=D'p.                          (7)

No raw payload or residual value is needed for these identities. Constructing
the explicit new exception map can nevertheless require Theta(ab) work or
space. For example H=H0=J and E=0 become E'=J if H0'=0. A rank-one
reference change can therefore create ab explicit entries. It is not a
free reset, and a low-rank difference does not bound its explicit support.

Over a field, the exact new-control traffic needed to construct D'p from
old Dp and individual retained p_j values is the parent's tau(D,D')
supplementation problem. If D'=W^-1D for an invertible feedback basis
change and A'=AW, then H0 is unchanged, E is untouched and z'=W^-1z.
Description/materialization and later support costs remain charged.

Initialization also pays for the actual membership scan and construction
of E=H-H0. A supplied complete-grid initializer can begin at E=0 only after
its membership invariant is actually established. Building a reference
from arbitrary input, verifying a factorization, or selecting a new sparse
reference is not an uncharged oracle. A growing list of old references is
not used by this construction; if introduced later, it needs a bounded
normal form and explicit query/normalization cost.

## 5. Native scope, transaction scope and next test obligations

The numeric representation permits an owned native payload per exact key.
Bulk operations touch numeric tags and leave unrelated payload objects
unread. A Box-based prototype can separately check address preservation for
surviving payloads; the algebra alone does not promise stable addresses in
every map, borrowing across structural mutation, or one-step atomic publish.

Every operation above has sequential semantics. A batch that inserts,
relabels and applies feedback must state whether feedback sees old or new
membership. Different orderings can produce different values. Synchronization,
panic/allocator failure staging, concurrent readers and durable recovery
require their own protocols; they are not supplied by the factorization.

TTL expiration can use the deletion rule once a particular expired key has
been identified. Finding the expired keys, preserving exact deadline semantics
and paying for destruction are separate costs. Fixed labels are part of the
present theorem; an arbitrary growing label universe is not silently covered.

A new executable witness should check duplicate/missing-key rejection, equal
labels, same-column row movement, cross-column movement, repeat deletion and
reinsertion, multiple keys in one intersection, algebraic exception cancellation,
empty current membership with nonzero tags, and non-Clone payload ownership.
Its benchmark must charge the actual key index and exception updates, retain
high-degree negative results, and compare with a semantic peer that already
uses row tags and current affected-column information. No benchmark run is
claimed in this proof document.

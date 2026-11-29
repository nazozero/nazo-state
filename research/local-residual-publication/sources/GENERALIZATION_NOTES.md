# Generalization notes and a multiwriter counterexample

Issue #25; fixed parent `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
These are deductions about the proposed incidence interface. They are not
claims of a completed multiwriter algorithm.

## 1. Edge-disjoint writers can still conflict semantically

Take the three-vertex star with center `0`, leaves `1,2`, and logical labels
`x=[1,2,4]` over XOR words. Keep the parent affine offset so the total XOR is
`7`. Writer A intends `swap(0,1)` and writer B intends `swap(0,2)`.

Both read the initial state before either publishes. They independently choose

`delta_A = 1 XOR 2 = 3`, `delta_B = 1 XOR 4 = 5`.

Their physical paths use distinct edges. Applying both chosen path deltas gives

`[1 XOR 3 XOR 5, 2 XOR 3, 4 XOR 5] = [7,1,1]`.

But the only sequential orders of the requested swaps give

| Order | Intermediate labels | Final labels |
|---|---|---|
| A then B | `[2,1,4]` | `[4,1,2]` |
| B then A | `[4,2,1]` | `[2,4,1]` |

The candidate result is neither legal. It even loses the distinct-label
permutation property while preserving the weaker total-XOR invariant. Thus
physical edge ownership and a correct algebraic publication equation alone
cannot admit overlapping **value-dependent swaps**. A successful extension must
validate the values from which deltas were derived, or derive deltas through
another jointly correct rule. The counterexample does not require any specific
lock, CAS, descriptor or serialization mechanism.

By contrast, a model exposing **prescribed XOR updates** has different semantics:
the deltas are inputs, and their final linear effects commute. It is a useful
intermediate mathematical model if explicitly named. It must not be reported
as solving arbitrary concurrent swaps, comparison-based updates, `FnOnce`, or
transactions with read dependencies.

## 2. Three different supports

For an admitted operation `g`, distinguish:

- `L_g`: logical labels whose state changes or whose values determine admission;
- `P_g`: physical edge cells carrying the operation;
- `R_g(v)`: the local coefficient with which its phase affects query `v`.

Disjoint logical endpoints need not give disjoint physical paths. Conversely,
the example above has disjoint physical edges and intersecting logical
footprints. Therefore one support cannot substitute for another in a claim of
declared-footprint isolation. Cancellation may reduce `R_g(v)` without reducing
write conflicts on `P_g` or admission dependencies in `L_g`.

An informative next finite model should enumerate these three relations
separately. In particular, test shared endpoints, path crossings at internal
vertices, shared path edges, and disjoint components. A forest with a single
writer per component is a valid restricted construction, not the general case.

## 3. Dynamic topology is an operator change

With fixed incidence operator `B`, a logical state is `x = a + Bc`.
Changing the tree changes the decoder itself. A transition from `(a,B,c)` to
`(a',B',c')` must preserve `a+Bc = a'+B'c'` for logically unchanged labels and
must also make each reader's row addressing interpretable. Retaining the same
edge delta rule while silently changing adjacency does not prove this.

One possible staged route is a small topology replacement with an explicit
operator difference `D=B'−B`. Its residual is

`x'−x = (a'−a) + B(c'−c) + D c'`.

The `D c'` term is the extra obligation absent from a fixed-tree path repair.
Over characteristic two subtraction is XOR. A locally supported `D` may give a
small certificate, but its support, discovery, native address stability and
cost of finding `c'` must all be proved. This is a research interface, not an
implemented dynamic-tree algorithm.

## 4. Native values are not XOR operands

Encoding a stable handle as a word may preserve a locator's exact identity;
it does not make an arbitrary Rust `V` linearly encodable. The decoder must
first obtain an actual valid handle and then establish a borrow whose referent
remains alive for its allowed use. A numeric identity check, publication phase
check and object-lifetime guarantee answer different questions.

If a reader may retain and later dereference `&V`, freeing or mutating its
referent incompatibly while that reference is live is outside the desired
contract. An implementation may retain the referent, establish exclusive access,
use a separately proved ownership protocol, or change a *stated intermediate
model*. It cannot treat “its phase cancels in this query” as evidence that the
referent is reclaimable.

The first finite scalar model can retain immutable records indefinitely and
charge all retained slots. A later reusable-slot model can return invalid/retry
for stale scalar lookups if proved safe. Native borrowing remains a separate
gate, as required by the parent research contract.

## 5. Phase selection and durable publication

A shared phase can atomically select several mathematically coupled outputs
after installation is complete. That establishes at most the scoped volatile
logical commit. Durability adds an ordering constraint: all required durable
records and dependencies must be stable before exposing the committed phase.
The residual equation contains no event establishing that stability.

A later WAL model should distinguish logical commit, stable log completion,
volatile cleanup and recovery decoding; it should include a crash between every
two separately visible steps. Replaying a residue into scalar words does not by
itself preserve native value ownership or exactly-once callback execution.

## 6. Finiteness is a model parameter

“Finite word, no wrap” gives a bound on permitted generation allocation or a
requirement to stop safely before exhaustion. It is not an infinite-execution
proof. If a fixed slot is reused, either its identity differs from every identity
still relevant to a suspended reader, or a separately proved handshake/validation
rule must distinguish unsafe reuse. A wide counter makes a failure remote;
it does not remove the quantified failure history.

No universal reclamation impossibility is asserted here. The concrete question
is which stale information the query may retain and which equality tests it
uses. A bounded scalar protocol with validation can have different obligations
from a protocol that gives out stable native references.

# A width drop after the first missing recovery event

Status: elementary parameterized lemma plus an independent finite checker.
This is a lead for the next recovery task, not a completed restart algorithm.
Earlier exact-threshold, dense/run and expression evidence remains unchanged.

## 1. Model and frozen check plan

Let P be a finite poset of accepted events in topological arrival order
0,...,n-1, with width w. Let I be the set of events whose effects and evidence
are known to be recoverable. Assume I is an actual order ideal of the true
recovery-dependency relation. This premise requires the physical durability
protocol; a certificate value or arbitrary set of flushed log entries does
not establish it.

Before running: enumerate every naturally labelled poset through six events,
all its ideals, and antichains by independent explicit-set checks. Verify the
width-drop statement for every proper ideal and separately count width-two
cases. Preserve counterexamples to an ordinal-prefix decomposition, to replay
of sparse records as a complete prefix, and to reusing the pre-crash frontier.
Budget <=60 seconds per run; no timing or native filesystem claim.

## 2. First-hole width-drop lemma

For a proper ideal I let h=min(P\\I), and define the retained suffix

    S = {x in I : arrival_ID(x)>h}.

**Theorem SR1.** The complete arrival prefix [0,h) belongs to I. Every element
of S is incomparable with h, and width(S)<=w-1. For w=2, S is a chain.

*Proof.* The prefix statement is the definition of h. If h<=x for x in S,
downward closure would force h into I. If x<=h, the topological arrival order
would force x's ID to be below h, contradicting x>h. Thus h is incomparable
with every x in S. Any antichain of size q in S, together with h, is an
antichain of size q+1 in P; hence q<=w-1. Width at most one is exactly the
chain property (including the empty set). QED.

The bound is sharp: a width-w antichain, omitting its first-arriving element,
has a retained suffix antichain of width w-1. In width one every ideal is an
arrival prefix and S is empty.

The decomposition is a statement about arrival order and retained width:

    I = [0,h) union S.

It is generally **not** an ordinal sum. Some retained prefix elements can be
incomparable with retained suffix elements. Therefore the virtual-base theorem
C9 cannot be applied merely because SR1 supplies a complete retained prefix.

## 3. Minimal distinction from an ordinal base

Take events a,b,h,d in that arrival order, with only a<h and b<d. This is a
width-two poset (two disjoint two-element chains). The ideal I={a,b,d} has
first missing arrival h. Its retained suffix {d} is a chain, but a is not a
predecessor of d. Treating the entire complete prefix {a,b} as a mandatory
base for d would add the false dependency a<d.

The index-free construction issues stamps a=(1,1), b=(0,2), h=(3,1), d=(0,4).
The pre-crash latest pair is (3,4). Reusing that pair after recovering I wrongly
rejects a new event e depending only on a: D=(1,1) appears below neither old
maximum. Yet the true recovered extension is width two, with chains a<e and
b<d. This is a counterexample to reusing old generator control after deleting
unrecovered accepted events, not a counterexample to the insertion algorithm's
original no-deletion model.

## 4. Chronological holes can remain unbounded

For m>=1, present two disjoint chains in the interleaved order

    a_0,b_0,a_1,b_1,...,a_(m-1),b_(m-1).

Let I consist of the b chain. This is a valid ideal, its first hole is a_0,
and its retained suffix is one chain, but there are m missing arrivals and m
retained events after the first hole. SR1 does not turn sparse stable identity
into a contiguous prefix, remove the hole/identity records, or bound retained
payload bytes by a constant. It supplies a structural parameter for designing
and proving the next recovery representation.

## 5. Complete-prefix replay is a different theorem

T7 in THRESHOLDS.md replays all accepted stamps in original arrival order.
That theorem assumes a complete accepted prefix. Even the two independent
events a=(1,1), b=(0,2) can legally leave only b durable while a was never
published or persisted. Reindexing b as arrival zero changes stable identity
and violates the replay premises. Keeping a as a live dependency or forcing
b to wait for a would change the true dependency model.

SR1 identifies the retained set's shape when it really is an ideal; it does
not yet show how to restart the generator with constant control while keeping
all surviving stamps fixed and admitting every legal new width-two extension.
Required future work includes an exact sparse-identity/control reconstruction,
proof of future extension closure, retained old certificate semantics, record
framing and effect reconstruction, and sync-before-publication. Those gates
remain open after this lemma.

## 6. Independent verification

`check_sparse_recovery.py` enumerates finite posets and ideals independently of
the Rust generator and of the threshold transition code. It verifies SR1 by
explicit comparability and antichain enumeration, and retains the two concrete
negative controls above plus interleaved-chain families. Exact counts and the
source hash appear in sparse-recovery-checks.json.

The general proof is the antichain extension argument in section 2. Finite
success does not establish physical recovery, concurrent visibility, or a
worldwide-new order-theory theorem.

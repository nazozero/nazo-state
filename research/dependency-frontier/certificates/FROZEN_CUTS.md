# Permanent colors with an uncolored ordinal tail

Date: 2026-11-29. This is a new refinement after the immutable-expression
checkpoint. F1–F6 now have complete model-specific arguments and the independent
finite receipt described below. Earlier proofs and negative controls remain unchanged. The proposed
construction is not an event-wise bounded-reassignment two-stream algorithm:
current ordinal singleton events deliberately have no permanent stream color.
A temporary color assigned by a displayed chain cover is not their stable
certificate meaning.

## Frozen hypothesis and bounded acceptance plan

Maintain a permanently colored prefix F=[0,f) and an uncolored trailing chain
T=[f,n) of ordinal singleton components. Both color classes in F are chains.
All old colors are immutable, including those in the current active nontrivial
component. Keep its two chain maxima and the cumulative latest handle of each
color in every finalized row. A certificate is either Prefix(k), meaning the
exact natural-arrival prefix through k, or Cuts(c0,c1), using only finalized
colors. No mutable slot/epoch/rope root participates in its meaning.

Question: are all ideals represented, do old certificates retain exact meaning,
and do arbitrary certified union/intersection and parent closure cost constant
work per input plus amortized linear one-time tail finalization?

Independent test plan: enumerate every naturally labelled width-two poset
through six events by explicit ideal extensions. Generate every ideal at every
prefix; save old certificates; enumerate all pairwise union/intersection;
compare explicit set meanings before and after every extension; compare direct
parent-list aggregation and complete predecessor ideals; reject width-three
extensions without mutation. Budget <=60 s per run. Check larger targeted
families only if a concrete proof concern remains. This is not a benchmark.

## 1. Representation invariant and exact certificates

Events have immutable increasing handles 0,...,n-1. Let f be the number of
finalized rows. Each e<f has an immutable color c(e) in {0,1}; its row also
stores L_0(e),L_1(e), the latest handle of each color not exceeding e, using -1
for an empty color. Both color classes in [0,f) are actual dependency chains.
The interval [f,n) consists of singleton incomparability components above all
of [0,f); it is a chain in arrival order. Its events have no permanent color.
If f>0, the final nontrivial component has two incomparable maxima, equal to
the last finalized handle of each color. Earlier components are below both.

The two certificate forms have these immutable meanings:

- Prefix(k): {e:0<=e<=k}.
- Cuts(a,b): {e<f_creation: e<=a if c(e)=0, e<=b if c(e)=1}.

Only a,b are stored, not f_creation. Every legitimate Cuts certificate has
max(a,b)<f_creation. Query e first rejects e>max(a,b); otherwise its immutable
row already exists. Thus neither a current frontier f nor a version number
is needed to interpret an old Cuts certificate. Empty is Cuts(-1,-1).

**Theorem F1 (completeness and stable meaning).** Every ideal I of the current
poset has one of these forms. Every previously issued certificate preserves
its denotation under all permitted later transitions.

*Proof.* If I meets the singleton tail, let k be its greatest event. Every
handle <=k precedes k, and no later tail element belongs to I; hence I=[0,k].
If I misses the tail, its intersection with each permanent-color chain is a
prefix, specified by a,b. Existing colors never change. Future finalized
handles exceed both old cuts, so are rejected before a row lookup. Prefix
meaning is independent of colors and future state. QED.

These forms are not unrestricted arbitrary input validation. An externally
fabricated pair can violate cross-chain dependencies. The construction below
issues certificates only for proven ideals, and union/intersection preserves
that obligation.

## 2. Constant-work normalization and certified lattice operations

If Prefix(k) has k<f, normalize it to Cuts(L_0(k),L_1(k)) using its immutable
row. This is exact because the cumulative row contains precisely each color's
last member in the natural prefix through k. If k>=f, leave it as Prefix(k).

Every remaining Prefix certificate contains all finalized events and therefore
dominates every Cuts certificate. Two remaining Prefix certificates join/meet
by maximum/minimum k. Two Cuts certificates join/meet by componentwise
maximum/minimum. For mixed forms, join is the Prefix and meet is the Cuts.

**Theorem F2.** Normalization, membership, certified union and intersection use
O(1) indexed row accesses and machine-word operations in the dense-row RAM
model, while preserving the exact represented ideals. Parent-list aggregation
costs O(d) for d supplied handles, including duplicate/redundant entries.

*Proof.* F1 gives chain-prefix semantics; union/intersection of chain prefixes
uses max/min. The ordinal tail gives the dominance rule. All required fields
fit O(1) words when event IDs fit a word. QED.

This differs from changing or reinterpreting old cuts. An old Prefix remains
valid without normalization, and normalization is an exact optional operation.
It uses a global permanent coloring, not a mutable active-stream assignment.

## 3. Complete online transition with no relation oracle

The caller supplies the actual direct dependency handles of a new maximal x=n.
The new predecessor ideal D is the union of those parents' retained principal
ideal certificates, computed by F2. This union accounts for transitive
ancestors. Application conflict discovery and omitted dependencies remain
outside the model. The principal ideal includes x itself after the transition.

For f>0 let q0,q1 be the last finalized handle of each color; they are the two
incomparable active-component maxima. Test q0,q1 membership in D.

1. If both are excluded, reject width three before mutation: q0,q1,x form an
   antichain. If there is no finalized component, skip these tests.
2. If exactly side i's maximum is excluded, x touches that active side. The
   entire old singleton tail is incomparable with x. Finalize [f,n) with color
   i and x with color 1-i. All older colors remain unchanged. Normalize D using
   the now-complete new rows; replace its cutoff of color 1-i by n to obtain
   x's principal ideal.
3. If both maxima are included (or f=0), x is above the finalized prefix. If
   D contains a tail event, its normalized form is Prefix(k) for the largest
   such included event, so the first excluded tail handle is cut=k+1. Otherwise
   cut=f. No binary search or per-tail relation query is needed.
4. If cut=n, x is universal: append it to the unresolved tail and issue
   Prefix(n). Do not finalize or assign a permanent color to x.
5. If cut<n, x is incomparable with the nonempty tail suffix [cut,n). Finalize
   the whole old tail [f,n) with color 0 and x with color 1. The old tail prefix
   [f,cut) joins the sealed prefix; the new active component is [cut,n) | {x}.
   Normalize D only after cumulative rows have been built, then set color 1's
   cutoff to n to issue x's principal ideal.

**Theorem F3 (online closure).** These transitions maintain the invariant for
every up-growing width-two presentation, reject every extension of a valid
state to width greater than two, and never rewrite an old finalized row.

*Proof.* Use the parent's ordinal-component / one-touched-side lemmas. In case
2 the touched old side followed by the entire tail is one chain; the other
side followed by x is the other chain. In case 5 the tail suffix is one chain
incomparable with x, while all earlier events precede both. Universal events
are exactly new singleton components. Once finalized, events are always in the
last nontrivial component or its sealed predecessors and never return to the
unresolved tail. A width-three extension has an incomparable old pair also
incomparable with x. The old incomparable pair must belong to the finalized
prefix; if either final maximum is in D, its whole color chain and all earlier
components lie in D, so such a pair cannot exist. Thus rejecting both excluded
maxima is complete. QED.

It is legitimate to leave singleton events uncolored because their already
issued Prefix certificates have exact color-independent meaning. Calling those
events irrevocably assigned to named physical append streams would change the
model and contradict the inherited recourse lower bound. The result is a new
representation construction within this research, not a refutation of that
lower bound or a worldwide-priority assertion.

## 4. Dense row costs and the one-time finalization bound

Each finalized row is written exactly once, in increasing event ID order. One
nonuniversal insertion may finalize t old tail events plus the new event,
which costs O(t+1) row writes. Universal insertions finalize none.

**Theorem F4 (dense backend accounting).** For N arrivals with D total supplied
parent references, total construction work is O(N+D) and total row writes are
at most N in the word-RAM model; indexed certificate membership and lattice
operations take O(1), and total retained metadata is O(N) words. A single update
can still cost Theta(N). Amortized update cost is O(d+1).

*Proof.* Charge each finalized row to its unique event. All other transition
work is constant plus parent aggregation. Array allocation growth adds the
ordinary amortized copying cost; it is not counted as zero physical work.
Certificates and parent handle access also consume constant records per event
and O(d) input reads. QED.

This is an algorithmic bound, not a measured latency result. It does not promise
constant worst-case update latency, low allocator tails, or reclamation of
metadata while arbitrary historical certificate queries remain permitted.

## 5. Immutable run backend: remove tail-finalization spikes

Instead of one row per finalized event, append a record

    Run(lo, hi, color, other_last)

for each maximal uniform newly finalized interval [lo,hi). `other_last` is the
latest finalized handle of the opposite color before lo. Within this interval,
for every e, the cumulative latest same-color handle is e and the opposite
handle is the fixed other_last. Runs are disjoint, adjacent, sorted by lo, and
never rewritten. Adjacent same-color runs may remain separate to preserve
strict append-only metadata.

Every nonuniversal transition finalizes one uniform old-tail interval, then the
new event with the opposite color. Therefore it appends at most two runs. A
universal transition appends none. The two current final maxima follow from the
last run in O(1).

**Theorem F5 (run backend accounting).** With R retained runs, event-color
lookup and old-Prefix normalization use O(log(R+2)) ordered-index comparisons;
Cuts membership and certified join/meet have the same bound. An insertion with
d supplied parents costs O((d+1)log(R+2)) comparison work and appends at most two
constant-size run records, independent of the consumed tail length. All old
certificates keep their exact meaning. Storage is O(R+N) words when every event
retains its principal certificate, even if R is much smaller than N.

*Proof.* Binary search on sorted immutable run starts finds the unique run
containing e. Its color and cumulative latest pair are exactly the dense row
from F4. Substitute that lookup into F1–F3. Uniform-tail finalization gives the
two-run bound. Existing colors and cumulative prefix meaning are unchanged
when later runs append. QED.

The comparison/update bound excludes an occasional growable-array relocation;
with a standard Vec the physical allocation/copy bound is amortized and can
still cause a long individual append. A chunked or separately proved stable
index can address that cost later. This theorem does not claim worst-case
constant physical writes merely because at most two logical records are new.
No claim about actual engine P95/P99 follows without measurement and the full
native-payload semantics.

## 6. Old-certificate interpretation during staged finalization

**Theorem F6 (old-read independence from the new phase).** Fix any certificate
issued before a nonuniversal transition, when the finalized prefix ends at f.
During any partial append of the new finalization records, its membership
answers remain exact without reading the new transition phase or new frontier.

*Proof.* An old Prefix uses only its fixed cutoff and event ID. An old Cuts
certificate rejects every e>=f because its cuts are both below f; every row it
can read was already finalized and will never change. Appended records cannot
change any of these answers. The run version has the same semantic argument
provided lookup uses a safely readable sorted prefix of fully initialized run
records; appended intervals start at or above f. QED.

This is a semantic stage invariant, not permission for concurrent access to a
reallocating Vec or partially initialized Rust values. A concrete concurrent
index needs stable storage and safe publication of each readable index prefix.
New certificate publication, current-frontier updates, and normalization/join
operations that consult the newest f must use a coherent fully initialized
state. The theorem removes phase dependence from *old membership queries*, not
all operations or the new writer's publication protocol.

To extend F6 to crash recovery, persist every required new run/row body, the
new native effect, and the new certificate's complete real dependency evidence
before publishing it. Old Prefix certificates do not suddenly depend on new
color records. Old Cuts certificates depend only on already finalized records.
Hence incomplete newly staged finalization metadata need not invalidate old
certificates. The checkpoint must still retain their old effect/recovery
material. No independent-multiwriter protocol or physical filesystem framing
has been established by F6.


## 7. Independent accepted evidence and exact scope

`check_frozen_cuts.py` passed all width-two naturally labelled posets through six
events: 631 accepted insertions, 576 width-three rejections, 7,291 ideals,
8,644 retained certificate interpretations, 174,386 certified join/meet cases,
and 70,998 parent-list aggregation cases including repeated/reversed inputs.
It reconstructed 3,422 dense rows from immutable run records and checked
82,204 dense plus 79,394 run historical membership answers during partial
finalization. At most two runs were appended per transition; every old row/run
was immutable. Exact counts and source digest are in frozen-cuts-checks.json.

The checker uses explicit sets to discover finite posets and validate results.
The modeled algorithm obtains dependencies only through retained parent
certificates. Its simple run checker materializes a starts list for convenience;
that verification scaffolding is not evidence for the algorithmic lookup cost.
The Rust run backend directly binary-searches the existing array.

The input's increasing handle sequence is part of the sequential presentation.
A real concurrent identity allocator, multiwriter publication, native payload
ownership, exact TTL, and durable physical record framing remain separate
research gates. This construction therefore supplies a parameterized exact
online dependency representation and a phase-independent old-read invariant,
not a completed universal transaction or state-storage engine.

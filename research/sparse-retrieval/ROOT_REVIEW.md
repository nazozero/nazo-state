# Root scientific and implementation review

## C2 scope

Reviewed the complete graph component/rigidity proofs, batch vector-potential
proof and independent DP checks, sharp sparse-capacity argument, uniform gain
construction and decoder source, Whitney recoding proof/source, and the
same-L bipartite comparator. The subordinate reviews/checkers are separately
identified in their receipts; counting their cases does not create additional
coverage of the same fixed family.

### Accepted mathematical points

1. Product-free gains {2,8} in GF(256) work for all H; no primitive-element
   assertion is needed for these five explicit products. Stable arithmetic
   IDs make the graph and gains implicit. Existing coefficients and hint
   values survive the stated zero-initialized capacity extension.
2. The exact smallest-component optimum uses a genuine lower bound on every
   potential's zero-edge graph. It covers H=3 or H>=5, not H=4. The dense
   H=4 counterexample is necessary and independently solved exactly.
3. The nonlinear capacity extension needs the SAME dependency footprint for
   every state of a raw coordinate. Two changed cells per individual update
   is a weaker condition and is not silently substituted for that premise.
4. The extremal Hall inequality is established prior art (2011/2012 sources),
   while the present retrieval reduction and coded attainment are explicit
   scoped applications. Minimum GF(5)/GF(8) necessity is field-linear only.
5. The batch zero-transcript proof spans all outputs at once. Its two-target
   hardness reduction also works with unit costs by charging every independent
   parallel raw. The cycle quadratic scalar sum is not confused with a union
   optimum; a separate strict four-versus-three example addresses that gap.
6. Whitney recoding changes two rows of the representation by the same XOR
   correction and is invertible. Its all-target worst bound follows from
   eliminating page/triangle potentials and enumerating four core bits. It
   improves the stated maximum, not every query or every blackout budget.
7. The same-L bipartite control shows the actual tradeoff: fewer hints in the
   gain family can mean more data reads. Capacity ratios are not throughput,
   total-byte or CPU-cycle ratios.

### Corrections made before acceptance

- Counted the two old terminal-hint reads performed by XOR assignment during
  a Whitney switch. Concrete cost is |I|+2 hint reads, two hint writes, and
  an orientation read/write; |I| alone counts only correction formation.
- Required a public/raw-value-independent orientation policy for the fixed
  information-domain lower bound. The implementation's deterministic toggles
  satisfy this; a data-dependent orientation could itself carry information.
- Distinguished O(H) unsorted support discovery from the prototype's
  O(H log H) sorted certificate materialization.
- Preserved superseded greedy evidence by its exact C1 commit, without adding
  its historical 140,300 certificates to the new family's count.
- Checked the ID inverse formula and overflow gate before using numeric IDs;
  integer square-root cost remains additional to field operations.

The Rust programs are sequential scalar constructions. No claim of native
payload ownership, FnOnce behavior, concurrent visibility, TTL, panic staging,
durability or measured whole-engine improvement has been inferred from them.
No proof-kernel formalization was run. Scientific priority outside the bounded
source audit remains unresolved.

## C3 review

Independently expanded the proposed four-unavailable triangle and four-cycle
exponents, then accepted the prior-art reviewer's simpler product exponent uv.
Enumerated all twelve H=5 Hamiltonian cycles independently: the signed sums
35,-1,8,12,5,-23,20,-17,12,12,12,-9 are nonzero and below the order budget.
The zero-edge Moore count, its concavity endpoint argument and the polynomial
certificate at H>=7 establish the claimed all-H exact probe theorem; the
H=6 floor and H=5 cycle cases are retained explicitly.

The nonlinear capacity reduction, equality support uniqueness and linear
alphabet lower bound were reviewed separately. H>=5 is essential for the
uniqueness argument, and |K|>=H is not asserted for nonlinear encoders.
The code's field-order gate was changed to an overflow-safe finite range.
The data-cell optimum excludes arithmetic, address routing, coefficient
reconstruction and transient certificate storage; those costs are documented.

The new prime-field prototype accepts symbols 0..256 stored in u16. It does
not preserve every native u16 bit pattern. The GF(256) uniform construction
does support a lane-wise u64 lift, but neither scalar program establishes
generic borrowed-value ownership or complete engine behavior.

The product-exponent ingredient has an exact classical match in Fossorier
2004, Section III.B.2. It is credited directly. The scoped ordered-pair
construction and exact read-cost statements are kept distinct from the QC
array theorem. All-hint availability is explicit: the full stored systematic
vector (x,Gx) has distance at most three under two-hint updates, even when
every four columns of G are independent. No arbitrary hint-failure tolerance
has been inferred from the raw-unavailability result.

## C4 report and reproduction review

A separate read-only reviewer checked the Chinese report against proofs,
source and receipts. Two scope clarifications were applied: the displayed
capacity inequalities require H>=3, and O(H) support discovery/storage refers
to the two algebra prototypes. The Whitney prototype instead maintains an
explicit edge vector and scans O(L) edge descriptors per endpoint query;
its data-probe improvement is not a claim that this routing work is gone.

The report distinguishes tested H=3..6 from the F257 constructor's supported
H=3..9, and the actually tested zero-growth transitions 3->4 through 6->7.
Borrowed slice reads do not imply allocation-free plans or physical zero-copy
Vec growth. The four-unavailable document's final evidence paragraph was
corrected to identify the graph checker's current uv receipt, not its
superseded predecessor. A nontrivial finite alphabet is explicit.

The reproduction runbook archives the selected commit before running scripts
that write beside their source. It checks bindings first and compares generated
receipts afterward. Consolidation checks cover source hashes, manifest entries,
JSON parsing, command syntax, local document links and the changed-path boundary;
they do not masquerade as another broad experiment or a formal proof kernel.

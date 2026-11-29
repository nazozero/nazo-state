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

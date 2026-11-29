# Frozen next hypothesis: two-terminal recoding with two hint writes

Parent proof checkpoint: `COMPONENT_COSTS.md`, G3. Date: 2026-11-29.
This is a separate Issue #27 graph construction. No protected search is used.

## Hypothesis before the finite check

For a side `I` separated from the rest of a graph by vertices `u,v`, switch
its attachments to `u,v`. With full incidence hints, all internal hints stay
unchanged, and only `y_u,y_v` change, each by

`z = XOR_{w in I} y_w`.

The columns remain two-sparse and the information rowspace stays unchanged.
When every interface is generated from a fixed separator description and one
orientation bit, the endpoint metadata change is one bit, rather than an
explicit rewrite of every incident column. Reading that bit and obtaining z
remain charged. This is a sequential complete-state construction.

Parameterized candidate: two terminals `u,v`; two hubs `a,b`; for each hub
`p>=1` page vertices and `r>=1` disjoint pairs of triangle vertices. In the
initial orientation hub `a` has direct edges to both terminals, `p` length-two
paths to `u`, and `r` triangles based at `a`. Hub `b` has the same construction.
Switch the entire `b` side, so its length-two paths end at `v` instead of `u`.
This gives `n=4+2p+4r`, `m=4p+4+6r`.

For all raw targets with no additional forbidden raw, conjectured exact worst
costs (unit hint/raw costs) are:

```
initial: p + 2 + min(p, 2r)
switched: p + 2
```

The changed-side interior has `1+p+2r` hints. Its raw boundary has `p+2`
cells, but that route is admissible only when every boundary raw may be read.
The hints-only route never reads a query-forbidden raw. Switch reads and
writes must be included if it is performed on demand for a query.

## Bounded acceptance

First prove the formulas by eliminating the degree-two page/triangle vertices
and enumerating the four core vertex potentials symbolically. Then generate
`p=1,r=1` and `p=2,r=1` (`H=10,12`), enumerate every target and every forbidden
subset of size zero or one, and compare complete q enumeration with the
inherited Rust exact cut evaluator. The formulas above only claim `F=empty`;
the `|F|=1` profile is exploratory and must not silently strengthen them.

Verify the switched encoding and all single-coordinate delta updates by
expanding every raw basis vector. Freeze representative old/new q, raw
support, graph endpoints, full columns, hint costs and switch recoding witness.
Only compact receipts survive. No timing/performance claim is planned.

Budget: at most 60 seconds per finite process block. There is no black-box
matrix/SAT search: these two candidate graphs are fixed by the construction.
If any formula fails, retain the first complete counterexample and revise
the proof before widening the family.

## Accounting correction from root review

The initial hypothesis above counted the `1+p+2r` interior hint reads used to
form `z` but did not explicitly count the two old terminal hint values read
by the XOR assignments. The concrete implementation has `3+p+2r` total hint
reads, two hint writes and an orientation-field read/write. The alternate
boundary-raw route also adds two old terminal-hint reads. This correction does
not change the two-modified-hint theorem or the steady query-cost formulas.
The corrected receipts keep interior, terminal and total read counts apart.

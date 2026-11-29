# Independent review of uniform gains, exact decoding and fixed footprints

Issue #27. Reviewed `algebra/THEORY.md`, `algebra/UNIFORM_THEORY.md`, and
`algebra/gain_family.rs`. No original H5 search, live #19/#22/#23/#24 branch,
or other researcher workspace was accessed. This review found no mathematical
counterexample within the explicitly stated models. It does not establish
worldwide novelty, a proof-kernel formalization or an engine performance gain.

## 1. Sharp capacity and the nonlinear extension

The original linear counting proof is correct. Triple independence permits
at most one singleton per row and two nonproportional columns per row pair.
A pair with one singleton endpoint permits at most one doubleton; a pair
with two singleton endpoints permits none. With s singleton rows this gives

`L <= s + 2*C(H-s,2) + s*(H-s) = H(H-1)-s(H-2)`.

The stronger fixed-dependency statement is also correct, including nonlinear
encoders, under the following quantifiers. Let `E:A^L -> A^H` be deterministic,
with finite alphabet `|A|=Q>=2`, independent raw inputs and equal raw/hint cell
width. For each raw coordinate i there is one fixed set `S_i`, `|S_i|<=2`,
such that for **every** pair of complete inputs differing only at i, all
changed hint coordinates belong to that same S_i. There is no extra stored
value-dependent metadata or transcript. Each target must be exactly recoverable
with any two other raw coordinates inaccessible.

Fix any raw subset U of size t<=3 and fix all raw values outside U. Every hint
outside `union_{i in U} S_i` is constant as U varies: change its coordinates
one at a time, applying the global dependency condition at each step. This
uses the full product input domain, not an input promise. For every i in U,
the hint vector and outside raws must determine x_i when U\{i} is forbidden.
Thus these same full observations determine the entire U-vector. The map from
its Q^t assignments into the variable hints must be injective, implying

`|union_{i in U} S_i| >= |U|` for every `|U|<=3`.

The same singleton/pair support count now proves the same sharp upper bound,
without linearity. A zero footprint is impossible already for t=1. Saturation
at H>=3 forces no singletons and exactly two coordinates per row pair. The
uniform gain family attains the bound, so capacity is optimal even in this
larger fixed-dependency class.

This support condition and bound belong to classical combinatorial batch-code
Hall theory, rather than a newly discovered general extremal inequality. The
companion source audit identifies Bujtás and Tuza, *Relaxations of Hall’s
Condition: Optimal batch codes with multiple queries* (2012), the
`(k,t)=(3,1)` specialization:
`s(H-1)+(L-s) <= 2*C(H,2)`. Primary source:
<https://doiserbia.nb.rs/ft.aspx?id=1452-86301100024B>.
The task-specific step reviewed here is the reduction from nonlinear fixed
dependency footprints and restricted raw access to that Hall condition. This
review independently checks the direct proof above; the companion algebra
audit performs the primary-source attribution.

**Limits of the extension.** A statement that each particular update changes
at most two hints does not supply the same fixed S_i over every state. Dynamic
addresses, stored selectors, history-dependent representations, unequal cell
widths and input promises require separate accounting and proofs. The exact
probe optimum below concerns the specified linear gain encoders; it is not a
read-cost lower bound for every nonlinear encoder attaining capacity.

The four-unavailable obstruction also has a nonlinear support proof: two raw
coordinates on one pair and two on an adjacent pair occupy only three hint
coordinates, so they cannot jointly distinguish four independent symbols when
all four raws are inaccessible. This extends that obstruction only within
the same fixed-dependency, equal-width model.

## 2. Uniform construction and minimum field

For sorted vertices `u<v<w`, signed columns `e_u-a_uv e_v` give a dependent
triangle exactly when `a_uw=a_uv*a_vw`. Therefore two distinct nonzero gains
S with `S intersect SS` empty avoid every dependent triangle at every H.
Nonproportional parallel columns and leaf elimination handle all other
supports of at most three columns. No coefficient table growing with H is
required.

The explicit choices independently checked were:

| Field | Gains | Product set |
|---|---|---|
| GF(5) | {2,3} | {1,4} |
| GF(8), polynomial `t^3+t+1` | {2,3} | {4,5,6} |
| GF(256), polynomial `0x11b` | {2,8} | {4,16,64} |

In the characteristic-two fields the signed and unsigned forms coincide.
The GF(256) construction does not require asserting that integer 2 is a
primitive generator; the displayed products suffice.

The field-minimum proof is correct **for linear saturation**. Equality forces
two normalized gains on every row pair. In multiplicative groups of size two
or three, every product of two two-element subsets is the entire group. A
third pair's gain set therefore intersects that product, making a dependent
triangle. GF(2) has only one nonzero gain. GF(5) and GF(8) attain the bound by
the table. Hence GF(5) is smallest among fields and GF(8) among characteristic-
two fields. **This minimum-alphabet necessity has not been proved for arbitrary
nonlinear encoders.** The nonlinear capacity extension does not transfer the
normalized-gain argument.

The independent checker exhausts the sole normalized pair-set triple over
GF(3) and all 27 over GF(4); every assignment contains a dependent triangle.
It also checks all column subsets of sizes one, two and three for H=3,4,5
over each of GF(5), GF(8) and GF(256).

## 3. Exact local optimum and its full generality

For at most two forbidden raws, a feasible single target always has a
successful forbidden-edge component with m<=3 vertices. The chosen component
must have **minimum size among successful components**. The Rust source does
this, rather than retaining the first successful endpoint component.

A selected tree component with m<=3 has exactly m-1 zero-coefficient internal
edges. Extra zero parallel edges or a zero triangle are impossible. Its exact
unit cost is `C_m=m(2H-m-1)`.

For any feasible potential q with k nonzero coefficients, its internal zero
edges form a simple triangle-free graph. If Z is their number, direct counting
gives

`C(q)=2kH-k^2-Z-1 >= f_H(k)=2kH-k^2-floor(k^2/4)-1`.

The subtraction of one excludes the unavailable target raw, whose coefficient
is normalized to one. All forbidden raws have zero coefficient already.
Any feasible q has a nonzero successful target-component contribution, so
`k>=m`. For k=1,2,3 the bound equals C_k. Its discrete differences are

`f_H(k+1)-f_H(k)=2H-2k-1-ceil(k/2)`,

strictly decreasing. The minimum for `4<=k<=H` is therefore at an endpoint.
For H>=5, `f_H(4)-C_3=2H-9>=1`, while

`f_H(H)-C_3=H^2-floor(H^2/4)-6H+11>=0`.

The latter equals zero at H=5 and increases thereafter. Thus the local m-
component decoder is globally optimal for H=3 or H>=5. H=4 with m<=2 is
also optimal by these inequalities; the actual exception is H=4,m=3.

This proof applies to **any doubled complete row-pair gain family with no
dependent triple**, including a nonuniform assignment. It needs neither
uniform coefficients nor a greedy construction. Uniform gains separately
remove growing coefficient metadata and alphabet size.

The all-zero-transcript span argument over a field correctly extends the
fixed-linear-support optimum to arbitrary exact deterministic adaptive
decoders of this same code. If the target functional were absent from the
span of observed field-linear cells, a common-kernel vector would give the
same full transcript but a different target value. Nonlinear computation by
the decoder cannot distinguish those observations. Randomized expected cost,
restricted inputs and a different nonlinear encoder remain outside the claim.

## 4. H4 failure is real and not a GF(256) accident

For target ID 3 and forbidden IDs {0,4}, the normalized equations have one
free field coordinate. The independent Gaussian solver enumerated **every**
normalized solution: 5 over GF(5), 8 over GF(8), and 256 over GF(256). In all
three fields the global optimum is 11 and the minimum-component decoder
costs 12.

For gains `{a,a^3}`, an unnormalized dense potential is
`(a^2,a,1,a^(-1))`. Its zero edges form `0-1-2-3-0`; target `(0,2,a^3)` has
nonzero coefficient `a^2-a^3`. In GF(256) this is exactly `(4,2,1,141)` with
target coefficient 12. Normalization retains the same supports. Four hint
reads plus seven allowed raws cost 11. This matches the general lower bound
`f_4(4)=11`; it is not merely a better unproved candidate.

## 5. Representation, word lift and implementation accounting

The ID `v(v-1)+2u+b` is dense and stable under appending a new largest vertex.
Gain selection depends only on b. Inspecting Rust confirmed that Code stores
only H; there is no per-edge coefficient or adjacency table. Incident support
enumeration visits O(H) candidate columns for at most three selected vertices.
Numeric-ID inversion uses integer square root; its cost is separate from the
field-operation count. The constructor's checked `4H(H-1)` also prevents
overflow in `1+4id` in the tested machine-word implementation.

The prototype materializes and sorts O(H) certificate entries. Sorting incurs
O(H log H) comparison work; this must not be described as the streaming
decoder's implemented runtime. A streaming unsorted support cursor requires
only the O(1)-size potential plus loop state. Actual byte field multiplication
and old-value acquisition remain charged operations, not free probes.

The packed-word lift is valid: apply GF(256) operations separately in each
byte lane, storing one complete word per raw or hint cell. Every bit pattern
is preserved. For the lower bound, vary only one lane and hold all other
lanes zero, reducing any exact adaptive word decoder to the established
field-symbol problem. This does not encode general Rust ownership or borrowed
non-Clone payloads, and eight lane operations are not automatically one CPU
operation.

Appending 2H zero raws and one zero hint when growing H to H+1 preserves old
IDs and values, while requiring Theta(H) initialized space. Neither capacity
growth nor completed-state update closure supplies concurrent publication,
TTL, arbitrary-key routing or crash durability.

## 6. Independent evidence and reproduction

`uniform_acceptance.py` imports no candidate implementation. Its polynomial
arithmetic, dense Gaussian equations, support reconstruction and histories are
separate from Rust's component traversal. `uniform-receipt.json` records:

- 5,067 complete column-rank checks over GF(5), GF(8), GF(256), H=3,4,5.
- 672 direct recovery certificates, each checked on every basis coordinate
  and three deterministic raw-value assignments.
- 384 independent sequential update/query steps, with all hint values
  recomputed from raw data after every update.
- Complete GF(3)/GF(4) normalized pair-set obstruction enumeration.
- All 269 normalized H4 decoder solutions across the three fields.
- All 96 emitted H3 certificates from the current Rust program, compiled
  with exact Rust 1.100.0 and Edition 2024.
- All 216 H3 singleton/pair multiplicity templates for the Hall necessary
  condition; this is not enumeration of nonlinear encoding functions.

```sh
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/sparse-retrieval/algebra/gain_family.rs -o /tmp/nazo27-uniform-audit
python3 -B research/sparse-retrieval/verification/uniform_acceptance.py \
  --rust /tmp/nazo27-uniform-audit
```

No giant raw-input decision tree, original 140,300-case batch or hardware
timing matrix was repeated. Arbitrary-size and adaptive claims rely on the
proofs reviewed above, not on promoting finite checks into universal evidence.

## 7. Exact availability profile for two additional forbidden raws

Fix any target and let `D=C(L-1,2)`, `L=H(H-1)`. Among all D distinct pairs
of other forbidden coordinates, the minimum successful component size has
the following exact counts:

`N_3=8(H-2)`,

`N_2=5(H-2)(H-3)`,

`N_1=D-N_2-N_3`.

For m=3, either the other copy of the target pair is forbidden along with an
adjacent edge (two endpoints, H-2 outside vertices, two gains: `4(H-2)`),
or the two forbidden edges form a path between the target endpoints (H-2
middle vertices and two gains on each edge: another `4(H-2)`).

For m=2, either the other target-pair copy and a disjoint edge are forbidden
(`(H-2)(H-3)`), or two disjoint forbidden edges cover the two target endpoints
using distinct outside vertices (`4(H-2)(H-3)`). These cases are disjoint.
Every remaining pair leaves a successful isolated target endpoint. A forbidden
parallel pair away from the target can force one endpoint component to zero,
but then the other target endpoint remains isolated and successful.

The count is the same for every target because the component size depends
only on support topology; triple independence ensures that a balanced target
component is successful. This does not assume a coefficient-preserving
automorphism of the ordered uniform gains.

If the two forbidden coordinates are explicitly modeled as a uniformly random
pair, the exact mean local-plan data-cell cost is

`E[C]=2H-2 + ((2H-4)N_2+(4H-10)N_3)/D = 2H-2+O(1/H)`.

For H=3 or H>=5 these are also the exact per-query optimal costs. At H=4
the formula describes the local component plan and can exceed the global
optimum. This is a combinatorial distribution under a specified artificial
uniform selection, not a statement about production workload probabilities,
latency quantiles or hardware performance.

`availability_distribution.py` independently enumerates all 2,947 forbidden
pairs at H=3..8 for one fixed target, using only two-edge graph components
and the forced-zero parallel-pair case. It verifies each closed-form count
and the exact rational mean, storing a compact stream hash in
`availability-distribution.json`. It neither reruns the Rust certificate
batch nor enumerates data values.

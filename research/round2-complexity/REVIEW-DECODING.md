# Independent mathematical review: charged graphic decoding

Reviewer: construction-transfer work package, within this independent Issue #19 investigation. Date: 2026-11-29. Reviewed document: `GRAPHIC-DECODING.md`, including its explicit sparse-input preprocessing qualification. No external concurrent research candidate was read. No solver, benchmark or numerical experiment was executed.

Reviewed file SHA256: `6ccf1b48afe8c7b5388fd330a59298141067b1cdbcab0bf1e795e05d37b1aac1`.

## Verdict

The exact minimum-read theorem and its reduction to at most two weighted minimum-cut problems are sound under the document's fixed-linear-hints, independent-input and nonnegative additive-cost assumptions. The proof covers arbitrary deterministic adaptive nonlinear decoders, rather than merely a search among linear decoder programs. The document correctly separates this information bound from preprocessing, CPU execution, dynamic representation changes and complete-engine semantics.

## Independently checked reasoning

1. **Graph representation.** A binary column of weight one is an edge to the omitted ground row; weight two is an edge between its two row vertices. Selecting hint rows gives the edge cut with ground outside. Parallel columns remain distinct independent input cells. A zero target column makes recovery impossible when the target raw cell is forbidden; an allowed zero column adds no useful information and need not be read.
2. **Feasibility.** Exact cancellation requires that the selected cut contain the target and no other forbidden label. Conversely, XORing its selected hints and crossing allowed raw cells returns exactly the target. These statements apply to each independent input assignment, without probabilistic assumptions.
3. **Adaptive lower bound.** For any fixed terminating transcript, if the target unit vector is outside the span of the observed linear functionals, a common-kernel vector changes the target while preserving every observed value. Induction over the transcript then preserves each adaptive address and branch, so exact output is impossible. A successful transcript therefore contains a feasible linear recovery support. Nonnegative read weights ensure that extracting this support cannot increase its cost. Data-dependent stopping does not evade the bound.
4. **Contraction and unary costs.** The selected side must be constant on every component of the forbidden graph after deleting the target. The component containing ground is unselected. Selected component cost is the sum of all its nonground row costs. An allowed edge contracted to a loop never contributes; allowed parallel edges contribute their summed capacity, with all underlying labels retained in the execution plan.
5. **Forced sides and orientations.** Distinct target endpoint components must be placed on opposite sides. With ground neither endpoint, the two orientations cover every feasible decoder; with ground an endpoint, only one is possible. A component-to-sink arc charges exactly when the component is selected. The stated finite forcing capacity exceeds every feasible original objective, including zero-weight cases. Coincident incompatible terminals are rejected before flow optimization.
6. **Word lifting.** For necessity on independently chosen u64 values, vary one bit lane along the scalar kernel witness. Every previously read entire word remains unchanged. For sufficiency, the same cut identity holds bitwise. This reasoning leaves native-object identity and borrowing outside the model, as the report states.

The worked triangle example has precisely the two feasible cuts listed and exact costs 101 and 3. Making one side-information edge forbidden leaves only the latter cut; forbidding both creates a path between target endpoints and the explicit three-bit indistinguishability witness. These are direct symbolic checks, not execution results.

## Boundary conditions preserved by the review

The theorem does not optimize the encoding matrix itself. It does not price cache interactions, simultaneous cell reads or metadata whose content supplies extra information. Its fixed nonnegative additive weights are part of the model. Randomized exactness is claimed only with the stated fixed-randomness correctness qualification. The polynomial planning cost assumes sparse endpoint input and accessible allowed sets; dense parsing, plan storage, old-value reads needed by assignment, and changed-plan maintenance are separately charged.

The source relationship to graphic matroids and ordinary minimum cut is established prior art. This review supports the local deduction and its certificate boundary, not a substantive originality or engine-speed claim. A useful next extension is a bounded number of non-graphic columns: condition their incident row choices, account for their allowed-raw parity costs and forbidden constraints, then solve the remaining forced graphic cut. That extension requires its own complete proof; it is not established by this review alone.

## Follow-up review: bounded nongraphic row support

Reviewed `GRAPHIC-EXTENSION.md`, SHA256 `5ed43ac5a2d04240af504fd395fba65df90b76c7fd35026d364c6b4f99061e41`, on 2026-11-29. The extension is sound in its stated arbitrary-fixed-binary-matrix model. No new execution or computed certificate was needed for this mathematical review.

The all-matrix objective `sum selected hint costs + sum odd allowed-column costs` follows from the same transcript row-span proof without using graphic sparsity. Conditioning on every row touched by a column of weight above two fixes the parity of every such column. The branch checks correctly reject forbidden odd columns, require an odd wide target, and charge every odd allowed wide column exactly once. Selected hint costs remain in the unary objective rather than being counted again in the branch constant.

The residual forbidden regular edges impose equality of their endpoint bits. Contracting these edges and forcing each prescribed row value is exact, including conflicts with ground or with another prescribed value in the same component. A regular target needs opposite endpoint values and at most two orientations. A wide target has already been constrained and requires no artificial target edge. Every remaining allowed regular parity is a cut edge. Therefore each surviving branch's feasible cuts are exactly its feasible decoder vectors, with exactly matching costs, and the branch minimum is global after covering all `2^t` assignments. This proves the stated `2^(t+1)` maximum number of cut calls, and `2^t` for a wide target.

The three explicit counterexamples correctly expose the three principal omission risks: unchecked wide-target parity admits an impossible zero-read plan, omitted allowed-wide cost undervalues a raw read, and a wide forbidden column can invalidate an otherwise graphic bridge. Parallel regular columns, contracted loops, zero weights and a zero target are handled consistently with the base theorem.

The conservative work bound charges sparse-input inspection, `O(N_w)` parity work per assignment, residual networks, exact-capacity arithmetic, cut calls and final plan materialization. The parameter is touched **row count in the given basis**, not exceptional-column rank or count. The proposed full finite certificate needs complete branch coverage and a contradiction or flow/cut witness for every relevant subproblem; no such executed certificate is claimed. This review certifies the parameterized mathematical construction and preserves those evidence limits.

# Stronger controls and targeted confirmation

This plan is recorded before the confirmation timings. The purpose is to resolve
round1's sole apparent coverage win, not to search an expanding parameter space
until a favorable result appears. No engine change or originality claim is made.

## New controls

**ActiveHeap** is an ordinary indexed binary min-heap containing only finite
(deadline != NEVER) slots. An inverse-position array still covers every slot.
Activation inserts one node; cancellation removes it; renewal adjusts its exact
priority. Collection repeatedly removes the due root and writes NEVER to the
actual record. Exact priorities make a second actual-deadline read unnecessary.
The invariant is a bijection between finite slots and heap nodes, with inverse
positions and heap order. In removal, a last-node replacement smaller than the
removed node can violate only its parent, while a greater replacement can
violate only children. Sifting in that direction restores heap order. This is a
known control, not a candidate invention. Metadata records node capacity plus
inverse positions, including retained growth but excluding transient allocation
overlap. It does not pretend that inactive universe positions cost nothing.

**OccupancyTree** uses the same 64-slot grouping and minimum tournament as the
candidate but stores only an exact finite-slot bitmap, without a seen bitmap or
historical minimum. After assignment, an empty group has bound NEVER, a singleton
has the sole current deadline as its exact bound, and larger groups retain the
old conservative bound lowered by the new assignment. Any changed bound is
propagated. A due-group scan emits exactly due slots and reconstructs its bitmap
and exact minimum. Empty and singleton minima are exact by definition; otherwise
min(old bound, new deadline) remains <= every current finite deadline. Removing
a record cannot invalidate a lower bound. Induction proves the same collection
contract. Reading the remaining singleton after another slot's cancellation is
counted; renewing that singleton uses the incoming deadline directly.

This control asks whether one active object per group already explains the
apparent benefit without update-coverage history. It adds 8 bytes per group to
the group tournament, versus the candidate's 24 bytes per group. Both include
power-of-two tournament padding in measured metadata. Worst-case update cost is
O(log G) when group bounds change, not an unconditional constant-time claim.

## Validation before timing

- Run every existing reference-model test over all eleven variants.
- Independently review ActiveHeap and OccupancyTree; add a regression only for a
  concrete missing semantic boundary or counterexample.
- Use Rust 1.100.0; run formatting, release tests, Clippy with denied warnings,
  and whitespace checks. Save the exact result and source checkpoint.
- Preserve round1 unchanged. Its nine-variant executable is reproducible from
  a3263478b8bbd093a6e593ce64d702f080c7c446; it is not rewritten as an eleven-way run.

## Registered confirmation matrix

Run serially on allowed logical CPU 4, separately from round1's CPU 2. Do not
claim different physical cores or exclusive hardware. Use all eleven variants,
1,048,576 slots, 4,194,304 operation budget, 64 sweep cap, eleven balanced order
positions, one full warmup, and the same explicit seed 7953778656936710516.
The selected traces are deterministic structured workloads; changing the seed
would not make them independent distributions.

Scenarios, in recorded order:

1. sparse_occupancy: resolves the sole favorable round1 cell.
2. dense_renew: checks the proven read-elimination effect against total cost.
3. hot_renew: checks extra metadata when full coverage cannot complete.

Expected data: 363 timed aggregate rows (3 * 11 * 11), 33 deterministic work
rows, exact validation logs, environment/source/binary hashes. Compare algorithms
within the new binary; adding enum variants can change optimization, so absolute
cross-round timings are not a causal hardware comparison. Keep all repetitions.
No significance test or stable CPU attribution is prespecified for this VM.

From deadline-lab after building the checkpointed release binary:

```sh
cargo +1.100.0 build --release --locked --bin bench
python scripts/run_matrix.py --output ../results/round2 --cpu 4 --sizes 1048576 --reps 11 --sweeps 64 --seed 7953778656936710516 --scenarios sparse_occupancy,dense_renew,hot_renew
python scripts/analyze.py --input ../results/round2 --output ../results/round2/summary.md
```

Inspect active and paired active-plus-drain medians, dispersion, exact outputs,
metadata and logical work together. If simpler controls remove the exception,
reject the current coverage candidate as a demonstrated performance breakthrough.
Even a surviving component win would still require prior-art clearance and full
engine semantic integration before supporting the user's original objective.

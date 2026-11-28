# Independent review before targeted confirmation

This review belongs only to the independent-state-model track. Reviewers did not
consult parallel researchers or run concurrent timing workloads. It is an
internal independent-code/statistical review, not external scientific peer review
and not permission to merge a state-engine change.

## Round1 evidence (contract_limits reviewer)

Independently recomputed all 2,673 timing rows, 297 groups, 33 strongest-control
rows, 33 coverage ablations and 297 detailed summary rows. Every displayed value
matched retained CSVs at its stated precision. Every variant has repetitions and
order positions 0..8 exactly once within each case. Source hashes matched the
executed checkpoint before next-round edits. Trace identities, exact operation
counts, output/drain counts and digests agree across variants. Lifecycle is the
same run's active plus drain time before medians, not a sum of selected medians.

Coverage loses 32/33 observed-median comparisons in both primary time measures.
The low-occupancy exception is noisy, has an inactive-node confound, and cannot
be attributed to reread elimination: both coverage and the fixed eager heap have
zero active record reads there. Different sizes execute different cycle counts;
compare variants within cells, not raw cross-size timings as throughput scaling.
No arithmetic, unit-conversion or normalization defect was found.

## New control correctness (independent cross-review)

ActiveHeap was authored by baseline_audit and reviewed by contract_limits.
Inverse positions are repaired after swap_remove and after every swap. For a
replacement key below the removed key, old children remain >= the replacement;
only the parent can be violated. A replacement above/equal to the removed key
cannot violate its old parent, so downward repair suffices. Finite membership,
exact priority and pop semantics preserve the common contract. No concrete
correctness counterexample was found. Targeted cancellation/growth traces are
added to the shared reference tests before the timing checkpoint.

OccupancyTree was authored by the primary researcher and reviewed by
baseline_audit. Empty/singleton bounds are exact, multiple-member bounds stay
conservative, and a cancellation leaving a different singleton rereads/counts
that actual record. Eager parent minima and due-group reconstruction preserve
the invariant. Empty/padded groups are pruned before invalid slices. No
correctness defect was found.

The runner's all/selected-scenario handling, eleven-kind row expectation,
eleven-position rotation and post-drain retained metadata sampling were also
reviewed. No timing was performed during either review.

See validation-confirmation.json for the final executed checks. See
CONFIRMATION_PLAN.md for the fixed next matrix and its evidential limits.

# Root review of the two-slot fairness model

Date: 2026-11-29. This is an internal review separate from the model's author,
not external scientific review. The root read the state transitions, absorbing
success reduction, graph construction, actor-mask cycle search and bounded
cleaner-action search, then independently reran the script to a separate file.

The rerun was byte-identical to `results/fairness-model.json`, SHA-256
`ff776496d62f1671083be5e20766126ce33df5f1bf3df97649d85ee09a6e9f2d`.
Observed counts: 3 states/4 transitions for the negative case and 5/6 for each
positive case; the bad cycle has two actions. Both restricted positive models
complete the stable target within two successful cleaner actions.

The success state is intentionally absorbing because writers cannot restore or
mutate the target A. This preserves the investigated completion property; the
reported graphs are not a claim to enumerate all later writes to B in a real
store. Pending B generations can be abstracted to their deadline because the
target identity is A and the policy has no generation-dependent choice.

The exact-min policy can legitimately choose B on every cleaner action in the
negative cycle. Both writer and cleaner receive infinitely many actions. An
object-level strong-fairness requirement would exclude the witness, but such a
requirement is additional algorithm/scheduler semantics, not supplied by the
ordinary assumption that each process runs infinitely often.

Baseline `insert_until` and `mutate` at the frozen baseline were read: a past
absolute deadline is accepted as a stored expiry, so no clock rollback is
required by the admission policy. This establishes relevance of the premise,
not a starvation defect in baseline's actual sweep. The existing private-heap
full sweep and an eager full sweep holding maintenance are explicitly outside
the negative model's writer-interleaving premise.

No correction to the algorithm or data was needed. The descriptive text was
clarified to state the absorbing-state reduction and include a pinned baseline
source link. The result is a known scheduling obstruction, not a new algorithm.
The next finite-phase model must separately check its dirty/pending/installed
coverage; it cannot inherit this model's ideal exact-index semantics for free.

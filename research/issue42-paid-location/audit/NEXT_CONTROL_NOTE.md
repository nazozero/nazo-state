# Candidate decisions after the first source freeze

Date: 2026-11-29. This note follows the user's clarification that the objective
is the lowest necessary computation and best actual performance. Originality is
not an acceptance condition. Prefer the strongest existing table/control or a
short direct implementation whenever it satisfies the required semantics.

This is an unimplemented decision note. It changes neither the C1 source nor
`FOUNDATIONS.md` nor any completed experiment. Its first recommendation is to
wait for the direct-native complete-path evidence before adding code.

## Smallest possible next change: proven all-infinite source groups

During native rehash, the existing source gate `L_s=M` proves every source
resident has `deadline=None`, because finite deadlines never encode to M.
At the source-group loop, branch once on this existing fact. Its actual record
moves can take a placement path which does not inspect `expires_at`, convert a
time, lower a destination gate, or contribute to `next_expiry`. All finite-bound
source groups retain the exact incoming path.

This needs no new uniform-TTL metadata, threshold, collector, query-path write,
source-envelope pollution, or relaxation of arbitrary TTL semantics. Removing
non-expiring arrivals changes neither the exact minimum of each destination nor
the shard's computed next finite expiry. Hence it creates no new future false
scan relative to the exact incoming control. A stale finite source gate merely
misses the optimization and takes the existing path.

Costs still include reading/decoding the source gate, the branch, native byte
moves and ordinary placement. The compiler may already copy the deadline bytes
alongside the native Record. Only assembly and complete growth plus subsequent
lookup/sweep/destruction tests can establish a net improvement. This is a common
proof-directed specialization opportunity, not a new architecture claim.

## A broader exact gate rule, to consider only if justified

Given `L_s <= e` for an unchanged incoming deadline code e and an actual current
destination bound `L_d`, the implication

```
L_d <= L_s  =>  min(L_d,e) = L_d
```

allows omitting the incoming **gate** conversion/fold. If `L_d>L_s`, the existing
exact incoming calculation remains. This produces precisely the same destination
gate as the exact control and therefore introduces no gate precision debt.
It differs from copying a smaller source envelope, which can cause false scans.

This broader rule does not automatically remove the native deadline read:
current growth also computes the exact shard `next_expiry` from each native
arrival. Keeping that computation can still require the field. Preserving an
old conservative shard wake hint is logically sound when membership/deadlines
are unchanged, but can change future wake-up work compared with recomputing it;
that is a separate control, not a hidden free saving. For this reason, the
all-infinite specialization is the cleaner first experiment if one is needed.

## Do not expand without evidence

Keep the general source-envelope transfer and its pollution counterexample as
proof context. They are not obligations to add another candidate. Do not add
an exact uniform-cohort flag, hierarchy or adaptive controller merely to make
the derivation look original. Existing lazy/eager gates, direct storage, a
competent native hash table, and Baseline remain the deciding controls.

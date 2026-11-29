# Internal review of the consolidated report

2026-11-29. A source/prior-art reviewer independently read the completed portions
of `REPORT.md`; a separate subreview checked the numerical tables against the
saved CSV and validation records. No timing or test rerun was requested. This
does not constitute external independent scientific review or authorize merging.

The reviewed report version had SHA-256
`01a63826524c5791bb75e91793d1ee80ac13fd375974896145cb73e63ca65270`.
Three scope corrections were requested and applied by the root:

1. State the inbox invariant at leaf-publication boundaries, excluding a still
   locked writer's intermediate record/bound/notification assignments. The same
   clarification was added to `THEORY.md`. No implementation change was needed.
2. Restrict the address-preservation evidence to the Box-owned payload allocation
   actually tested; moving arbitrary inline V does not imply stable addresses.
3. Explain that maintenance table entries are medians across three processes of
   each process's five-cycle average, not medians of fifteen individual cycles.

The reviewer checked all 21 lifecycle table values, all five layout values, the
88–118 ns/op read-hot range, 285/294 diagnostic counts, 30/42 smoke counts,
51=6+11+34 prototype tests, 45 prior baseline tests, the SC model counts and the
fairness model counts. These agree with retained evidence. Mathematical source
scope, known-method status, physical-isolation limits and engine-semantic gates
were also found consistent with the source ledgers.

The subsequently completed finite-phase model has its own independent root
review in `models/PHASE_INDEPENDENT_REVIEW.md`; it was not part of this report
reviewer's initial snapshot. The report must preserve that separation rather
than attributing an unperformed phase review to this reviewer.

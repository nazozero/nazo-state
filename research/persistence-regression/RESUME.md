# Resume this follow-up

Issue #49. Independent branch `research/persistence-regression-20261130`.
Historical parent: `fea801e0e62a8936300f9520768d37836c7986ab`.
Measured production/bench source: `835a35653b9030727714eb058f1da8a579257e26`.
Supplementary syscall/allocation source: `2f34ae14e57cdabd6905a75f909dd6c3336fb8c0`.
The supplemental commit does not alter production or measured benchmark inputs.

## Completed experiments — do not restart them

- Complete campaign: https://github.com/nazozero/nazo-state/actions/runs/46328869692
  - controls passed, including debug/release/no-default/Clippy and 23 faults.
  - full-path job 141554146609: 90 main + 12 lifecycle observations, success.
  - ablation job 141554146630: 40 fixed-topology + 10 joint diagnostics, success.
  - All 152 observations were downloaded and independently verified. Do not
    restart, extend, or retry these plans to change their adverse observations.
- Supplemental syscall campaign:
  https://github.com/nazozero/nazo-state/actions/runs/46329831353
  passed; artifact 15337273372, SHA256
  `ba8ffc5502ce40d23af6508f420500e0aa749812d86d7177e0898c61b2fe5f1c`.
  Already downloaded to evidence/formal/syscalls.
- Controls artifact 15337241061, SHA256
  `0ffd1f049a6e52c39ef1d708f0f521c3f82c3ae111c66bb08f40df4eb5b0c8fe`.
  Already downloaded to evidence/formal/controls.
- Main artifact 15336989761, 1,753,040 bytes, SHA256
  `2a70dd0d132d07f663deb42eb26bb5a64e003afd500507dc675d341acded29cd`.
- Ablation artifact 15337627797, 3,450,537 bytes, SHA256
  `eff1d4f6beddc2ee108227944759ffb0c0f0063ca21a917cb91f663a53726271`.

The original ZIP digests match the GitHub artifact digests. Full extracted
formal evidence was analyzed before constructing the smaller delivery package.
Artifacts have finite retention; see `evidence/retained/README.md` for retained
fields, original identities, verification and reconstruction limits.

## Local work completed

23/23 actual syscall-fault cases; 45 ordinary tests + 2 doctests. Exact F8
`cb6b816923bd6f074599e7eda7afed3dea2df7d5` plus the direct patch: 59 ordinary
tests + 2 doctests. All F/P tests and store.rs are preserved. See adoption/.

Thirty short default-hash oracle smoke observations and ten 1,200-call fixed-
hash diagnostics completed. They are not formal timing acceptance. The smoke
manifest was captured before the public commit and has a dirty-source receipt;
do not relabel it as the public CI source. The diagnostic source/count/phase
invariants have an independent audit. Six allocation-only observations each
have 128 identical replacement counts plus one tx2; these are request counts,
not speed or RSS. Local ptrace is denied; its retained failure is separate from
the successful allowed CI syscall diagnostic. No local policy was changed.

## Final decision and remaining scope

**Candidate rejected for general/default adoption.** Full evidence validation
passed 17,040 checks with zero errors and six retained external VmHWM warnings;
that is a data/correctness result, not a performance acceptance result.

Default single64 candidate/prior rate is adverse in all three repeats, median
0.983427. Fixed-hash concurrent4KiB rate/CPU/P95/P99 are adverse in three of four
repeats; rate median 0.988679, CPU 1.006660. Default mixed50 P99.9 is adverse in
all three repeats. Retain the exact candidate at the measured commit for
review/reproduction; do not merge it into F or main, and do not silently replace
it with the incompletely accepted writev-only/lazy-only variants.

Read `REPORT.zh_CN.md`, `F_HANDOFF.md`, and the independent final numerical,
semantic and work-removal reviews in `audit/`. F's actual receiver gate passed
59 ordinary tests and two doctests after the earlier source-only review.
The F8 branch was re-read before delivery and still names the fixed receiver.

Old regression causality remains unresolved. New same-call diagnostics locate
single64 slow-tail wall time in sync (96.50–97.41% of the slowest 1%) and much
of concurrent4KiB slow-tail wall time in condition waits (68.68–74.14%). They
do not isolate pure device or removable coordination time. The old hash maps
and phase events were not recorded and cannot be recovered retrospectively.

Main/lifecycle ran on Intel/AWS; ablation/diagnostic on AMD/Azure. Do not infer
that fixed hashing caused their different signs. Both formal guests record
ext4 `journal_async_commit,nobarrier,commit=30,data=writeback`; this campaign
does not establish physical power-loss durability or complete cross-engine
failure-contract equivalence. S timings do not establish F8 timings.

If complete original artifacts are available, the full analysis command is:

```sh
python3 research/persistence-regression/analyze.py \
  --evidence research/persistence-regression/evidence/formal \
  --output /tmp/nazo-regression-full-analysis
```

This full gate requires original diagnostic joint rows. The deliberately
reduced retained package must not be relabeled as that full raw dataset.
Use its own documented verification command to check the retained aggregates,
normal observations, hashes and same-call tail samples. No production strategy
or further timing campaign is authorized merely by this resume file.

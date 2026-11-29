# Measurement coordination and limits

Read and updated on 2026-11-30 (Asia/Shanghai). This note records newly disclosed
same-host activity; it does not remove, replace or rerun earlier observations.

Our own formal runners and final builds use
`/tmp/nazo-state-round5-timing.lock`. A cooperative file lock cannot exclude a
process that does not acquire it. Physical exclusivity, PMU access and topology
were never certified under #35.

## Earlier campaigns

Times below are Asia/Shanghai, all on **2026-11-30**. Raw manifest/receipt files
store UTC, eight hours earlier on 2026-11-29.

| Campaign | Start | Completed | Interpretation |
|---|---|---|---|
| Full paths C1, 408 rows | 00:29:59 | 00:33:45 | Recomputable shared-guest observations; no verified host exclusivity |
| Index controls, 135 rows | 00:34:07 | 00:40:21 | Same limitation; exact operation/scan counters and deterministic oracle remain inspectable |
| Full paths C2, 348 rows | 00:46:54 | 00:50:53 | Same limitation; do not infer causal improvements or regressions from elapsed-time ratios |

F's issue #42 later received two material corrections:

- [Tail/stability #51](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259316295)
  reported six uncoordinated completed measurements during 00:52:22–00:54:47,
  plus a subsequent interrupted call. Earlier compilation and short preflights
  also lacked the lock, with no complete earlier time interval supplied in that
  comment. Its known six-measurement window begins after our C2 completion;
  this does not establish that earlier build/preflight activity was disjoint.
- [P8](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259449218)
  reported 164 complete prefix observations collected without this lock before
  an ENOSPC stop, plus one executed call whose archive was lost. That comment
  provides no exact start/end interval for the prefix, so its overlap with our
  earlier campaigns cannot be excluded.

Both studies reported switching subsequent work to the shared lock. These
disclosures mean our earlier use of the lock is **not evidence of mutual
exclusion from those earlier jobs**. Retain all 891 observations, their original
source identities and full distributions. Treat reported min/median/max as
descriptive shared-guest observations only. Neither favorable nor unfavorable
elapsed-time ratios establish a causal patch effect, and no clean-host winner
can be selected from those campaigns. Do not pick a favorable subset or rerun
only adverse cells.

The independent numerical audit still verifies arithmetic and provenance; it
cannot verify missing host isolation. Deterministic scan/removal counts, exact
state oracles, ownership tests, source-level no-added-work proofs and codegen
facts remain distinct evidence. The C1/C2 combinations lack sufficient adoption
evidence; their rejection is a decision to withhold unestablished changes, not
a proven hardware-causal attribution for every observed slowdown.

## Final extracted API

The C3 source is `30c0b49348c69b36f74a5bd006098730a9633ca1`. Its independent
`external-c3` campaign was queued at 01:04:48, after #51's correction but before
the P8 correction comment at approximately 01:08. It actually started at
**01:22:39** and completed **108/108 rows at 01:22:51**, after both disclosures.
It acquired the common lock for build and the entire serial
setup→measurement→verification→teardown campaign. Its actual start/completion
times and receipt are authoritative; waiting for the lock is not a measurement
sample. No earlier C1/C2 elapsed-time ratio is assigned to this extracted source.

Even after cooperative coordination, this remains an exploratory shared guest:
unrelated system activity and physical topology are not controlled, the three
repetitions are not a fixed-arrival SLO, and closed-loop service-time samples
do not certify queueing or production tails. C3 can support a narrowly scoped
public-API comparison under its recorded configuration, not a general engine
or durability victory.

# PR #158: measured isolation research checkpoint, revision 2

This is an evidence-only checkpoint based on accepted PR head `ff77e624151ad976ce7ef4440fe2a95b3e96c507`. It does not adopt any experimental product candidate or complete the task. The pull request remains open and unmerged.

The archive contains 1,588 files, including the new 144-cell independent-candidate panel, 288-cell upsert confirmation, 189-cell lazy/singleton panel, 180-cell singleton breadth confirmation, and 243-cell stable/lazy/singleton panel. It retains raw checked results, batch histograms where available, CPU and memory samples, build/profile identities, source patches, planned order, adverse observations, and completed correctness gates. `evidence-index.json` identifies every member by byte count and SHA256. Source-export patches were independently applied to the recorded base Git tree and matched their exact candidate trees.

Archive: 8,499,105 bytes; SHA256 `b3e87848c540635479046f65ffdb481105d4d5fac4cda56392e046c656a14afd`.

## Interpretation

The original full native-storage build still has severe regressions against main. Singleton routing substantially improves small SET workloads, but broader object-size, resident-set and mixed-workload controls include adverse results. Upsert and stable-footprint candidates also have adverse controls. None is accepted by this checkpoint. Same-executable A/A variation is retained; consistent direction in three runs is not by itself causal evidence.

P99 is measured for a checked closed-loop batch, not individual request latency or an open-loop load. The host is shared. The advisory heavy-work lock coordinates this work, not all host activity. Native process CPU and memory include the benchmark driver. These panels are not a completed TCP/embedded-command comparison. A full native-storage feature build is not the same as a running full service.

The 243-cell panel was complete at this snapshot, but its subsequently completed independent review is not in this archive. Source-only candidates and harnesses are explicitly not execution evidence. In particular, the reduced-Search candidate revision 1 had not compiled or passed tests; later source review found a missing test constant import. Its expiry staging order remains subject to an oracle: tracing through the ordered commit path showed that a callback error discards staged changes, so the initially suspected premature WAL publication was not demonstrated.

The cross-build Search persistence experiment is actual negative evidence: a reduced build can update native source data while leaving an old full-build Search projection stale after reopen and checkpoint. Four mismatches remain recorded. The repair is separate ongoing work and is not claimed here.

## Reproduction boundary

The archive includes source identities, exact changes, build scripts, measurement drivers, command records and complete raw observations; it excludes executables and build caches. Test binaries retired locally were retained in verified lossless gzip form, as recorded, but are not included in this compact remote checkpoint. Recorded source-only and measured objects must not be confused. No performance acceptance is implied by an evidence-only commit.

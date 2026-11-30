# Inheritance and evidence retention

## Fixed source lineage

| Source | Identifier | Availability |
|---|---|---|
| Original main | 306d40af3cbf2fa591ddc7735064078ce2000903 | [Public commit](https://github.com/nazozero/nazo-state/commit/306d40af3cbf2fa591ddc7735064078ce2000903) |
| F7 | ac8f72426d1563c524b933df5c50b9980f461033 | [Public package](https://github.com/nazozero/nazo-state/commit/ac8f72426d1563c524b933df5c50b9980f461033) |
| F8 | cb6b816923bd6f074599e7eda7afed3dea2df7d5 | [Public package](https://github.com/nazozero/nazo-state/commit/cb6b816923bd6f074599e7eda7afed3dea2df7d5) |
| F9 | 0315067ab2db031e88f5e73a81ff8d7a663ae543 | Local checkpoint; eight production inputs inherited |
| CNB F9 | 654e70c37ac40510df6896f233d74a3d3f445719 | [SHA-verified source bundle](https://github.com/nazozero/nazo-state/blob/0c91a073286de6223df6497e772bc734f35901f5/research/33-read-intent-round10/audit/source/p10-measured-source.bundle) |
| F11 after #62 | 219d81f8ed70c094704613286df8cb7bf2f98ca6 | Local checkpoint; core remains F9 |
| U12 | 0371390656613704b95097d50866a5c35ef38474 | Local checkpoint; [public summary](https://github.com/nazozero/nazo-state/issues/51#issuecomment-7270851647) |

The final branch starts at public main and copies selected production inputs,
regression tests, documentation and acceptance tools. It does not merge broad
unpublished experiment history or delete/reset original branches.
`inherited-source.json` records inputs before the final correctness repair.
The final source manifest is separate.

## Peer decisions

P7's rejected-candidate Drop fix, Q7 native inline/resident-hash/lazy insertion,
Q8 explicit capacity and T's expiration API are retained via F9.
P8/P9/P10, S, and U checkpoint/WAL candidates did not pass full adoption gates.
Their positive and negative fixed handoffs remain in
[#42](https://github.com/nazozero/nazo-state/issues/42),
[#33](https://github.com/nazozero/nazo-state/issues/33),
[#34](https://github.com/nazozero/nazo-state/issues/34),
[#49](https://github.com/nazozero/nazo-state/issues/49),
[#50](https://github.com/nazozero/nazo-state/issues/50), and
[#51](https://github.com/nazozero/nazo-state/issues/51).

Removed initial experiments and reports are still retrievable:

```sh
git show 306d40af3cbf2fa591ddc7735064078ce2000903:experiments/README.md
git show 306d40af3cbf2fa591ddc7735064078ce2000903:benchmarks/README.md
git show 306d40af3cbf2fa591ddc7735064078ce2000903:docs/results.md
```

Old missing receipts are not filled by new runs. Failures, unfavorable repetitions
and unavailable artifacts retain their original identities.

## CNB packages

Both packages were decoded and SHA-256 verified.

| Package | SHA-256 | Public source |
|---|---|---|
| cnb-reproduce.tar.gz | 2436effc2ac227d57b1cc67a10a9575b43c5209995beb06cc1b9537ca1b1e770 | [Scripts](https://github.com/nazozero/nazo-state/issues/62#issuecomment-7270178724) |
| cnb-results.tar.gz | 2f7d37e01133e1398e3024e633ba56df50e54fdb15a4b1acacaab2378b43eead | [Results](https://github.com/nazozero/nazo-state/issues/62#issuecomment-7270180699) |

The 10 retained tables are summaries, not the missing original receipts/HDRs.
The 216 main processes are 180 closed and 36 open; open used F8/U9. Same-process,
placement and profiling diagnostics remain separate. Main closed taskset meant
an allowed CPU set, not pinned workers or exclusive physical cores.

## Local archives

`evidence-manifest.json` records existing local archive bytes and SHA-256 and
the selected retained summaries. Archives remain in their original workspaces.
Local paths/commits are never presented as accessible GitHub objects.

The compact final evidence preserves source identity, positive and negative
decisions, public CNB tables and U12's measurement contract. Restoring every old
raw package is optional for new acceptance, but required before claiming to have
independently re-audited the corresponding historical experiment.

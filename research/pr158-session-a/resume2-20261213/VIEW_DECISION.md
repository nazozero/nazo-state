# H19 isolated value-view leaf: HOLD for this integration

Source `23008ea4`, exact src `775fec05`, crates `a173ab06`, controller `28317b28`.
Only the two H19 table files differ from PR e711; no f075 INFO/counter/carry
combination. Both independent source/controller CI runs finished 16 successes
and two configured skips. The actual-default producer is `49081813945`, artifact
`16663630196`. Source, O3/ThinLTO/CGU1/debug1 flags, upstream ZIP and all four
streamed ELF hashes were verified. Native ELF changes, so Native was measured.

Measurement `49083231456` completed 180 TCP + 354 Native/command API windows,
all work/state checks successful and recorded steal zero. Both reports replayed
byte-for-byte. Exact small ZIPs and compressed build manifest are in
`view-evidence/`; the large default ELF ZIP remains in Actions.

The independent e711 composition does not reproduce broad ordinary TCP gains:

| TCP cell | QPS | CPU/op | P99 |
|---|---:|---:|---:|
| GET 16/P16, 64 B | -2.95% | +0.76% | +3.16% |
| SET 16/P16, 64 B | -0.86% | +0.42% | -0.47% |
| MGET 16/P16, 64 B | +1.38% | +0.01% | -1.36% |
| Mixed 16/P16, 64 B | +2.83% | -1.75% | -1.71% |
| GET 4/P1, 64 B | +4.75% | -0.46% | +6.23% |
| GET 16/P64, 4 KiB | -4.00% | -2.23% | +3.41% |

Native four-caller MGET improves +5.33% QPS/-4.96% CPU (five/six favorable
rounds respectively); native GET is -1.82%/+2.45% with five adverse rounds.
Native SET same-ELF QPS already moves -3.95%, and native GET same-ELF P99 -9.08%:
these cells do not qualify small or tail gains. Command GET/MGET improve modestly;
command SET has +1.41% CPU/+2.86% P99 at four callers and +0.41% CPU at one caller.
Full signs, raw P95/P99/P99.9, PSS and round values remain in the artifacts.

An additional descriptive read of P99.9 (outside the frozen report's decision
metrics) shows TCP 4/P1 GET +12.97%, four adverse rounds, AA -2.80%. It is retained
as exploratory information, not used to retrofit a new pass threshold.

Global acceptance still fails on this host: parent/main ordinary TCP
GET/SET/MGET/mix QPS -45.64/-50.49/-30.85/-46.33%. Native four-caller variable SET
is parent/main -52.30% QPS/+122.93% CPU; candidate/main -52.61%/+111.89%.
The earlier -65.32%/+200.65% result is a different host, not an improvement claim.

Decision: keep the independent leaf and its native MGET benefit as research.
Its source simplification is real, but a default TCP recovery gain is not
established. Do not import H's composite-parent percentages or re-run this leaf
to erase its adverse results. PR remains e711. A later different composition
would require its own explicit evidence; no independent gains are added.

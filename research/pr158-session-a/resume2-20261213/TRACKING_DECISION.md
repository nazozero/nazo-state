# Tracking Scope v1: retain evidence, refine before integration

Source `598e95e3`, controller `1a6dadc9`, default producer `49085988940`.
Source/controller CI `49085988951`/`49087428227`: 16 successes and two
conditional skips each. Source, actual O3/ThinLTO/CGU1/debug1 commands, upstream
ZIP, four ELF hashes and GNU Build IDs were checked. Native ELF equals e711
byte-for-byte; its prior failed main comparison is inherited without new timing.

Run `49087428205` completed 228 TCP + 144 command-interface windows, all correct,
steal zero. Both reports reproduced byte-for-byte. Exact ZIPs, build manifest,
code-generation observations and receipts are in `tracking-evidence/`.

| Candidate / e711 | QPS | CPU/op | P99 |
|---|---:|---:|---:|
| TCP GET 16/P16 | +0.04% | -0.02% | +0.34% |
| TCP SET 16/P16 | +0.54% | -0.26% | -0.70% |
| TCP MGET 16/P16 | +2.96% | -3.28% | -3.14% |
| TCP mixed 16/P16 | +1.34% | -1.45% | -0.46% |
| TCP GET 4/P1 | +1.31% | -0.51% | -0.69% |
| TCP GET 4 KiB/P64 | +1.14% | -1.15% | -1.29% |
| TCP GET after TRACKING ON/OFF | +0.29% | -0.02% | -0.46% |
| TCP GET while another OPTIN client stays ON | -1.13% | +0.29% | +0.10% |
| Commands GET, four callers | -3.62% | +4.30% | +0.76% |

TCP MGET improves in all six QPS, CPU and P99 pairs. The other ordinary changes
are modest; same-ELF GET 4/P1 QPS is already -2.22%. Commands SET improves
+2.14% QPS/-2.98% CPU, while MGET is -0.49%/+0.11%. All signs, round values,
PSS/anonymous PSS and tails remain in the reports. Gains are not combined with
H19 or any other independently measured leaf.

The default TCP step still calls Hub::enter and Scope field drop glue. The new
entry is 62 bytes with no inactive stack adjustment; the retained f182 diagnostic
ELF had a 223-byte entry and a 168-byte temporary frame. That old ELF is not
claimed to be the exact e711 binary. Source-level inline hints did not eliminate
all inactive calls. This is a concrete remaining mechanism to investigate,
not a reason to repeat the same product hoping for a different result.

Decision: v1 stays HOLD while that boundary is refined. Global acceptance still
fails: on this host parent/main ordinary GET/SET/MGET/mixed TCP QPS is
-36.78/-41.33/-38.51/-38.73%. Different earlier hosts are not pooled or relabeled
as progress. PR remains e711.

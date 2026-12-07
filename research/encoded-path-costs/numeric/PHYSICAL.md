# Occupied compact update prototype

Baseline is Nazo-State 236094b92203b7dbee0d26d190686141edb301d4. The patch moved the width check and physical overwrite into the same compact bank dispatch after the user closure returned Put. The earlier equal-extent prototype in #133 read predecessor metadata before the closure, including Keep. This prototype supports differently sized replacements when they fit, and retains the existing heap spill and deadline bookkeeping. It was not selected.

A/A/B was run in all six orders per case, using fresh release LTO consumer processes pinned to CPU 5 (Rust 1.100.0, repository profiles). A and A2 were the same executable. There were 126 measured processes of 1,048,576 operations, 64 keys per process, 256 shards. Each call checks either the previous value or the increment returned by the closure; a final pass checks all values. Decimal mode uses the public update with UTF-8 validation, i64 parsing, checked addition, to_string, and owned publication as in the #134 embedded driver. Its 64-key cycle is single-threaded here.

| Operation / key length | Candidate thread CPU / geometric mean of two baseline arms | Lower / six |
| --- | ---: | ---: |
| Decimal INCR, 8 B | 0.985 | 3 |
| Decimal INCR, 16 B | 1.032 | 3 |
| Decimal INCR, 32 B | 1.075 | 2 |
| Owned binary, 8 B | 0.987 | 3 |
| Borrowed binary, 8 B | 0.905 | 4 |
| Owned 8/9 B alternating, 8 B | 0.949 | 4 |
| Keep, 8 B | 0.980 | 4 |

physical.csv contains elapsed and thread CPU for every arm. The decimal control shows no consistent benefit. 32-byte keys never use the changed compact bank and illustrate unrelated runtime variation. This screen preceded broader end-to-end or dedicated correctness qualification of the experimental compact patch. Other jobs were active on the host.

To reproduce, check out the baseline in two trees and apply occupied-compact.patch to the second. Place direct.rs in each examples/phys_probe.rs, run cargo build --release --locked --example phys_probe for each, and copy the two executables next to panel.py as base-physical and proto-physical. Run python3 panel.py 1048576 physical.csv, then python3 summarize.py physical.csv. Set the CPU in the driver to an allowed CPU when necessary.

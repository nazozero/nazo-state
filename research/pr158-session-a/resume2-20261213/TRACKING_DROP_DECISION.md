# Tracking scope v2: adopt the independent increment

Source `9366581fa994ec0b170e3b9aa2c9562b579b85b3`, controller
`c80ded80acc44ad5b6272c1bed18372a65ff2486`. Producer `49089967796` and
measurement `49091401174` succeeded. Source/controller CI `49089967773` /
`49091401128` each completed 16 successes and 2 conditional skips.

The upstream artifact digest and all four streamed ELF hashes/Build IDs agree
with the frozen source. Actual rustc commands are O3, ThinLTO/linker-plugin-LTO,
CGU1, debug1, Rust 1.100.0. Native ELF is byte-identical to e711; no Native
measurement was repeated. Both reports replay byte-for-byte: 228 TCP and 144
command-interface windows, all work/state checks complete, recorded steal zero.

## Paired results versus e711

Six balanced rounds; percentages are medians of within-round ratios. TCP P99
measures a full pipeline. Command-interface P99 samples a whole public call at
rotating positions, one call per 16, including timer overhead.

| TCP cell | QPS | CPU/op | P99 |
|---|---:|---:|---:|
| GET 16/P16 | +1.96% | -1.52% | -1.08% |
| SET 16/P16 | +1.45% | -1.18% | -1.20% |
| MGET 16/P16 | +1.90% | -2.46% | -2.59% |
| Mixed 16/P16 | +1.62% | -1.64% | -1.39% |
| GET 4/P1 | -0.13% | -1.05% | +1.44% |
| GET 4 KiB/P64 | +1.95% | -1.99% | -3.87% |
| GET after TRACKING ON/OFF | +0.75% | -1.49% | -1.43% |
| GET with a live OPTIN control client | +2.99% | -3.39% | -3.49% |

Ordinary 16/P16 CPU improves in 23/24 pairs; MGET QPS/CPU/P99 improve in all
six rounds. Same-ELF ordinary QPS offsets are -0.26/-0.96/-0.24/-0.24%; their
P99 offsets are +0.11/+0.08/-0.01/+0.05%. AA is not subtracted.

Retain the trade-offs. Four-caller command GET is +2.31% QPS/-1.88% CPU/-3.46%
P99, but its AA QPS is -2.19%. Command MGET is -0.83% QPS/+1.19% CPU/+1.02%
P99, five adverse pairs in each metric. One-caller command GET/SET P99 rises
1.89/1.36%; small QPS changes sit inside their AA offsets. TCP P1 P99 rises
1.44% against AA -0.63%. No claim of statistical equivalence is made.

TCP total PSS paired medians increase 73–460.5 KiB across the eight cells;
the largest change is the live tracking control (+4.73%). File PSS accounts
for most of the change; anonymous deltas range -4 to +70 KiB. These are
measured costs, not a memory-saving claim or a proven page-layout cause.

## Why this small change is adopted

The actual default TCP step no longer calls inactive Hub::enter or tracking
Scope drop glue. Entry and exit branch directly to the existing active
helpers; indirect finish targets were resolved through ELF relocations.
Step size increases from v1's 18,350 to 18,475 bytes. No state, allocation,
clock, synchronization or background work is added or deferred.

The private predecessor is taken out before CURRENT replacement and before
broadcast can unwind. Inactive scopes own None. ManuallyDrop suppresses only
the field destruction that was redundant after that take; no unsafe code is
added. The two new nesting/origin/ownership tests pass on both original e711
and the candidate; candidate tracking tests are 23/23. Active semantics stay
covered by the complete source CI. This bounded trade-off qualifies the leaf,
not v1, H19, the admission experiment or any H combination.

Global acceptance still FAILS. Candidate/main ordinary TCP QPS remains
-36.80/-41.13/-38.12/-38.06% on this host. The inherited Native variable-write
failure is unchanged. Memory performance and separate Write/Sync correctness
are not a new Write/Sync performance result. No independent gains are added.

`tracking-drop-evidence/` holds exact small upstream ZIPs, compressed manifest,
product and report receipts, code-generation evidence and readable tables.
The large producer artifact remains in Actions as `16666417108`.

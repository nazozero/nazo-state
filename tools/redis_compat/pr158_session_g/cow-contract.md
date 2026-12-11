# Session G: TopK Cow, prospective staged source comparison

## Identity and current status

Exact control is `6f3e7a0807aafeb78c6c3f14b57a4218d0695649`; candidate is its direct child `7529fb48c9a787aeac1809adf4234bb0f0e5631d`, tree `7e7671beffa79867e57b5a0be6f64da6ce76a976`. No endpoints overlay is applied. Earlier endpoint small-collision/matched and Sync-tail counterexamples remain recorded. Root reported exact-candidate correctness job 150110175256 and release job 150110174486 in run 48821194428 successful at 2026-12-11 16:20:30 UTC. Native/optimized services remained skipped by push rules; release evidence is the service-CGU128 contract, not default CGU1 performance.

Execution was enabled after both bound static harness reviews and 58 pure preparation checks, with the exact successful correctness job URL recorded in the contract. The hosted build and the actual 264-state supplemental self-tests must still succeed before timing. Neither preparation nor workflow completion is performance acceptance.

## Fixed 10 and conditional 28

Eight unchanged-driver cells are Native Memory small-collision/matched; Commands Memory small-collision/matched; Native Sync decay-one; TCP Sync collision-high; Native Memory KV GET/SET. Two separate supplemental cells cover a real Native borrowed wide-bucket update and a retained owned TopK object. The owned diagnostic measures no Native transaction, encoding, WAL, TCP or server path. Both supplemental arms link the exact product libraries and the same driver/oracle source.

Every cell keeps six balanced pairs, seed 15807, AA 1 second, AB 3 seconds, minimum 1,000 samples, and the original five-metric bounds. Every raw pair, histogram, negative, unknown, skipped or unfinished stage stays visible. AA failure skips only its associated AB. Functional, identity or controller failures preserve partial data and stop; there is no retry.

Any effective adverse metric or key unresolved screen cell produces HOLD without expansion. Even when all ten meet their gates, continuation also requires the wide-borrowed primary to exceed +5% throughput, -5% CPU/operation or -15% P99 improvement. An owned-object win cannot satisfy this condition.

Only that frozen gate authorizes the remaining 28 cells of the existing 36-cell common service roster, in the same job with the same already-built ELF files. The original eight observations are reused, never repeated. The full service roster is three surfaces times Memory (four TopK workloads and KV GET/SET), Write and Sync (collision-high, decay-one and KV SET). Ten-cell success is not final acceptance. All 36 common cells plus two supplements remain for independent review; automatic adoption/integration is always false.

## Source and compiler gates

Reviewed exact-source controls are inherited from the HLL controller. Native Git materializes each clean, exact source at the same absolute path; the original complete source manifest is checked and never rewritten. Explicit worktree relocation preserves raw build receipts. First-party packages are cleaned between builds. Rust/Cargo 1.100.0, O3/LTO-off/debug0/CGU128, two jobs and the full core/server feature unions are checked from actual records.

The common cf95 driver and helpers remain byte-identical. A supplemental executable links each fresh native library before the next arm cleans the shared target. Separate link receipts retain original product-manifest/library/compiler hashes; original build manifests are never relabelled. Current ELF hashes are checked before every supplemental invocation. Link-time rlib paths are acknowledged to be mutable after cleaning; only the actual frozen executables are rehashed for measurement. Each unique ELF body is additionally preserved once by SHA256 under elf-bodies/, with elf-index.json mapping original output paths to bodies. Original build-directory duplicates are excluded from upload; independent offline rehash uses the retained bodies.

## Mechanism fixtures and resource meaning

Public TopK::from_parts creates a valid fully occupied representation with one owner heap member. JSON fixes k=1, depth=4, exact decay=0.9 bits, count=100,000, increment=1 and seed. Width is 256 for borrowed Native, 1 for retained owned. This deliberately isolates the copy mechanism; it does not claim a natural production frequency distribution.

The Native operation includes real sketch_update, borrowed open, add, full encode and Put. The owned operation retains its owned sketch and performs one add, with driver dispatch/check. All original RNG and powf steps remain. Complete independent frozen 6f3 replay supplies expected initial/final bytes including RNG. Final actual and expected bytes are saved before comparison, after the measured barrier; initial snapshots are also retained. The 264-state self-test is correctness-only.

CPU covers the measured driver process including control loop, clock and histogram. P99 covers one complete timed operation with the inherited upper-bound histogram. RSS/PSS and VmHWM include harness/fixture allocations, not isolated production allocation counts. Common TCP CPU/memory stays server-only and latency remains one closed-loop client batch. Successful reopen does not prove physical power-loss durability; hosted serial execution does not prove physical isolation.

## Budgets and validation

The screen has 480 seconds of nominal timed windows; continuation adds 1,344 seconds. Builds, source checks, smoke, durability, startup and oracle replay cost additional time. Original limits remain: per invocation 15 seconds, stage 240 seconds, barrier 90 seconds, global command budget 6,600 seconds. Exhaustion stays incomplete evidence, with no cap increase.

All local preparation uses CPUs 6–8, no product build/service/benchmark. Hosted execution must first validate the exact product correctness gate, committed study source, original manifests, full compiled feature identities and supplement self-test. Static preflight exercises no product process.

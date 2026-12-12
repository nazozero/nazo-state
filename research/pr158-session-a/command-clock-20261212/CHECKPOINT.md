# A: command-clock representation — 2026-12-12

- Parent: public `f1b59373a5bdf80f66356704ddfb9b82a5a06b51`; product clock blob `18a4e28234bb5aa7993f04a2fdf0341a6b99fe66`.
- Common source: `oracle.rs` imports the actual product file by a checked relative `#[path]`. Eight behavior controls use only `enter`, `ensure`, `now`, real bounded monotonic advancement, return and unwind. Private state/discriminants are not inspected. Main reports actual `CommandClock` and `Option<CommandClock>` size/alignment; those are not timing results.
- Common oracle/unchanged-parent commit: `67b4e017bcec6e4e9a3226043f838e323d135889`. Parent and candidate use identical oracle/driver bytes. Candidate scope is only `State::{Inactive, Unsampled, Sampled(Instant)}` with the same enter/now/ensure/Drop transitions and const TLS initialization. No call-site changes or dedicated ensure guard.
- Gate: Rust1.100.0, std only, CPU8, existing heavy lock inode265119 with nonblocking acquisition. Unique attempt directories retain every result; no Cargo/service build, H workload or benchmark. All process timeouts are 30 s. Any layout improvement remains a local target observation, not default release performance acceptance.
- Parent actual gate: `parent-r1.json`, 8/8, 0 timeouts; `CommandClock` 24 B / align 8, `Option<CommandClock>` 24 B / align 8 on x86_64-unknown-linux-gnu Rust1.100.0. Product SHA256 `816d28217a09937dbedee0401a26ed9f7ea56e06e90c1ec1b15286a03ede3ce2`; oracle SHA256 `acdafa5414f941f755bc747bcfb02e813eab470424220caa3a143d28c2e52e23`. No failed parent attempt.
- Candidate source commit: `4f7ed4d8816c81387dfb6bc19eeaf374113aa2f7`; product SHA256 `ac5548986cc861c76a6eebe032773ec273412b9b5264615b633ebfe58a14c6cf`. Only the private State representation and corresponding matches changed; `ensure` signature and all call sites are unchanged.
- Candidate actual gate: `candidate-r1.json`, 8/8, 0 timeouts. `CommandClock` 16 B / align 8; `Option<CommandClock>` 16 B / align 8. Both source-bound attempts used identical oracle/driver, compiler, profile and CPU8 under the same original lock. No failed/blocked attempt and no rerun occurred.
- Published source: `82c87a2a51c78733aeb5a6c7b14debfdd67259d0`, tree `017e912ee0368fdd91a52c9cea992774e418883e`. The local source identities in the two std-only receipts above remain unchanged.

## Default release screen: HOLD

- Evidence: H [comment 7645615310](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7645615310), report commit [`9079f4e972db9e905e21e6d73a80fe4fc894f740`](https://github.com/nazozero/nazo-state/commit/9079f4e972db9e905e21e6d73a80fe4fc894f740). Arm `655` used the exact published tree above; ELF SHA256 `8c6389298cfcca818b56908dec412e0e252c72efaf1983307c2908bdabdf3c94`. All 90 windows completed. This checkpoint references that existing evidence without downloading or recomputing it.
- Reported changes below are percentages versus the paired parent: positive throughput is favorable; positive CPU or P99 is adverse.

| Workload | Throughput | CPU | P99 | Qualification |
| --- | ---: | ---: | ---: | --- |
| GET | +3.66% | -2.25% | -1.76% | CPU change does not exceed the -3.85% A/A control. |
| SET | +5.72% | +3.02% | -0.30% | CPU is adverse. |
| MGET | -2.78% | +0.66% | +2.21% | Throughput and P99 adverse in 5/6 pairs; PSS +1.18%. |
| Mixed | +6.25% | -4.42% | -1.88% | Only this ordinary workload exceeds A/A on both throughput and CPU. |
| 4 KiB | +0.02% | -4.21% | -1.01% | Additional control; not a second qualifying ordinary workload. |

- Decision: HOLD for adoption. Only 1/4 ordinary workloads meets the joint throughput/CPU criterion, below the predeclared 3/4 requirement. The parent 8/8 and candidate 8/8 std-only behavior results and the observed 24 B to 16 B wrapper layouts remain valid within their stated target/profile; they do not establish an end-to-end performance improvement.
- Next: stop expanding this leaf or stacking it with other candidates. Retain the isolated source and evidence; no PR integration or further performance work is authorized by this screen. No dedicated ensure guard, H tracking/effects or C dispatch changes are included.

# A: observation database representation

- Parent: `cfaf6c867e0e028d41073157a6657a5a4297c06f`; parent tree: `b026b898a9700db7d98581e16accf351604a2741`.
- Product scope: only `crates/nazo-state-server/src/diagnostics.rs`; SHA256 `fb8c1b53d7d26336185e3670cb0de748dd1e609b57e4b30315f07134f8efd790`.
- Candidate: replace private `Active.database: Option<u64>` with `u64 + has_database: bool` and an Option getter. Keep the original usize key and ordinary bool fields.
- Rejected addition: NonNull key gave no further size reduction; Active already has a bool niche. No pointer representation change, unsafe, dereference, bitfield, explicit padding, or layout attribute is added.

## One standalone layout observation

Rust `1.100.0 (0ef1bc386 2026-11-09)`, x86_64-unknown-linux-gnu; CPU 8 under the shared heavy lock, 2026-12-12 04:18 UTC. The temporary std-only probe exactly copied the parent fields and compiled once. Values below are `sizeof Active / sizeof Option<Active>` in bytes; every alignof is 8.

| Variant | no-Lua | Lua |
| --- | ---: | ---: |
| Parent | 40 / 40 | 48 / 48 |
| Database word + bool | 32 / 32 | 40 / 40 |
| Also NonNull key | 32 / 32 | 40 / 40 |

Temporary receipt: `/workspace/scratch/4d4e8a4886fb/observation-layout-probe.json`; temporary source SHA256 `2806e158987a272d6035e37fdb58355e6a6aca1f85c45f30c0b4fa616908bd01`. This is a layout observation, not product execution, an instruction-count result, or a performance gate. No permanent layout test is added.

## Boundaries and next action

None is represented by has_database=false; every Some(u64), including zero and u64::MAX, uses has_database=true with the unchanged value. location updates both local fields before the existing single TLS publication. Key creation/comparison, Args storage, same-Args nested ownership, transaction/rejected/script flags, cancel, Scope/Children restoration, and unwind remain unchanged. Clock calls, monitor/statistics/reset behavior and public interfaces are untouched.

rustfmt and source diff checks passed. No Cargo, product test, benchmark, or push occurred. The default-build semantic and performance gates remain pending; neither this 8-byte reduction nor any independent leaf result signs adoption. Next: A runs the existing observation semantics controls and same-default comparison on the frozen source.

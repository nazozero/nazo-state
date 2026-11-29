# Measured semantic coverage, not an implied complete engine

The table records what the kernels actually implement. An unsupported combination
is an outstanding proof/implementation gate, not permission to weaken a comparison.
The first three rounds' broader mathematical statements remain scoped by their
own fixed sources. No candidate below is presented as a full Nazo-State replacement.

| Kernel family | Identity and value | Executed update / read contract | Concurrency | TTL / transactions / durability |
|---|---|---|---|---|
| #25 scalar seal | Fixed indexed u16, finite generation/no wrap; up to 65,535 visible rows | Point read/replace; read-only parallel and one writer versus readers of an unchanged parent | SC; fixed layout; serial writer, 1/2/4/8-worker scenarios where listed | Not implemented for native arbitrary values, TTL, arbitrary multi-key transaction or durability |
| #25 fixed group | Six arbitrary u16 XOR deltas, nine visible rows; four modeled 64B regions per group | One fixed group commit; word/line/fused policies and an RwLock control | Current timing is sequential; split-state proof/tests retain the restricted atomic-publication contract | No native lifetime, generation reuse, dynamic groups, TTL or persistence |
| #26 orbit family | Exact `(u64 residue, home bit)`, boxed non-Clone payloads; separate genuine inline 16/64/256-byte payloads | Borrowed lookup; complete remove/reinsert pair with all lookup/planning charged; explicit-home control | Sequential safe owning API | No concurrent relocation/borrow reclamation, TTL or transactions |
| #28 marked layout | Complete variable-length key and stable boxed non-Clone payload; q=3 class fixture | Finder, full-key plan, fixed cycle, continuous two-transfer churn; each case separately labeled | Sequential; no concurrent publication inferred from endpoints | Cycle is three sequential operations, not a transaction; no TTL/durability |
| Native control | Mutex/HashMap, complete owned keys and borrowed non-Clone values | Uniform/hot read, mixed in-place updates, clock-protected eligible TTL read, two-key mutation | One mutex supplies the declared protection | TTL deadlines remain in the future; no expiry/renewal/destruction or durable transaction experiment |
| Calibration | Equal byte strings, aligned load nodes, disjoint atomics, allocated native buffers | Key comparisons; dependency/independent streams; packed/padded atomic increments; allocate/initialize/drop | Atomic calibration uses 1/2/4/8 workers with checked logical affinity | No store-engine contract claimed |

## Executed axes and their limits

- Scalar sizes: 64, 4096 and 65535 rows; fixed group counts: 1, 256 and 4096.
- Orbit record counts: 4, 64, 1024 and 16384, corresponding to 1, 16, 256 and
  4096 four-cell blocks; native inline widths 16, 64 and 256.
- Marked record counts: 16, 256 and 4096; full exact keys of 8 and 128 bytes in
  the retained timing matrix. Common prefixes make exact comparison visible.
- Native map controls use 8/128-byte keys. The 32/1024-byte key cases belong to
  the separate exact-equality calibration, not a complete map benchmark.
- Allocation calibration payloads are 8/64/1024 bytes. Boxed orbit payload width
  changes pointee allocation; it does not turn handle moves into inline copies.
- Dependent/independent load controls use 64 through 1,048,576 64-byte nodes,
  up to 64 MiB of node storage. They are not named L1/L2/LLC/DRAM measurements:
  physical cache topology/residency is unavailable.
- Hot and mixed traces are present in native controls; every candidate does not
  inherit those axes. Parallel point-seal/control tests and atomic calibration
  reach eight visible logical CPUs; layout candidates remain sequential.
- CPU affinity is checked where workers are used. Physical NUMA placement,
  exclusive resources, named cache-level miss counts and coherence events are
  unverified/unavailable.

## Semantic expansion gates

Arbitrary-key/native lifetime requires full-key and ownership evidence, including
growth and exact negative queries. Multiwriter publication requires an admission
and visibility proof beyond disjoint logical update names. Exact TTL must include
expiration, renewal, protection-time clock semantics and destruction/retention.
Transactions require one atomic observable effect and panic-safe callback staging.
Durability requires stable complete recovery information before publication.

These are separate executable gates for an engine claim. A correct restricted
mathematical construction may pass its own stage now, and should be measured
early under its actual contract while those expansions are developed.

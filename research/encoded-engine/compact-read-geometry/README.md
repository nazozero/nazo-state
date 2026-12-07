# Compact row header placement and borrowed scalar reads

Decision: retain the frozen row layout. Changing the position of the four-byte header removes a measurable split-word condition. Six production-seeded rounds and ten equal-hash rounds do not establish a consistent reduction in lookup cost. No codec, hash, lookup policy, row width, ownership rule or public API change is proposed.

## Question and controls

The frozen implementation is `cf3dc2f5aebccfaf4fc9d3841f9d888a5c5d6603`. The historical native and byte controls are from `fa058c811984f910eafbca410b28c033d760a0de`. The repository's unmodified `research/encoded-engine/embedded.rs` drives typed u64/u64, raw8, mixed 8/48/64/128/4096 B and heap-resident account record operations. Its fixed permutation visits all keys, and its assertions check every result. Typed reads convert the complete little-endian value. Heap field decoding and explicit eight-byte projection have separate timing phases. Each phase reports elapsed time, thread CPU from /proc/self/schedstat, process PSS and latency samples on one operation in 256.

A factorial intervention changes only three lines of the private `Short<N>` layout declaration. The original field order puts the header before the inline key and value. The tail variant puts the four-byte header after its complete fixed array. `head8` makes the head layout C-ordered and 8-byte aligned, `tail4` uses C order with the existing 4-byte type alignment, and `tail8` combines C tail order with 8-byte alignment. In all four arms rustc reports 24/40/56-byte rows for N=20/36/52. The intervention has no specialized access path for eight-byte data.

## Address observations

262,144 distinct eight-byte keys and eight-byte values were inserted and read through a one-shard public ByteStore per arm. The callback verifies every value and measures its actual pointer. Verified compiler offsets locate the contiguous stored key and u32 header relative to this pointer. Columns count byte spans; hardware cache misses or retired instructions were not available in this test.

| Arm | Unaligned 8 B values | 8 B keys spanning two 64 B lines | 8 B values spanning two lines | Key, value and header spanning two lines |
|---|---:|---:|---:|---:|
| Frozen | 262,144 | 32,818 | 32,830 | 65,648 |
| Head, align 8 | 262,144 | 32,949 | 32,682 | 65,631 |
| Tail, align 4 | 0 | 0 | 0 | 65,418 |
| Tail, align 8 | 0 | 0 | 0 | 65,558 |

For an 8-byte-aligned bucket base, 24-byte stride visits all eight 8-byte offsets modulo 64. In the head layout the key starts at bucket+4 and the value at bucket+12. Each 8-byte word spans a line boundary for one residue. In the tail layout the key and value start at +0 and +8. At residues 48 and 56 the header, key and value still touch two lines in both layouts, as the physical counts confirm. Removing the split-word condition does not imply a reduction in the total number of cache lines touched on a complete hit.

## Measurement

The four production-layout arms, a second invocation of the identical frozen ELF, and historical main ran in six order-balanced rotations. Each arm ran all four workload shapes in a fresh process, 144 processes and 396 phases. The supplementary equal-seed study rebuilt the four physical layouts with a constructor-only diagnostic change: a different explicit ahash seed is shared by all arms in a round. All public reads, writes, hashing operations, maps and typed operations after construction are the same as in the frozen source. Ten order-balanced rotations include a second invocation of the seed-frozen ELF, with typed and raw8 in 100 processes and 250 phases. Baseline and each variant use equal ordered keys and equal seed inputs within these pairs. Seeded data are for physical attribution only. A separate heap control compiles the ordinary driver with projection enabled, eight rotations, four arms, 32 processes and 128 phases. Each process is pinned to virtual CPU 6 on the same AMD EPYC 9V74 environment. The seed table records each round explicitly.

Each quoted ratio is the median of paired elapsed wall times (numerator / reference) across complete rounds. A count of faster pairs is a sign count. Independent processes have independent address placement and changing host load. The duplicate frozen process is an empirical noise control. Distinct variants have verified distinct ELF SHA-256s. All put, read, copied-result and take phases, CPU, PSS and sampled P95/P99/P99.9 are preserved in the evidence archive.

| Ratio to frozen | Million typed hit, production seeds | Raw8 hit, production seeds | Mixed hit, production seeds | Million typed hit, equal seeds | Raw8 hit, equal seeds |
|---|---:|---:|---:|---:|---:|
| Head, align 8 | 1.224 (2/6) | 0.970 (3/6) | 0.850 (4/6) | 0.978 (6/10) | 0.940 (6/10) |
| Tail, align 4 | 1.386 (2/6) | 0.832 (5/6) | 0.964 (3/6) | 0.920 (8/10) | 0.970 (6/10) |
| Tail, align 8 | 0.991 (3/6) | 0.744 (4/6) | 1.356 (2/6) | 0.899 (6/10) | 1.037 (5/10) |
| Identical frozen ELF | 0.966 (3/6) | 0.768 (5/6) | 1.106 (2/6) | 0.961 (7/10) | 0.986 (5/10) |

Production-seeded tail4/frozen typed-hit CPU was 1.386x, and tail8/frozen mixed-hit CPU was 1.342x. Candidate heap PSS changes were below one percent for these workloads. Tail8/frozen on the explicit heap record projection was 1.014x wall and 1.000x CPU (3/8 wall wins), consistent with its unchanged heap lookup. Frozen/main on this explicit projection was 1.235x wall, 1.020x CPU, 0.927x PSS (2/8 wall wins). The ordinary typed record field (including account decode) in the first panel was 1.761x wall versus main (0/6 wins).

In this host sample, frozen/main for million-key typed hits was 0.797x wall, 0.810x CPU and 0.639x PSS. Hosted qualification on the same frozen source recorded 1.282x typed wall and 0.637x PSS versus main. The sign difference and the local raw8 duplicate-frozen median of 0.768x preclude extrapolating one host's timing to the production adoption claim. Allocation footprint is much more reproducible here.

## Equal-hash, single-process confirmation

A final diagnostic keeps three 1,048,576-row stores resident in one process: original, tail4 and a second original with the same compiled code. All use identical per-process hash seeds and insertion order. Six processes rotate allocation and visit order. For each of the six stages per process each arm warms itself with one full permutation before two measured passes. Only the outer arm selection is dynamically dispatched. The ordinary typed borrowed read inside the loop checks the decoded u64 and the pass checksum. Arm 1 is tail4 and arm 2 the duplicate original. This steady-state experiment shares a process and is separate from the fresh-process full lifecycle controls.

| Equal-hash, shared process | Pooled paired wall | Faster stages | Pooled paired thread CPU | CPU wins |
|---|---:|---:|---:|---:|
| Tail4 / frozen | 1.00784x | 18/36 | 1.01055x | 17/36 |
| Second frozen / frozen | 0.99369x | 18/36 | 1.00002x | 17/36 |

Tail4's per-process paired wall medians ranged from 0.933x to 1.210x. The duplicate-frozen sample ranged from 0.866x to 1.183x. The changed physical layout has no reproducible advantage over the unchanged row in this higher-control experiment. This rejects promoting header placement or alignment alone as the remedy for the outstanding production-scale read cost. It does not establish the remaining causes of that cost.

## Replay and scope

The compressed evidence holds compiler and binary identities, the three source patches, geometry probe, compiled type layouts, all raw rows and phase summaries, replay scripts and the constructor-only deterministic seed change. Run `sh replay.sh /path/to/nazo-state /path/to/new-scratch` on x86-64 Linux with Rust 1.100, Python 3, git, patch, taskset, the two commit objects and Cargo dependency access. Set `NS_LAYOUT_CPU` to a permitted CPU if CPU 6 is unavailable. `NS_LAYOUT_DEPS` may point to an already compiled compatible release dependency directory. The first three panels contain 276 independent processes, 774 measured phases and 1,036,517,376 checked operations in the standard driver. The within-process confirmation adds six independent processes and 108 measured phases. Geometry is a separate untimed four-process probe. All results are memory-mode studies; the representation is private and the experiment changes no stored file or TCP bytes.

# Round-six control and measurement review

Reviewer: the separate `/root/controls` agent. The reviewer is designing the
measurement contract and runner and is not an authorship-independent reviewer
of those two artifacts. Prototype implementation remains with the main agent.
This is a research cross-check, not authorization to merge `main`.

## Updated objective: minimum necessary cost

The user clarified during implementation that best performance and the lowest
necessary computation take priority; originality is optional. Ordinary native
non-`Clone` values may move when no borrow exists. Permanent address stability
is an additional contract, not a default prerequisite. The first campaign
therefore includes `swiss_hashmap` (inline key/value, no cached full hash),
`swiss_inline` (inline cached-hash record), and `baseline_inline` alongside the
stable-address candidates and controls. No Box/arena cost is imposed on the
ordinary-native tier. Every raw row records `stable_address`.

For 32-byte values with u64 keys, the lean stable-native Swiss object requests
48 bytes, the matched object requests 56 bytes, and the candidate allocator
uses a 64-byte stride. These are distinct requested-storage geometries. The
candidate reserves directory entries initially and charges slab allocation on
first insertion. Its shrink releases directory space while retaining native
slabs at their historical high-water mark. Report arena and directory bytes
separately; address encoding does not make those costs disappear.

If the complete colored route loses to the simplest controls, preserve that
result and stop elaborating it merely for originality. The short first plan
uses u64 populations 256, 16,384, and 262,144, while long-key/full-collision
correctness tests remain compulsory. Long-key and adversarial timing are a
follow-up only if a concrete result needs that distinction.

## What is inherited, without repeating the fifth round

The frozen fifth-round R4 source is
`b2d44bb17dd83dab6396c24504306b1cb71eec11`. Its accepted C3 measurements bind
R3 `e3044069ffa13af9d0ee42740cb25db460f3d146`. The pointer-controller
implementation, grouped-count local experiment, and retained-window split
campaign are completed evidence, not a round-six to-do list. The new campaign
must time a new eliminated observation/dependency or update operation.

The C3 evidence showed equal candidate counts after a split but materially
different wall times. Candidate-count equivalence is therefore an essential
causal observation, not a proxy for elapsed cost. The old aggregate tile-copy
artifact was corrected uniformly before C3. Reintroducing that artifact into
one new control would invalidate attribution to the new mathematical rule.

## Required controls and semantic tiers

| Control | Role | Required implementation |
|---|---|---|
| Same-layout explicit | Isolate the new representation/repair rule | Identical node fields, allocation, table shape, occupancy and capacity schedule; explicit state may use already available padding; scalar/SIMD decode equally optimized |
| Native Swiss lean | Strong complete sequential dictionary | `hashbrown 0.17.2::HashTable<Box<Node<K,V>>>`; cached full hash, full `Eq`; `Entry` inserts allocate only on absence and replace values in the existing Box |
| Native Swiss matched | Isolate native-node geometry when the candidate adds fields | Same native node size/fields as the candidate, including candidate-only links; report separately from the stronger lean control |
| Nazo baseline | Existing engine API reference | Root `nazo_state::Store<K, V, S>` at the inherited baseline, unchanged; report lock/TTL/multi-operation features rather than claiming identical functionality |

For stable-address native payloads, use `Store<K, Box<Value>, S>` as a marked
baseline adaptation. This preserves the address of the stored payload across
unrelated operations; the root store itself makes no stable inline-value
address promise. Replacing an existing boxed value changes its address unless
an explicit in-place update adapter is used and charged. Alternatively an
inline baseline can be reported as an API reference outside the native-address
causal tier. It must never be silently relabeled as equal semantics.

Baseline's public API provides `with_hasher_and_shards`, `read(key, closure)`,
`insert`, `remove`, and `resident_len`. It has no public `reserve` or
`shrink_to_fit`. Those phases are **not applicable**, not zero-cost operations.
The standard baseline defaults to 256 shards. A one-shard baseline reduces
small-table directory overhead but must have its own label. A candidate's
unlocked borrow and baseline's locked closure cannot establish a concurrency
algorithm advantage. If concurrency is later measured, use matching external
lock/publication mechanisms in an additional clearly identified tier.

## Short useful campaign

Start with native values without TTL, sequential access, and a shared explicit
hasher. Use small/cache-resident and larger working sets, then 64-byte owned
keys with a long common prefix. Complete phases are reserved construction,
independent hits, independent misses, dependent hits, sustained remove/new-key
insert pairs, growth from empty, one expansion and post-expansion reads,
large deletion followed by shrink and post-shrink reads. A phase requiring an
unsupported baseline API is omitted only through a declared capability matrix.

A forced-full-hash-collision case belongs to correctness and to a separately
labeled small adversarial timing case. Do not scale its intentionally
quadratic all-keys workload to the normal large-key campaign. Equal hash
values still require full-key equality in every candidate/control. A timeout
or poor result is retained and does not count as a completed accepted matrix.

Freeze all controls together before the first timing process. Rotate their
process order cyclically; with `m` controls, `m` rounds gives each every ordinal
position. Use the same key universe, permutation and seed for a matched round.
A round may change its seed only if every control in that round receives it.
A warmed sequential loop and a dependent chain are separate scenarios.

Each returned value contributes to an observed checksum. Hit and miss
universes must be disjoint by construction; a masked hash is not a unique-key
generator. Churn replaces the entire live set repeatedly with previously
unused keys. Allocate incoming owned key material outside the clock; include
node allocation, destruction, movement, comparison and all internal growth
inside the operation. Churn's unit is a delete/insert **pair**. Capacity,
occupancy, overflow, object bytes and directory bytes are reported independently;
requested allocation bytes do not measure RSS/PSS or cache misses.

## Correctness gates before timing

1. Differential operation traces against a simple exact reference map, including
   non-power-of-two live populations, repeated absent deletes, replacements,
   empty states and alternating growth/shrink.
2. Distinct arbitrary keys with identical complete hash values. Include long
   keys sharing every byte except the last and keys with empty byte strings.
3. Non-`Clone` payloads whose identities and destructor counts are tracked;
   stable native addresses for surviving identities across update of other
   keys, rehash, shrink and continued churn.
4. Exact equality of the full final resident set, not only length and a sum.
5. Panic-capable user `Hash`/`Eq` callbacks if the prototype claims unwind safety;
   otherwise document the scoped assumption rather than silently weakening it.

## Physical and statistical scope

The inherited virtualized environment exposed a 64-byte line but no usable
hardware PMU. A fresh environment record is needed for this campaign. CPUID
labels and logical CPU affinity do not prove cache exclusivity. Static
assembly can establish that a dependency or large copy instruction exists;
it cannot establish the retired count or wall-time contribution without
additional measurement.

Keep every retained round, its source/binary/raw hashes and failed outcomes.
The primary summary is median and range of complete-run averages. If batch
averages are included, call them batch averages. They are not individual
request P95/P99/P99.9. A single full reserve/shrink event has no latency
distribution. Explicitly retain both total event time and any derived
ns/resident normalization. Time cleanup where it is part of the operation;
report final table destruction separately if measured.

## Concrete callable paths

- Toolchain: `/home/agent/.cargo/bin/cargo +1.100.0` and
  `/home/agent/.cargo/bin/rustc +1.100.0`. The default shell PATH need not
  include either executable.
- Baseline: `src/store.rs`; public exports: `src/lib.rs`.
- Mature-control usage: inherited
  `research/identity-projection-round5/prototype/src/bin/bench.rs`.
- Historical source/data acceptance contract:
  `research/identity-projection-round5/measurement/METHOD.md`.

No performance campaign was executed by this reviewer.

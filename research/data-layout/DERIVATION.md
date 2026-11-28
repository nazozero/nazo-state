# First-principles derivation and frozen hypotheses

## Semantic units

The production baseline is a native generic map: exact `Eq` keys, borrowed values, atomic single-key changes, exclusive monotonic TTL deadlines, multi-key isolation, callback-panic staging and optional synchronous durable publication. A single-thread dictionary is a component experiment, **not** an equivalent engine. No dictionary-only speedup implies TTL, concurrency, transactions or persistence performance.

First screen: exact `u64 -> u64` dictionary with insert returning prior value, missing-aware reads, remove returning owned value, all 2^64 key identities including zero/max, and growth. The rank-layout prototype should additionally preserve arbitrary native payload ownership; fixed-size residue pages are deliberately specialized. Separate engine controls use exactly the fixed baseline and unchanged Kevy/Valkey semantics.

## Representation and physical costs

For n exact keys from universe U and arbitrary b-bit values, a representation needs at least `log2 binomial(U,n) + n*b` bits (excluding externally retained keys). For sparse sets, the key term per item approaches `log2(U/n) + log2(e)`; this is an information bound, not proof of a fast dynamic representation. Any reduction must pay for identity, occupancy, addressing, mutation state and slack somewhere.

Native Rust payload alignment imposes padding. `size_of` and actual capacity matter, not nominal field sums. Zero-copy reads can borrow payloads but cannot make necessary identity or deadline checks disappear. Native `u64` and boxed/dynamic values have different dependency chains and are separate cases.

A cache line is a transfer unit, not a fixed lookup-time unit. Independent misses overlap; dependent address loads do not necessarily do so. We will measure wall time and allocated/reserved bytes; hardware PMU counters are unavailable here, so cache-miss claims remain hypotheses. CPU affinity does not establish exclusive hardware ownership.

Baseline records retain a 64-bit cached hash in addition to the key and TTL. Eliminating it is only valid if rehash/resize can reconstruct routing without losing generic exact equality or incurring unacceptable work. Comparing a no-TTL specialized page against this record without a same-semantics control would conflate representation and feature costs.

## H1: address-residue pages

Let f be a bijection on 64-bit integers. For `B=2^p` pages, `home = f(k) mod B`, `q=f(k)>>p`. Then `(home,q)` uniquely determines k. For p>=8, q fits 56 bits. Four 7-byte q values, four 8-byte native values and four header bytes occupy 64 bytes. A lookup reconstructs the same home/q and tests exact residue equality among occupied lanes; this is not a probabilistic fingerprint.

Overflow is essential. Four lanes do not guarantee four-key capacity for each bucket even when globally sparse. With uniform placement and mean lambda=4*alpha keys/page, the Poisson approximation gives overflow fraction `E[max(X-4,0)]/lambda`; verify empirically, do not pretend uniformity under adversarial chosen keys. A separate exact overflow table preserves total map semantics. Its allocation and accesses count.

Resize can reconstruct the mapped 64-bit identity as `(q<<p)|home` and repartition without rehashing user payloads; values move, therefore outstanding borrows require exclusion. The safe prototype's `&mut self` enforces it. Peak old+new memory and O(n) growth time remain, not magically constant.

Prior-art expectation: quotienting and bucket packing. Potential outcome is rejection as already known even if fast.

## H2: paired vacancy borrowing

Use partner `home XOR 1`. A slot records whether its logical home is its physical page or its partner. Its residue plus physical page and one ownership bit uniquely recovers the original mapped identity. A query checks only slots owned by its home, in the home page and then the partner. Overflow remains exact and mandatory. Deletion must clear occupancy/ownership and must not allow a duplicate to be inserted ahead of an existing overflow entry.

A two-page group has eight lanes. Under uniform placement, pooled overflow is governed by `E[max(Poisson(8*alpha)-8,0)]/(8*alpha)`, but queries can touch two lines, and hot pages become coupled. This is not a new two-choice theorem: compare with bucketized cuckoo/quotient dictionaries and Iceberg before claiming novelty.

## H3: rank-addressed dense payloads

Partition keys by a fixed prefix of a bijective mapping. Keep each page's entries ordered by a routing discriminator. A bitmap identifies nonempty logical groups; `popcount(bitmap before group)` locates its descriptor, while packed native values have no per-value allocation. Dense insertion/deletion shifts suffixes; rank updates and page slack have a physical cost. A prototype must charge vector capacity and object headers, preserve exact keys and arbitrary V, and compare at equal workload. A hit that first loads a page pointer and then its payload has a dependency absent from a direct page.

This is likely established blocked/radix/rank dictionary territory; any incremental contribution needs a precise distinction from it. No automatic originality claim.

## H4: metadata-free relocation — counterexample target

If two homes a!=b have equal residue q, then moving both into the same physical candidate set while retaining only q loses the distinction between `(a,q)` and `(b,q)`. A physical position cannot identify both origin choices without an injective placement invariant or additional state. A lookup which tests only q can return the wrong value. Store the ownership choice, preserve the full identity, or prove a stronger placement restriction; global load-factor assumptions cannot restore lost identity.

## Acceptance gates

Correctness first, then median and per-trial repeatability over multiple sizes, hit/miss/mixed updates, occupancy, collision distributions and growth. Retain only results that survive exact-semantic comparison. A faster specialized hit path does not establish broad engine superiority, adversarial protection, or originality. Unsupported candidates are rejected with their witness and next discriminating experiment.

## H1b ablation frozen before measurements: full-word certificates

The p address bits also free state bits in a full 64-bit residual word. At p>=2, encode `code=(q<<2)|2|owner`; zero is vacant. Four 8-byte codes and four 8-byte values fill exactly one 64-byte line without an extra header. q=0 remains occupied because bit1 is set. `(physical page XOR owner, code>>2)` reconstructs the mapped identity. This removes the 7-byte unpack and separate occupancy test, while preserving the same allocation, overflow and pairing policies. We keep the >=256-page floor for both layouts to isolate this choice in the first matrix. It is an explicit quotienting layout ablation, not a novelty claim.

Prediction: packed bits can cost more instructions than they save traffic when both representations already fit one cache line. Test full-word vs seven-byte certificates before blaming the abstract bucket mechanism. No SIMD intrinsics or unsafe loads are assumed.

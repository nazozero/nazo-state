# Prior art and claim boundaries

Read 2026-11-29. These are primary sources. A small literature check cannot
establish worldwide priority. The original finite family is credited to #26;
exact identity decoration and the marked-request model are credited to #28.

| Source | What it already supplies | Consequence for this work |
| --- | --- | --- |
| [Franceschini and Grossi, Optimal Cache-Oblivious Implicit Dictionaries](https://pages.di.unipi.it/grossi/PAPERS/icalp03.pdf), especially Sections 1–2 | Implicit dictionaries encode information using key permutations; the paper obtains logarithmic operations and cache-oblivious transfer bounds in its comparison/array model. | Permutation encoding and combining implicitness with cache locality are not new claims here. |
| [Franceschini and Grossi, Optimal Implicit Dictionaries over Unbounded Universes](https://pages.di.unipi.it/grossi/PAPERS/jfit.pdf), Section 2.1 | A bit can be encoded by the relative order of two distinct keys. | The regional certificate does not invent pair-order bits; its closed variable-occupancy controller and measured role are the bounded project contribution. |
| [Brodal, Kejlberg-Rasmussen and Truelsen, A Cache-Oblivious Implicit Dictionary with the Working Set Property](https://cs.au.dk/~gerth/papers/isaac10implicit.pdf) | A dynamic implicit dictionary with the working-set property and cache-oblivious analysis. | An implicit state is not automatically restricted to the particular dense ordered-product obstruction in #26. |
| [Blandford and Blelloch, Compact Dictionaries for Variable-Length Keys and Data](https://www.cs.cmu.edu/~guyb/papers/BB07.pdf), quotienting discussion | Bucket location can encode part of a key; quotient and bucket can reconstruct identity under the declared injective mapping. | Splitting an integer into quotient/remainder, or recovering bits from placement, is established prior art. |
| [Bender et al., Iceberg Hashing](https://arxiv.org/abs/2109.04548) | Stable placement between resizes, cache/space-efficiency results, and waterfall addressing. | Stability and low associativity are established goals; our Box address stability also charges indirection and allocation. No implementation comparison against Iceberg is claimed. |
| [Abseil Swiss table design notes](https://abseil.io/about/design/swisstables) | SIMD filtering of groups of control bytes, exact-key comparison and probing. | The hashbrown baseline is a serious hardware control; counting four scalar candidates against sixteen filtered candidates is not a fair cost model. |
| [Meta F14 design](https://engineering.fb.com/2019/04/25/developer-tools/f14/) | Chunk-based SIMD probing, overflow accounting and stable-node/value layouts. | Group routing, continuation/overflow information and node ownership are known mechanisms, not the originality of the prototype. |
| [Intel architecture and optimization manuals](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html) | Architecture, instructions, cache/coherence and performance-monitoring interfaces. | Logical probe counts do not measure execution time; unavailable PMU events must not be filled with estimates labelled as measurements. |
| [Powers et al., Mesh, PLDI 2019](https://people.cs.umass.edu/~mcgregor/papers/19-pldi.pdf) | Compatible page contents can share backing while native virtual addresses remain stable; a same-offset survivor pattern obstructs such meshing. | Stable virtual addresses alone do not prove a distinct resident-frame lower bound. The project's restricted page proof and alias counterexample are model clarification, not a new global allocator theorem. |

## What is actually new in this repository round

The claimed contributions are bounded to this research line: the explicit
identity/region-metric and line-set shortcut theorems under their stated model;
the weighted and metric-finder counterexamples; executable compilation of the
79-state physical family into cache-line owning descriptors and checked local
plans; the implicit-family × continuation-bit construction; the proof that
its hash-origin information can be unnecessary with a stored full key; and the
subsequent exact-word and query-specific decoder experiments.

Table compilation, constant-sized truth tables, transport path shortcuts,
triangle inequality and bit extraction are standard tools. Neither their use
nor a new benchmark variant establishes a new general data-structure algorithm.
The global routing fixture remains conventional, with linear worst-case probes
and charged route-counter updates. No result here proves that arbitrary key
placement falls into the fixed q classes required by the metric theorem.

For arbitrary-length keys, native objects and TTL, the generic prototype keeps
full key identity and owns each value exactly once. It is an experimental
embedding, not a proof of compression, zero allocation, complete lifecycle
management or production concurrency. Exact integer specialization must not be
reported as an arbitrary-key performance result.

# Fixed RustSec dependency review

This is a direct review of the official RustSec advisory database and the two
lockfiles. It is **not output from `cargo audit`**. It checks all crate advisories
at one fixed database revision; it does not claim absence of unknown bugs,
malicious package content, or a reachable exploit in the previous engine.

## Inputs and executed method

- Official database: https://github.com/RustSec/advisory-db
- Git commit: `05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc`.
- Commit timestamp: `2026-11-29T23:07:58+01:00` (22:07:58 UTC).
- The fresh shallow clone was clean. All **1,570** `crates/*/*.md` files were
  parsed as TOML front matter; parse failures are not silently skipped.
- F9 lock SHA256: `75212611e1156262b124f99c60b5f088cf32aed03e522d9b15d91f25168ec980`.
- Final lock SHA256: `ceccdf6ae1122838fd7bb7b36bf5fdcaad9171b310705976b171238dcecd1783`.
- Range decisions use the real Rust `semver` **1.0.28**
  `VersionReq::matches`, compiled with Rust **1.100.0**. They are not approximate
  string comparisons. The advisory TOML parser is Python 3.12 `tomllib`.
- All **92** patched/unaffected/affected-function requirements are retained in
  [rustsec-queries.tsv](rustsec-queries.tsv) with their actual
  [outputs](rustsec-answers.tsv). Query IDs map to the detailed JSON records.
- [rustsec-lock-review.json](rustsec-lock-review.json) contains both complete
  dependency inventories with registry checksums, every matching package-name
  advisory's metadata, source hashes, range results, exclusions and limits.
- The exact small [Rust matcher](rustsec-matcher.rs) and
  [Python driver](rustsec-review-driver.py) are retained. No full advisory DB,
  compiled tool, vendored crate or benchmark artifact is added to this repo.

Package-level matching excludes a version only when it satisfies a patched or
unaffected range, or when the advisory is withdrawn. A narrower function range
is recorded independently and does not silently suppress a package warning.

## Before and after

| Metric | F9 lock | Final lock |
| --- | ---: | ---: |
| Registry package versions | 35 | 25 |
| Package/advisory pairs with matching names | 22 | 7 |
| Active package-version advisory matches | 10 | 0 |
| Withdrawn advisory pairs | 1 | 0 |
| Other pairs covered by patched/unaffected ranges | 11 | 7 |

The manifest change disables only postcard's default features and retains
`use-std`. The lock removes ten package versions without adding or upgrading
any package. Removed: atomic-polyfill 1.0.3, byteorder 1.5.0, critical-section
1.2.0, hash32 0.2.1, heapless 0.7.17, lock_api 0.4.14, rustc_version 0.4.1,
semver 1.0.28, spin 0.9.9 and stable_deref_trait 1.2.1.

### Original active advisory matches

All entries below are unwithdrawn at the fixed database commit. The nine
heapless entries are classified by RustSec as `informational = "unsound"`;
that is not evidence that they are harmless. No exploit of Nazo-State was
demonstrated.

| Advisory | Original package | Function/issue scope in database |
| --- | --- | --- |
| RUSTSEC-2023-0089 | atomic-polyfill 1.0.3 | Unmaintained; no patched versions |
| RUSTSEC-2026-0574 | heapless 0.7.17 | `FindMutView::pop`, `<0.9.4` |
| RUSTSEC-2026-0575 | heapless 0.7.17 | `Spsc::peek`, `<0.9.4` |
| RUSTSEC-2026-0576 | heapless 0.7.17 | `IndexMap::truncate`, `<0.9.4` |
| RUSTSEC-2026-0577 | heapless 0.7.17 | Panic safety in Deque/HistoryBuf/IndexMap/IntoIter destruction and mutation; exact ranges retained in JSON |
| RUSTSEC-2026-0578 | heapless 0.7.17 | `SortedLinkedList::zeroize`, `<0.9.4` |
| RUSTSEC-2026-0579 | heapless 0.7.17 | Package range matches; `Deque::try_from` function range `>=0.9.2,<0.9.4` **does not** match 0.7.17 |
| RUSTSEC-2026-0580 | heapless 0.7.17 | Pool/treiber-stack concurrency; `<0.9.4`, with legacy pool `<0.8.0` |
| RUSTSEC-2026-0581 | heapless 0.7.17 | `Deque::make_contiguous`, `<0.9.4` |
| RUSTSEC-2026-0582 | heapless 0.7.17 | `IndexMap::insert`, `<0.9.4` |

The raw records are immutable source files under
`https://github.com/RustSec/advisory-db/blob/05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc/crates/`;
each JSON record includes the remaining package/file path and SHA256.

The original spin unmaintained advisory RUSTSEC-2019-0031 was withdrawn on
2020-10-08, and is excluded. Its `unaffected >=0` metadata is preserved too.

### Every final matching package-name advisory

| Final package | Advisory | Matching patched range |
| --- | --- | --- |
| hashbrown 0.17.2 | RUSTSEC-2024-0402 | `>=0.15.1` |
| lock_api 0.5.0 | RUSTSEC-2020-0070 | `>=0.4.2` |
| smallvec 1.16.6 | RUSTSEC-2018-0003 | `>=0.6.3` |
| smallvec 1.16.6 | RUSTSEC-2018-0018 | `>=0.6.13` |
| smallvec 1.16.6 | RUSTSEC-2019-0009 | `>=0.6.10` |
| smallvec 1.16.6 | RUSTSEC-2019-0012 | `>=0.6.10` |
| smallvec 1.16.6 | RUSTSEC-2021-0003 | `>=1.6.1` |

The other 22 locked registry package versions have no package-name advisory in
this database snapshot. Their names, versions and checksums are recorded under
`lock_packages.after`; this includes target-specific and optional packages in
the lockfile, not just the current Linux binary's linked code.

## Why deleting the optional dependency is sufficient here

Actual feature graphs are retained as
[before](rustsec-features-before-x86.txt),
[after](rustsec-features-after-x86.txt), and the original
[all-target atomic-polyfill chain](rustsec-atomic-before-all-targets.txt).

Original chain:
`nazo-state persistence → postcard default → heapless-cas → heapless 0.7.17`.
The atomic-polyfill dependency is target-specific; its lockfile warning is not
a claim that it executed on x86_64. Postcard's registry manifest declares
`default = ["heapless-cas"]` separately from `use-std = ["serde/std", "alloc"]`.

Nazo-State's production references are `postcard::to_stdvec`,
`postcard::take_from_bytes` and the error type. The installed, checksummed
postcard 1.2.0 source shows `to_stdvec` forwards to the allocator-backed Vec
serializer, and `take_from_bytes` deserializes a byte slice. These engine calls
do not require heapless APIs. No listed affected function was identified on
those paths in this source review; that is a scoped observation, not a generic
whole-program reachability proof.

`default-features = false` removes the unused chain, keeps postcard 1.2.0 and
its std serialization route, and does not introduce a replacement collection.
An embedding application's feature unification or own dependencies can
reintroduce heapless and must be audited against its own final lockfile.

## Independent reproduction

Fetch the official database at the exact commit above. The driver accepts
explicit paths, so it does not need the author's original workspace layout.
Build `rustsec-matcher.rs` in a disposable Rust project whose only dependency
is `semver = "=1.0.28"`; its registry checksum is
`8a7852d02fc848982e0c167ef163aaff9cd91dc640ba85e263cb1ce46fae51cd`.
Use Rust 1.100.0. First replay the stored queries and byte-compare the results:

```bash
/path/to/rustsec-matcher < rustsec-queries.tsv > replay.tsv
cmp rustsec-answers.tsv replay.tsv
```

Then run the complete TOML/lock scan with the old F9 lock and final lock:

```bash
python3 rustsec-review-driver.py \
  --database /path/to/fixed-advisory-db \
  --before-lock /path/to/F9/Cargo.lock \
  --after-lock /path/to/final/Cargo.lock \
  --matcher /path/to/rustsec-matcher \
  --matcher-source /path/to/rustsec-matcher.rs \
  --output-dir /path/to/new-receipts
```

The new timestamp and local paths may differ; database commit, lock/source
hashes, 92 query decisions and counts must agree. Preserve the final engine's
lockfile; the small matcher is built separately and does not add semver back
to the engine. F9's original lock can be recovered from its pinned source
bundle; the SHA above must match before calling it the before input.

## Explicit exclusions

This check did not query crates.io yanked status, validate registry signatures
or external supply-chain provenance, inspect OS/C-library advisories, prove
dynamic reachability, or run an exploit. Compiler/std advisories are outside
this crate-dependency scan. It cannot find undisclosed issues or advisories
published after the fixed database revision. These limits must accompany any
claim of zero active package-version matches in this snapshot.

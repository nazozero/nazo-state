# Security and dependency reproducibility review

Scope: the convergence candidate's public API, source, lockfiles and trust
boundaries, read on 2026-11-30. This supplements CORE_AUDIT.md and the separate
journal/crash review. It is not a current-CVE clearance or a whole-dependency
unsafe-code audit.

## Findings

No new production patch is proposed by this review. The existing security model
must remain explicit; stronger guarantees must not be inferred from a clean test
run or from the crate's safe-Rust boundary.

| Property | Source-backed conclusion |
| --- | --- |
| Default hashing | `Store` defaults and constructors use `RandomState` (`src/store.rs:160-184`); full equality accompanies table lookup. The default is not replaced by the experimental deterministic/hash-shortening variants. Caller-supplied hashers remain an explicit trust-model choice (`store.rs:192`). |
| Unsafe boundary | `src/lib.rs:17` has `#![forbid(unsafe_code)]`; production source contains no unsafe blocks. This applies to this crate, not hashbrown, parking_lot, serialization dependencies, the standard library, or acceptance harnesses' libc probes. It does not establish absence of logic bugs or all transitive vulnerabilities. |
| Native caller contract | Hash/Eq must obey collection identity contracts; callbacks, Hash/Eq and destructors must not re-enter; Hash/Eq/Drop may not panic. Callback staging rollback excludes side effects and writes through external aliases/interior mutability (`docs/semantics.md`, Visibility and ownership). No executable untrusted callback sandbox is supplied. |
| Memory resource control | Entry count and value sizes are not admission-limited by the engine. Large caller-supplied values, capacities, declared transaction sizes, and indefinitely retained expired residents can consume memory. Sweep is explicit; it is not a wall-time budget. Host admission/maintenance policy owns these bounds. Randomized hashing does not itself bound allocation. |
| Directory ownership | Journal uses a separate locked inode across WAL replacement; paths are canonicalized and cooperating writer ownership is checked. Directory entries are opened through normal filesystem path APIs, without protection against a malicious owner replacing `.lock`, `state.wal`, or `checkpoint.tmp`. The directory, its ancestors and cooperating processes must be controlled by the host. |
| Journal integrity | Magic/version, length complement and CRC detect supported corruption cases. CRC is not authentication; data is neither encrypted nor authenticated. The record layout does not make an adversary-controlled journal a supported input. |
| Recovery allocation | `recover` ensures a frame's declared length fits within the actual complete file and the address space, then resizes a buffer. It has no independent maximum frame/value allocation policy; a large complete record and custom deserializer can allocate substantially. Trusted schema and journal are required. |
| Serializer trust | Serialize/Deserialize implementations are application code. Serialization must not mutate stored values or re-enter the store; decoding must use the same schema on reopen. A codec error before append does not poison an untouched journal. This is separate from an I/O error after an append/checkpoint has begun. |
| Failure poison | Journal marks itself poisoned before append/checkpoint I/O and only clears after success. Committer publishes a failed flag, clears pending writes and wakes waiters on error or leadership unwind (`src/commit.rs`). Reopening is required. An errored operation may have reached storage; it is not guaranteed absent. Concurrent failure can occur after an API's final health check. |
| Recovery guarantees | Successful mutations wait for sync before publication/acknowledgment. Process-kill tests are not physical power-loss tests; operating-system/device guarantees remain conditions of the durability contract. Cold directory-sync retry correction is separately reviewed/tested. |

## Dependencies and CVE freshness

The root lockfile records exact package versions and registry checksums. Direct
production dependencies are hashbrown 0.17.2 and parking_lot 0.13.0; optional
persistence adds crc32fast 1.5.6, serde 1.0.229 and postcard 1.2.0 in the current
lockfile. The declared version ranges in Cargo.toml are not substitutes for
`--locked` when reproducing the candidate. Rust is pinned to 1.100.0 / Edition
2024. The acceptance crate has its own lockfile and additional measurement and
competitor dependencies; it must be frozen separately.

At the cache-review snapshot before final acceptance-lock pruning, the available
local package cache was independently checked against both lockfiles then present:
**57/57 registry archives** have their lockfile SHA256, and **2,300 unpacked
files** exactly match those archives, with no extra files except Cargo's
`.cargo-ok` marker. This includes official Kevy's component crates. The cache
format does not provide `.cargo-checksum.json`, so this review compared against
the actual locked `.crate` archives instead. See `dependency-cache-review.json`.
This establishes local input integrity at review time, not advisory freshness.

No existing `cargo-audit` executable was found locally. The parent subsequently
completed a direct review of the official RustSec database at
`05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc` (2026-11-29 22:07:58 UTC). This reviewer
read the fixed report at `docs/convergence/evidence/RUSTSEC_REVIEW.md`: all
**1,570** crate advisories were parsed, and **92** range decisions used real Rust
`semver::VersionReq::matches`, with exact inputs and outputs retained.

The original F9 root lock had **35 registry package versions and 10 active
package-version advisory matches**. Disabling only postcard's unused default
`heapless-cas` feature while retaining `use-std` removed ten versions, adding or
upgrading none. The final root lock has **25 registry package versions and zero
active package-version matches at that fixed database revision**. This is not
`cargo audit` output, not proof of prior exploitability, and not a claim of zero
vulnerabilities. It excludes yanked-status lookup, compiler/std and OS/C-library
advisories, whole-program reachability, unknown bugs and advisories published
after the fixed revision. An embedding application's feature unification can
reintroduce the removed chain; audit its own final lockfile. Preserve the fixed
report and its source/range receipts for V's review.

## Build-receipt review finding sent to the acceptance author

The initial runner rejected RUSTFLAGS and wrappers but still permitted Cargo
compiler/profile/target environment overrides and effective Cargo config files.
This could produce a binary with different compiler/flags while the receipt's
explicit `rustc +1.100.0 -vV` looked correct. The acceptance author has accepted
the finding and added fail-closed override/config checks and actual tool binary
identities. The updated implementation rejects non-allowed `CARGO_*`, Rust
compiler/flag overrides, and effective ancestor/CARGO_HOME config files, and
records the rustup-selected rustc/cargo binary hashes.

Redis/Valkey's version banner alone is not an immutable source identity. The
acceptance author added official source/build receipts for formal plans;
version-plus-ELF-only admission is reserved for functional smoke and must remain
labelled that way.

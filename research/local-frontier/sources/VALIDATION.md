# Source-gate verification

Executed with Rust 1.100.0 / Edition 2024 before the full experiment.
These are observed local results, not an external certification.

| Gate | Observed result |
|---|---|
| `cargo test --offline --manifest-path research/local-frontier/prototype/Cargo.toml -- --test-threads=1` | 9 integration tests passed |
| Same command with `--release` | 9 integration tests passed; library tests/doc-tests contain no additional test cases |
| `cargo clippy --offline --all-targets --manifest-path research/local-frontier/prototype/Cargo.toml -- -D warnings` | Passed |
| `cargo fmt --check --manifest-path research/local-frontier/prototype/Cargo.toml` | Passed |
| Independent native-path review | No remaining blocker in the stated scope; `review/CODE_REVIEW.md` |
| Independent protocol/source review | No remaining blocker in the stated scope; `theory/PROTOTYPE_REVIEW.md` |
| Independent SC permission model | 26,291 states / 71,536 transitions; three negative controls fail |
| Root replay of the permission model | Output byte-identical to its retained result JSON |
| Protected-time TTL model | 28 states / 33 transitions; late-time control fails |
| Conditional installer-closure model | 1,653 states / 6,330 transitions; two negative controls fail; not a native MCAS |

The final library SHA-256 is
`f9bad4eee54bd74f2201d5ea180335f433ed3d5247ac3494f0936623c418be27`.
The native contract-test SHA-256 is
`b009e956a93d6a4501878e2ad77928add4fde9b5c164eead1bf146a13d56bb36`.
The full experiment separately binds the exact benchmark source and executable.
The final writer admission uses a Relaxed test before its unchanged successful
SC closing CAS. A known-closed gate does not need a repeated failed RMW. This
small TTAS correction was reviewed separately and all nine debug tests rerun;
the earlier release tests covered the otherwise identical protocol and payload.
Tests, mathematical arguments and finite SC enumeration have different scopes;
none is presented as complete Rust weak-memory/provenance verification.

The native pause test performs 4,096 unrelated same-shard updates while one old
borrow and its synchronous owning-return operation remain paused. Every step
has exactly two current values plus one pending old value; after release there
are two, and Store destruction leaves zero, with no duplicate native deaths.

The main Baseline and every old research directory are unchanged. Builds and
executables stay untracked; only compact source, proofs and observations persist.

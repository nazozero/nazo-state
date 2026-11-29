# F8 recipient integration correctness gate

**PASS.** The exact F8 recipient source plus the two normal-exit reverse-release
edits passed formatting, the complete all-features suite, strict Clippy and the
four P8 retirement tests in release mode. This is an integration correctness
gate. It ran no benchmark and transfers no C2 executable's performance result
to F8.

## Exact input and output identities

| Item | Identity |
| --- | --- |
| F8 source commit | `cb6b816923bd6f074599e7eda7afed3dea2df7d5` |
| F8 patch | `candidates/f8-normal-reverse-release.patch`, SHA-256 `b431dde9641ff46c6c1339f9dd7a31198d115797cdd1f9d0ec4d48fbefa11945` |
| Patched `src/store.rs` | SHA-256 `14feab68b899a60bfd8957aabb74bf7449ba0f9cc700644035849028212b8a93` |
| Copied P8 test file | `tests/p8_round8_retirement.rs`, SHA-256 `cde12b3dcd937774b51782820f018deef49a21ee048fbe44d062573747105924` |
| Gate driver | `f-receiver/validate_f8_locked.py`, SHA-256 `d27baeabfb7f204e5267257bd0bb0714ca87b66218939090bbd6457f1a513fd9` |
| Actual execution receipt | SHA-256 `f2cce2b7b1e7237e86a1f5b45862486443f86c20c394e06c7819f5063ec2dba4` |
| Release P8 test ELF | SHA-256 `e1a5f176b50aa55a822084f2ede2bd1979e3bc001061dc9fe0afeca82f772866` |

The [static recipient compatibility receipt](F_RECEIVER_COMPATIBILITY.json)
binds all original F8 blobs and preserves the original combined patch's failure
to apply to F8. F8 already has retirement reuse, so the receiver patch contains
only the two normal-release loops: six added lines and one removed line. Its
capacity predicate and original tests remain F8's own source.

The [actual build/test receipt](f-receiver/integration-validation/attempt-01/BUILD_TEST_RECEIPT.json)
binds all 16 integration files, the compatibility receipt, patch, exact commands,
toolchain, logs and Cargo-emitted artifacts. Each executable artifact is recorded
with its actual source manifest, target, profile, features, path and SHA-256.
The compiled directory is an exported F8 snapshot plus this patch and the copied
test; it is not represented as a pre-existing Git commit or byte-identical C2
tree.

The release test executable was emitted at
`/tmp/nazo-state-p8-retirement-9a14c82de1a3/release/build/nazo-state/833d20d2a4a7233b/out/p8_round8_retirement-833d20d2a4a7233b`.
It is a correctness-test executable, not a performance harness.

## Actual gate results

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed; source was not reformatted |
| `cargo test --offline --locked --all-features` | 61 ordinary tests and two doctests passed; zero failures |
| `cargo clippy --offline --locked --all-features --all-targets -- -D warnings` | Passed |
| `cargo test --offline --locked --release --all-features --test p8_round8_retirement` | Four tests passed; zero ignored or filtered out |

The recorded commands additionally select Cargo's JSON-rendered diagnostics to
bind actual compilation artifacts. Three crash-test subprocess entrypoints are
marked ignored by the existing suite; their parent process-kill tests passed.
They are not silently counted as direct ordinary-test executions.

The copied P8 tests cover colliding insert/delete/replacement through table
growth, all-shard release before synchronous native Drop returns, nonfractured
publication under opposite key order, and Keep/panic/duplicate/expired ownership
paths. The original F8 suite remains intact, including its durable failed-encode
retirement test. The earlier extra P8 private unit test was not inserted into
the recipient's production source; that source difference is retained in the
static compatibility receipt.

Rust was `1.100.0 (0ef1bc386 2026-11-09)`, with actual crate features
`["default", "persistence"]`. Compilation used the existing isolated target
cache, `CARGO_INCREMENTAL=0`, two build jobs and offline locked dependencies.
This avoided another large dependency build tree. No frozen timing executable
was replaced.

## Coordination and preservation

The full check/build/test/artifact-binding window held
`/tmp/nazo-state-round5-timing.lock`, device 39, inode 4954:

- Acquired: **2026-11-29T18:37:26.504991Z**.
- Release began: **2026-11-29T18:37:47.513555Z**.
- Released: **2026-11-29T18:37:47.513744Z**.

The controller and each observed command child inherited CPUs 0–8. All 16
integration files and 48 protected C1/C2/scheduler source, plan and formal ELF
files matched their pre-gate hashes at completion. The lock path's identity was
stable. This is a cooperative advisory-lock record, not a claim of physical host
exclusivity.

The gate ran once and had no failed build/test step. Full raw logs remain next to
the receipt. The patch/snapshot were prepared by the source-review agent; this
execution gate was conducted by the agent that also authored the earlier C1/C2
candidate work. It is not represented as an independent third-party verification
of those earlier candidates.

The normal successful-path release order is the only receiver behavior edited.
Err/panic unwinding retains the prior RAII path. Passing these tests supports
the integration's checked ownership, publication and durability contracts; it
does not prove every scheduling interleaving or establish a recipient speedup.

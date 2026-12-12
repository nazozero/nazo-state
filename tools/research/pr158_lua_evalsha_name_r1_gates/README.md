# EVALSHA canonical-name reuse: frozen semantic gate and original normal builds

This kit is source-only. It has not compiled or executed a product, test or benchmark, created a Git ref, or changed PR #158. Root reviewed and published the two source leaves below. The preparation receipt verifies their actual local Git objects and selected blobs against the original review packet; CI must independently verify the exact checkouts again.

| Role | Commit | Tree |
| --- | --- | --- |
| parent, common oracle | `d3569758448c6b810fcdeac5147ad67e0c178495` | `9f5da20fff2b67b2f0309918d043f485c3b34bc7` |
| native, independent candidate | `eadf6025576493823f10c505c6548a36f7f5607b` | `e48e37378af568622b23d760451e6af9577b0275` |

Both have the sole parent `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`. Both have complete 2,729-entry source manifests. Inherited role `native` means the candidate arm, not a reduced feature build. This pair contains neither the pending Source-prelude worker fix nor lazy workers, callback-cell, resource Arc or completion-event changes.

## Production scope and common oracle

The candidate returns the already normalized, existing successful lookup key together with the retained immutable source Arc. `Prepared::new` uses that name after the unchanged fresh VM construction and compilation. Plain EVAL still computes the digest and remembers its source after successful compilation. The cache mutex is explicitly released before a missing lookup's temporary String is destroyed, matching the original lifetime boundary. No cache field, cache invalidation, VM lifetime, shared RNG, bootstrap, function catalog, eviction or pinning rule changes.

The source-level key/source invariant is in `source-review/AUDIT.md`; actual correctness remains to be measured. In particular, the larger lookup return value and longer normalized-name lifetime can alter ABI/code generation and cold costs. A removed digest does not prove an end-to-end improvement.

The exact same `script/digest_tests.rs` bytes are present in both source commits. The four tests are:

1. `full_source_hash_and_case_insensitive_evalsha_keep_the_canonical_name`: independently fixed SHA of the complete source, mixed/upper/lower EVALSHA and EVALSHA_RO, original case-sensitive SCRIPT EXISTS, flags and stored source.
2. `misses_and_invalid_loads_do_not_publish_or_rekey_cached_source`: exact NOSCRIPT bytes, invalid UTF-8/length/missing hashes, syntax/header failures, and no unexpected cache insertion or rekey.
3. `promotion_pinning_eviction_and_flush_preserve_source_digest_pairs`: an initially valid 500-entry cache, actual preparation and SCRIPT LOAD transitions, LRU promotion, pin survival, expected eviction, unique bounded LRU, source/key invariant and FLUSH. Setup uses the original private `remember` contract rather than constructing 500 unrelated VMs; assertions exercise the original production operations.
4. `prepared_sha_name_survives_flush_and_matches_eval_error_bytes`: uppercase preparation followed by FLUSH, retained source/name execution, no cache resurrection, canonical script error name and identical EVAL/EVALSHA response bytes.

Historical source-review JSON says `published: false` because it is the immutable pre-publication planning packet. `product-pins.json` is the normative actual published identity. The rejected public `c_functions` length cache and the original 18 unqualified Lua144 TCP4 EVAL/EVALSHA cells remain valid negative evidence.

## Actual semantic execution plan

The parent job must pass before the candidate job starts. Each job owns a brand-new target directory; it never reuses a previous test artifact. Each runs:

```text
cargo +1.100.0 test --locked -p nazo-state-server --lib --no-run --message-format=json-render-diagnostics -vv
```

This is an O0 correctness build: dev/test O0, debug0, CGU256, LTO off, debug assertions and overflow checks on, panic unwind, jobs1 and incremental0. It removes ambient Rust flag/target/profile overrides. It is not a normal performance product.

The gate verifies the full default service feature set and inherited core features. Its frozen core/server actual rustc commands must match the corresponding Cargo producer's features, source path and profile. All actual repository-local producers must report `fresh: false`, and the exact original local package roster must be present. The same checks were reviewed for the independent Source-prelude gate; the owner, Cargo parser, `rustc_contract` and `cargo_contract` code are reused exactly.

The real Cargo test executable must lie in the owned target, have ELF magic, and be retained as a complete gzip body with decompression size/hash verification. It is rehashed after tests to reject replacement during execution. Its filtered `--list` must expose exactly the four names. Each exact test runs as its own process with `--nocapture --test-threads=1`; the gate records and checks actual announced count 1, the successful target name, one 1-pass/0-fail/0-ignore/0-measure result, exit 0 and reaped process group. No expected failure is accepted in this experiment. It continues independent tests after a cleanly reaped test failure, then rejects the arm.

Source commit/tree/sole parent, selected SHA256/Git blobs, complete manifest and clean checkout are checked before and after execution. Compiler, Cargo version, registry checksums, normalized actual Cargo closure, helper/source identities and byte-identical common oracle must match between arms. Planned execution is four passes per arm, eight total; zero tests or mere compilation is insufficient. There is no additional no-Lua, RNG, excluded runtime test or unrelated feature matrix in this narrow gate.

All stages use the reviewed process owner with bounded deadlines, owned process groups and wait/absence proof. Failed setup, compilation, format, test, timeout and uncertain cleanup receipts remain actual failures. No output is inspected or archived while any owned writer is uncertain. The O0 stage archive includes raw stdout/stderr, Cargo JSON, actual rustc commands, source/lock pins, exact test counts/exits, ownership receipts and the complete actual test ELF body.

## Original normal artifact plan

Only after both semantic arms pass does the normal matrix build the exact parent/native sources. It reuses the complete reviewed Callback/Completion/8cc recipe. `build.py`, `ci-build.py` and `common.py` change only source identities, prefixes and labels. All five original drivers, control helpers, Lua scripts, smoke data, panel, normal runner and summary stay byte-identical. The original bounded rustc shell helper retains mode `100755`.

The approved `fetch-locked` stage remains inside the original owned `execute` before the unchanged full-workspace offline locked metadata step. This preserves the previous Arc first-run setup failure as evidence and avoids reproducing its missing registry dependency. It does not alter a lock, feature, target, compiler profile or dependency version.

Normal output remains checked-in Rust 1.100.0 release O3/ThinLTO/debug1/CGU1/jobs1/incremental0 with the original full default service/core feature union, no injected Rust flags or CPU specialization. The original recipe precleans all local packages even if the CI cache contains dependencies, requires real fresh first-party producers and actual core/server lib/bin rustc commands, links all five original drivers against the captured normal closure, and retains six unique complete normal ELF bodies per arm. Source/feature/profile/producer capture, bounded nested ownership, cleanup and archive rules are unchanged.

These jobs build only; they do not execute products or run performance. O0 and normal files remain separate. Pair comparison independently validates the semantic summaries and records the normal matrix outcome; a green matrix is not a replacement for root's subsequent raw normal manifest/ELF audit.

The original Lua144 scripts, panel and qualification remain unchanged. In particular, its 18 TCP4 EVAL/EVALSHA cells that did not reach 1,000 batches remain unqualified. This kit introduces no new budget, generator, benchmark specialization or lowered threshold. A subsequent panel requires root's explicit equivalent measurement contract and must include cold constructor/through-first CPU, ordinary-command controls, warm Lua, both TCP and embedded surfaces and real A/A. No source-only count or O0 result is a performance adoption decision.

## Files and static review boundary

`source-index.json` lists the complete proposed payload, SHA256/Git blob, size and mode. `preparation-receipt.json` records actual local source-object verification and source-only checks. `normal-reuse.diff` shows the normal executable-code changes; reversing the explicit identity/label substitutions exactly restores the reviewed template. `author-static-proof.json` distinguishes unchanged files, identity-only code and new workflow composition. The normal template is verified against the root-reviewed immutable kit source index, whose review receipt cites the actual prior Git inverse check. This preparation does not claim the published Callback helper commit was fetched locally.

`owned.py` and `cargo_messages.py` are byte-identical to published Source-prelude helper `0e42906bad75aca1360a2542842ed8a5ec7e8c88`; `evidence.py` differs only in schema names. The shared Cargo/rustc contract functions are byte-identical. The former direct-negative assertion parser is absent because all four tests must pass here. The only ordinary CI change is excluding this exact research-helper branch from duplicate ordinary push CI; its other event paths and jobs remain unchanged.

Root must review/freeze the complete helper source manifest and publish this proposed payload on `research/pr158-lua-evalsha-name-r1-gates`. No product checkout or PR source changes are performed by this preparation. Compiler or product failures must be reported and preserved before proposing any repair.

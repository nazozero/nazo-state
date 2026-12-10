# Recovered PR #158 core chain: source and dependency review

This review uses live GitHub commit responses recovered in this session and the unchanged current checkout `bc757d4a46e3b15c71dc32c9a543515e5e43b6fa`. It does not restore missing binaries, original measurements, or local test receipts. No compiler, test binary, or benchmark was run.

## Exact recovered source

- Remote candidate: `22578001bc409a1d8f189623960640d0a091690d`.
- Exact final tree: `a86bec7de69871c7ac86b9ddeb00c870e7a58435`.
- Original parent before this chain: `e350edb67b612eef11749b446009439042a3b533`.
- Sixteen existing remote commits: fourteen earlier core/service logical changes, the clock change, then a source-manifest freeze.
- Every changed file in all sixteen responses has a patch. Exact parent, tree and resulting blob SHAs are retained in `manifest.json` and the individual commit JSON files.
- The `patches/series` file lists the recovered unified patches in oldest-first order. The GitHub objects should be fetched directly when possible; these patches are a verified-origin fallback, and their resulting blob/tree hashes must still be checked if replayed.
- This candidate does **not** contain the later local 854 additions: inactive effects A, forwarded Probe B, and the compact permanent-overwrite shortcut. It also does not contain later unpushed service candidates or the borrowed-bucket experiment.

## Current-head applicability

The complete sixteen-file series was checked one commit at a time against the unchanged current checkout using `git apply --check`. No patch was applied and the working tree/index remained clean. These checks establish textual applicability only, not Rust type correctness or performance.

| # | Existing remote commit | Change | Complete patch on current head | Actual source dependency |
|---|---|---|---|---|
| 1 | `55265b6069e96902c9b650e895c095014e11ce3a` | Published per-shard accounting snapshot | Applies | Standalone foundation; new Accounting object is consumed by 4 and 8. |
| 2 | `c104d4262426670ad409b49315761da3674d87cf` | Skip access metadata work when disabled | Applies | Standalone; 9 later refines its upsert branch. |
| 3 | `0fece33bd791ffa0d9e3efe5e8cf0774cfa62027` | Scalar list pop result | Applies | Standalone; uses the existing list view and retain operation. |
| 4 | `117dad4431e6af99491aa81e9265d6983301742e` | Release fixed patches without recounting | Does not apply in usage.rs | Requires 1's Accounting object; changes TableWrite accounting into an Option and adds consuming release_after_patch. |
| 5 | `51118eaa6c67eaf246f18b43ca7171a4fa4b089c` | Reuse exact accounting for fixed replacements | Does not apply | Requires 4's consuming release, renames it to release_unchanged_usage, and introduces upsert_with_usage. Its exact patch also assumes 2's early disabled branch and earlier test context. |
| 6 | `3a24f34cd413ddd462b61e64b6f0a3452af065ea` | Pack patch spans and inline short payloads | Applies | Standalone representation change. Keeps the original three-word per-span budget charge. |
| 7 | `ffc6913077664d24cab06ee8423180dd277bb600` | Borrow committed patch bytes directly | Applies | Standalone production hunk; no dependency on 4/5/6 for type or correctness. |
| 8 | `826263f840070b119e8790e73ebf36b459a10094` | Inline inactive publication/accounting checks | Does not apply in usage.rs | Its accounting half requires 1 and 4. Its Signals half could be separated, but that would be a newly isolated candidate rather than the original combined change. |
| 9 | `5390c8ecf11116d11d1f8b61874062fc1dc43b5f` | Outline enabled access upsert | Does not apply | Exact patch requires 5's upsert_with_usage signature and 2's early bypass; logically a refinement of 2, with no new disabled-path semantic exemption. |
| 10 | `c07a6f7a70e439657ddd6820a887499adbd624f6` | Forward prepared Result intact | Test hunks do not apply | Production-only check for src/native/list.rs + src/native/mod.rs passes on current head. Production is standalone; the recovered test placement/import context assumes 3/4. Retain the complete tests when rebasing. |
| 11 | `87b677bbc1e217252b86725874f9ba410050544f` | Direct guarded unindexed native replacement | Applies | Standalone implementation: introduces its own Signals::is_empty and Watches::has_listeners helpers and retains observed/listener update path. |
| 12 | `d2234599c9d778071f1f9b246fe220fc8b0df372` | Forward permanent Memory put to native_put | Applies | Type-correct entry points already exist before 11, but the intended direct-path performance opportunity requires 11. Without 11, native_put still routes through borrowed_update. |
| 13 | `3949690055885d323c71193cbefc9d0739c930e9` | Inactive Read completion/cancellation gate | Applies | Standalone service change. Gate uses Reading state, preserving staged activation and pending cancellation. |
| 14 | `fee1c59e80e4912fba12116d1ca9157b1d93ccf6` | Truncated ring record guard | Already present | Current head contains independently published equivalent guard; do not duplicate. |
| 15 | `ec8cec2b76f1b595c91a00d5a2f30ef6f881e051` | Shared lazy clock types | Already present | Current head contains independently published clock change; do not duplicate. |
| 16 | `22578001bc409a1d8f189623960640d0a091690d` | Original source freeze | Do not apply | Describes the old exact tree. A rebased current-tree candidate must have a newly generated complete manifest. |

## Logical groups and interpretation

The hard accounting chain is **1 → 4 → 5**. The exact 8 patch needs **1 + 4**; 9 needs **2 + 5**. Thus “2 + 9” is a useful performance-mechanism group, but cannot literally be cherry-picked alone onto current head without adapting 9 to the old return signature. Such an adaptation would be a new source candidate requiring fresh validation.

**11 → 12** is a path-enablement relationship rather than a missing-symbol dependency. 11 changes the underlying native operation; 12 exposes it to ordinary permanent Memory engine writes. Their two surfaces should be checked separately and together before attributing a service benefit.

The independent source candidates with complete patches directly applicable to current head are **1, 2, 3, 6, 7, 11, 12, 13**. **10** is production-independent but needs test-conflict resolution. This is not a recommendation to accept all of them: especially 2 and 7 had historical adverse observations, and the now-missing local datasets must not be replaced by source inspection or memory.

Do not fast-forward current PR to 225: it is a different child chain of e350 and predates the independently published clock/guard and CI-budget commits. Fetch it to recover source, then construct and validate candidates on current PR head while keeping current functionality and CI changes.


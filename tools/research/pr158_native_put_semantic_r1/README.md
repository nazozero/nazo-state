# Current c776 identity binding

This helper reuses the actually completed original semantic helper 1acedc23f9fe02ea525017bf43321cf3939c7dce. Run 48938800091 belongs only to the old cc32/7128 f1 pair; it is not a result for these c776 leaves. The original packet/source-pins.json is retained byte-for-byte as historical source/formatting provenance; packet/c776-source-binding.json and frozen.json bind current execution. The original six controls, three configurations, four mutants/five expected failed test commands, compiler/profile/features, verifier and safe owned cleanup are preserved. No c776 gate has been executed by this preparation.

# PR158 Native singleton replacement semantic gates

This is a correctness harness for the independent thin Native replacement candidate. It does not build or run the normal service benchmark contract, authorize adoption, or update the PR branch.

## Fixed inputs

The common leaf is `0140ca1818f95b04c889618bab7d1b26095b717b`, tree `f616dd39d56472ed0593d2378551053932af2b5d`. The candidate leaf is `3213d1caf9c53f4765212f7211ca6ac4badfb5c7`, tree `555c2a1a4d1d6503e31f3fb2e56f734a8d8b6d58`. Both have sole parent `c776ac89d4a645539c3fa47358a83733aeb9d73c`; each manifest covers 2,726 source files. Their formatted common tests and five production-file patch are preserved under `packet/` with exact hashes. No ledger or entry projection is mixed into the candidate.

The six passing-control cells compile each committed common/candidate leaf with three exact core configurations. Four additional cells start from the committed candidate and apply one frozen negative patch each. Each cell checks the entire source manifest and full Git tree before and after compilation/tests, including every transitive local source file.

| Configuration | Core features actually required | Test selection |
|---|---|---|
| full | fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector | Actual libtest inventory matching byte_memory, durable and Search order, plus the exact native packed checkpoint and pause/field-expiry controls. All 12 singleton names are required. |
| search | json,key-watch,search, from explicit `--no-default-features --features search` | All 8 exact shared byte_memory singleton tests. |
| minus_search_watch | fixed-clock,json,persistence,probabilistic,replication,timeseries,vector | Existing table memory tests and exact byte-string collection-tag control. |

These are core builds. Search-only still requires JSON and key-watch. The reduced configurations are not a full server build minus Lua, and the full core closure intentionally follows the native service dependency closure rather than every unrelated optional Cargo feature.

## Build and evidence contract

Each GitHub matrix cell has its own runner and a target directory that must not exist at entry. There is no target cache. Dependency fetching is locked and restricted to the actual Linux host; Cargo compilation is locked and offline after that fetch. All actual Cargo compiler artifacts must report `fresh: false`, and the exact root libtest producer and fresh `rustc --test` command must have the declared feature closure. Cargo JSON, verbose compiler stderr, toolchain versions, dependency features/profiles and first-party artifact hashes are retained.

Correctness uses Rust 1.100.0, one Cargo job, no incremental compilation, O0 and zero debug symbols, with debug assertions and overflow checks enabled. This is explicitly separate from the unchanged O3/ThinLTO/CGU1 normal performance contract. No timing from these gates is a performance result.

The original reviewed `owned.py` is copied byte-for-byte. It owns one child group with a 2,400-second total deadline; the worker and its Cargo/tests create no nested session. The owning process records timeout/signals/wait/quiescence. Only its freshly created target, guarded by its exact ownership marker, is deleted after the entire group is absent. After the outer finally has finished, the supervisor creates a separate safe upload directory and manifest. Proven quiescence permits the full raw evidence; without it, the supervisor does not enumerate child outputs and copies only its exclusively written execution.json. The workflow receives the upload path only after this handoff completes, so failed preflight cannot upload a pre-existing directory. Target cleanup retains the existing ownership and quiescence conditions. Raw logs and the losslessly compressed actual ELF are retained when quiescent, including a test failure after a successful build.

The helper obtains the actual full `--list` inventory, requires all named new tests, and runs the selected complete exact names with one libtest thread. The independent verifier reparses raw stdout rather than trusting the runner's count. It checks the safe upload inventory, every command exit and source identity, and reparses actual rustc/cargo -Vv stdout for fixed release, host, commit identity and Rust LLVM version. Same-configuration common/candidate compiler identities, dependency/profile/test coverage and recorded accounting layout must match; all ten gzip ELF bodies are streamed again. Full verbose Cargo platform/library fields are retained separately from the compiler identity.

## Negative controls

Every mutant must first produce a fresh successful ELF under the same full-core compiler/dependency contract. Its designated exact oracle must then exit 101 and report a failing assertion at a frozen line in the target test. A build error, timeout, channel-wait panic or an unrelated assertion does not establish sensitivity. Both unmutated common and candidate must also pass each targeted oracle.

| Mutant | Required failing assertion |
|---|---|
| omit_guarded_admission | Deterministically published schema changes must not leave stale or missing postings after the source replacement. |
| omit_metadata_publication | Metadata-before-catalog moved ownership and catalog generation publication; both exact tests must fail. |
| omit_observed_route | An injected observer/signal/WATCH publication panic must leave the physical value, TTL/protection and accounting unchanged. |
| omit_subexpiry_note | A real encoded Hash/Set/Stream expiry value must initialize the scheduler and preserve its actual sweep behavior. |

The line numbers in `frozen.json` refer to the committed Rust-1.100-rustfmt source. Formatting failure is never a passing negative control.

## Limits and remaining gates

The source-lock interleaving oracle uses actual Native full-scope catalog publication; it is not a live TCP FT.CREATE/FULLRESYNC or snapshot-import session. Existing raw persistence/restore/checkpoint tests are retained through the selected full-core suites. Normal full-service TCP/embedded, active capabilities, durable/reopen, throughput/CPU/P99 and controlled resident-memory experiments remain separate prerequisites for adoption.

The pre-existing accounting oracle prints actual TableLock, Shard, ByteStore and owned-memory values in full and minus-Search/key-watch cells. This packet does not silently amend the frozen common oracle to add absolute Table/read/write/checkpoint-guard layout output. That larger layout proof remains a separate explicitly pending gate. No struct fields changed in this production patch.

## Entry points

The workflow is `.github/workflows/pr158-native-put-semantic-r1.yml`. It fixes all ten matrix source SHAs, keeps failed artifacts, and then runs `verify.py` on those same artifacts. The normal CI workflow receives only an exclusion for this helper research branch; its PR gates remain unchanged.

Example cell command, executed only after the helper has been reviewed and published:

```sh
python3 tools/research/pr158_native_put_semantic_r1/run.py --repo /absolute/source --target /absolute/fresh-target --output /absolute/fresh-evidence --cell common-full --deadline-seconds 2400
```

The source checkout must already be the exact frozen leaf with its parent available. This command intentionally refuses an existing target/output. `verify.py --root evidence --output paired.json` consumes the retained files and does not launch a compiler or product process.

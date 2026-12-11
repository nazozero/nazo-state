# Restore the mixed embedded checks when Lua is absent

The independent audit of `0600b8fa` / run `48784543866` accepted the recorded
**12 no-Lua and 16 all-feature exact calls**, with their actual O0 profiles,
features, exit status, one named passing test per invocation and filtered
counts. The 2,902,540-byte artifact 16522464036 has SHA256
`dfbf3ae3eba1ce7df8a2e563387f6f03ac8212117f6a26c16d00279c46edb394`.
The audit checked 653 indexed files, 484 source files and actual build/test
streams in 2,702 checks with zero identity/result errors. It did **not** treat
those 28 invocations as 28 different tests; there were 17 different names.

Source review then found a separate coverage removal: three mixed embedded
test modules were wholly conditional on Lua, so their ordinary and EXEC
sections also disappeared from the actual no-Lua libtest list. This follow-up
restores the original test names and module `cfg(test)` boundaries:

- `embedded::memory_tests::logical_access_and_reclamation_are_safe_inside_scripts_and_exec`
- `embedded::search_tests::legacy_add_reuses_the_transaction_and_script_storage_scope`
- `embedded::patch_tests::list_script_and_exec_commit_bounded_redo_without_losing_later_changes`

Every original full-feature command and assertion is retained. Only Lua
statements depend on `feature="lua"`. When Lua is absent, explicitly identified
ordinary command or EXEC fixture steps produce the same rows and access counts
needed by the shared observations. They do not claim to execute Lua or prove
Lua-error semantics. The common gates continue to check LFU access accounting,
EXEC and MEMORY PURGE, FT.ADD/conditional NOADD and search, bounded list redo,
TTL/no-evict and type replacement, and Write/Sync reopening under RESP2/RESP3.
Search feature gating in A's newer combination remains A's responsibility;
this frozen branch does not invent a second Search capability boundary.

No production logic changes. Work/admission/reactor source protections and
the absence of historical lazy-worker ancestry are retained. The failed first
no-Lua Clippy gate at `038b5b30` remains a failure with zero no-Lua test calls;
its full-feature 16 calls remain separately recorded.

## Follow-up validation contract

The follow-up selection is exactly these three names in each configuration,
**six calls**, using the same actual compiler-feature/profile checks and
one-exact-test-per-process contract. The existing capability selection remains
available; its already completed 28 calls are not repeated by this follow-up.
The no-Lua build also runs the ordinary-library/binary/selected-target Clippy
warning gate. No local compilation, test server or performance panel is run.
The existing same-branch workflow will select `mixed-embedded` for this next
published head; results are pending until its raw artifact is audited.

The audit also found that generated command sources had not been retained:
both old receipts contain an empty `generated_sources` object. The old path
glob did not match Cargo's observed `debug/build/nazo-state-server/<hash>/out`
layout. The tool follow-up takes `out_dir` from actual server
`build-script-executed` messages, retains and hashes `command_metadata.rs`,
`command_catalog.json` and `command_documentation.json`, and fails a successful
gate if the recorded OUT_DIR or required files are missing. Outputs outside the
isolated target are rejected. The old empty artifacts remain unchanged and
are never described as containing generated source.

Before publication only Python controls, source/literal preservation review,
Rust formatting and manifest/static checks are performed. Neither these checks
nor the older narrow gate substitute for this follow-up's real execution, A's
exact combined feature tree, G's Native TS matrix, default ThinLTO, or performance.

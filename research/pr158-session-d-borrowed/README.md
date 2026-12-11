# Session D: rooted argument bytes on the bounded-bootstrap baseline

> Status update: the first parent exact gate and candidate workspace run
> both actually failed the same inherited oracle assumption. The revised
> common parent is `c626b99265f885f7b102d467f12f667b49a18876`. See
> [oracle-revision-20261211.md](oracle-revision-20261211.md) for the retained
> failure and unchanged production factor. The preparation narrative below
> is historical and does not override those actual observations.

## Frozen sources and initial preparation status

- Product baseline: `1f3b0a9b364a73c8e0af93e94f136ab02427d8b7`.
- Common public oracle parent: `044ef3b3ceec17774543358dbef4efd11d0f1c2f`.
- Published equivalent parent: `a6fc6a162af3360e3ffa1af51d4d8ab959d6ecf7`.
- Published production candidate: `da4ba03a734aa79ebba27f974d9ea5832514dad0`,
  with the same tree as local `e63e4bdd8958fb550fc158182bbf4f4a2c487c11`.
- The production delta is only `LuaString::with_bytes` and the command-argument
  bridge's direct append into its final budgeted buffer. No reply-encoding,
  metadata-dispatch, worker, script-cache, atomic-scope or persistence change is
  combined with this factor.

This port has been source-reviewed, parsed/formatted, and checked against the
repository source manifest. It has not been compiled, tested or benchmarked.
Its tests are prepared gates, not new successful observations.

The branch-specific `lua-borrowed-gates-d.yml` workflow now prepares the exact
execution protocol in `tools/redis_compat/borrowed_gate/README.md`. Adding that
workflow has not executed it. It uses the published common parent above and its
own checkout's `github.sha` as candidate; workflow-only descendants preserve the
production factor while giving every run its actual immutable identity.

## Inherited work

The exact source packet is retained under
`research/pr158-performance/isolation-20261211/evidence.tar.gz`:
`recovery/lua-argument-source.patch`, `recovery/lua-argument-oracle.patch`,
`recovery/LUA_ARGUMENT_VIEW_DESIGN.md`, and `recovery/LUA_ARGUMENT_BYTES_PEER.md`.
The original source-only identities were parent `ee489223` and candidate
`3a42adb5`; the later recovered candidate was `185cb8f6186a27389c8633269b1c761116979ef6`.

The capability-isolation archive retains that later candidate's three successful
`string_view_tests` and complete runtime result: 79 passed, one inherited bit32
roster failure. These historical observations neither validate this newly
ported tree nor establish a release-performance gain. They must not be deleted
or relabeled as an all-green runtime suite.

The common 94-line service oracle and the three private runtime tests are
restored unchanged. The runtime module declaration moves next to the existing
bounded-dump test module. The API documentation explicitly describes restoration
of the active heap after nested Lua entries.

## Ownership and memory contract

Each input LuaString keeps its immutable GC string rooted throughout the
callback. Its slice cannot escape through the callback result type. The callback
ends after appending to the existing owned command buffer; no borrowed slice is
stored in Args, the native store, a worker queue or a saved Lua callback.

The existing allocation boundary activates the string's heap, translates only
the existing MemoryLimit signal, and resumes unrelated host panics. The final
argument bytes and span capacities remain charged by BudgetBuffer, including
capacity growth. Numbers still pass through the same Lua tostring function.
Argument-count and MAX_FRAME checks remain, and all conversion succeeds before
the command is dispatched. No unsafe code or new dependency is introduced.

Removing a real temporary allocation may allow an input to fit that previously
exceeded the same limit; no phantom reservation is added to reproduce that cost.
The common quota oracle remains impossible to fit: one live 24 MiB Lua string
plus two required 24 MiB owned argument spans exceeds 64 MiB without the removed
temporary. Failure must leave that MSET unapplied and permit a later EVAL.

## Exact gates for the parent and candidate

Run the same all-capability `nazo-state-server` integration target
`lua_runtime` on the common parent and candidate. The two restored names are:

- `lua_command_arguments_preserve_binary_aliases_numbers_and_atomic_errors`
- `lua_command_arguments_cannot_escape_the_existing_memory_budget`

The first checks RESP2/3; all byte values, empty inputs and repeated aliases;
sizes through 65,537 bytes; signed zero, fractional/nonfinite values and the
2^53 boundary; invalid later MSET arguments; and state after the error. These
are Embedded Memory observations. They do not substitute for TCP or persistent
reopen validation.

The candidate also requires the original runtime lib test harness, with actual
service features `coroutine,debug`, to execute exactly:

- `string_view_tests::string_view_survives_collection_and_nested_heap_activation`
- `string_view_tests::string_view_keeps_native_copy_charged_and_releases_it_after_quota_failure`
- `string_view_tests::string_view_restores_heap_and_root_after_host_unwind`

`nazo-lua-runtime` is excluded from the root Cargo workspace. A successful root
workspace test or dependency build does not execute these three private tests.
Preserve the actual selected test names, outcomes and features. Zero selected
tests, compilation errors and timeouts do not pass these gates.

## Remaining end-to-end experiment

Use matched full-capability EmbeddedCommands and TCP builds, retaining the
bootstrap baseline in both arms. Keep the argument-copy factor separate from
compact command metadata and output-copy experiments. Warm FCALL with repeated
native calls is the attribution workload; EVAL/EVALSHA, large string arguments
and ordinary GET provide the required context. Include a small and a large
binary value, exact final native values, and paired Memory/Write/Sync cases.
Native writes before an ordinary Lua error must still follow the existing
publication and durability contract. Report throughput, P99, CPU, observed
memory and cold work; no microbenchmark alone accepts the port.

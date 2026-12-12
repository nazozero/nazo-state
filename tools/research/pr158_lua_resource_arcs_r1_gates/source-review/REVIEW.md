# Lua resource candidate A: three lazy service data owners

## Status

This packet is **source only**. It has not been compiled or executed. No unit,
integration, server, correctness-negative-control or performance result is
claimed. All preparation used CPU 8. The main checkout and all refs are unchanged;
only partial source copies, small source objects and private Git indexes were
created.

The base is `f1b59373a5bdf80f66356704ddfb9b82a5a06b51`, not the older audited bbf
head. The Lua production subtree and the inherited settings/RNG oracle sources
have an empty Git diff from bbf to f1, so the earlier source audit transfers.
Future normal release comparison must use actual f1-derived common/candidate
sources and their actual freshly produced artifacts.

## Exact production scope

`production.patch` changes only `script.rs` (+6/-4) and `script/library.rs`
(+28/-19): **+34/-23 total**, including the expanded import formatting.

- `Scripts.lua_config`, `VmCatalog.1` (function config), and `VmCatalog.2`
  (service Random) become separate `OnceLock<Arc<_>>` fields.
- Existing real EVAL preparation and function VM preparation acquire those
  resources. No getter is introduced into ordinary command dispatch, WATCH,
  reactor loops, command admission or diagnostics.
- `SCRIPT FLUSH`, `VmCatalog::reset` and successful `FUNCTION FLUSH` use `get()`
  and reset an already-published Config. They do not construct a missing Config
  and do not clear or replace a published Arc.
- `deserialize` takes the existing VmCatalog. It validates the payload framing
  and checksum first, returns an empty Catalog for a valid empty body, and only
  then obtains one config/random pair for a nonempty batch. Existing `parse`,
  source decoding, failure handling, source order and per-library Arc cloning
  remain shared with the original implementation.

The last point is required: merely changing field types would still initialize
both function resources when a valid empty FUNCTION RESTORE passed getter results
to the old deserialize signature. Nonempty catalog reads, LOAD and RESTORE still
create the resources needed to construct their existing VMs. A nonempty malformed
record may still acquire data owners before its parse fails; this candidate does
not claim to defer every malformed Lua request until a successful VM exists.

`Snapshot` remains byte-identical. Its isolated config/random owners belong to
RDB validation and are not these three service owners. Worker, busy Arc,
completion, affinity, publication/ACK, native storage, VM construction, bootstrap,
sandbox limits and Cargo features/dependencies are unchanged.

## Observable semantics and the reset boundary

EVAL and FUNCTION retain separate configuration owners. All library VMs within a
service retain the same function config. EVAL and all function libraries retain
one shared service RNG. The RNG is never reset by either flush, restore reset or
catalog reset. SCRIPT LOAD still uses `Vm::new`'s temporary config/random pair;
accessing `functions.bootstrap()` does not activate service owners.

The initialized OnceLock is never replaced. Once `get()` observes an Arc, reset
calls the original `Config::reset` on that same object with its original mutex
behavior. If reset observes no value while a first initializer is in progress,
that initializer only constructs `Arc::default()`: it neither invokes user code
nor exposes a mutable Config reference before publication. Thus there is no
unpublished user setting to reset; reset can precede publication of the default
value. This is the source reasoning to scrutinize, not a substitute for execution.

The new deterministic interleaving oracles pause before resource acquisition and
after the actual Arc has been handed to `Vm::with_config`, before the first VM
is built. They cover both sides of publication for EVAL and FUNCTION. They do not
claim to pause between individual instructions inside the standard OnceLock
initializer. In the after-publication EVAL case, another VM changes the real
shared config to precision 6, then SCRIPT FLUSH resets it; the pending first VM
must subsequently observe 14.

The interleaving calls intentionally exercise the real Lua resource/reset methods
directly rather than circumventing the public admission guard in a running
server. Public commands may serialize at that guard. Separate oracles exercise
actual EmbeddedCommands, and the existing TCP RNG contract remains required.

## Common oracle construction

`common-oracles.patch` is test-only: it adds one identical test module, three
`#[cfg(test)]` pause points, an existing-owner probe and a test-only embedded
resource accessor. There are no added production fields or release behavior.
The `Arc` and `OnceLock<Arc>` probe implementations only read existing owner
identity; neither constructs a resource. The exact same 7 test bodies, same hooks
and same expected RESP values occur in common and candidate. Test TLS and channels
exist only in `cfg(test)` and are not new production synchronization.

A first-use probe prints the actual count of present service data owners and the
actual Rust sizes of Scripts/VmCatalog. Common's resource-profile expectation is
3 and candidate's is 0. These are explicitly different **resource observations**,
not different semantic test answers. The future runner must validate those
printed counts in addition to equal test success. The same test requires empty
operations to preserve each arm's initial identity/state. This prevents a new
empty-path initialization from being masked in the lazy candidate while allowing
the genuine eager baseline to serve as the semantic control.

| New oracle | Required observation |
| --- | --- |
| `unused_commands_and_temporary_script_load_keep_service_owners_unchanged` | Ordinary commands, SCRIPT/FUNCTION FLUSH, empty FUNCTION LIST/STATS/DUMP, valid empty RESTORE under all three policies, reload reset and temporary SCRIPT LOAD retain each arm's initial owners; actual initial count/layout is emitted. |
| `first_eval_and_function_use_keep_config_owners_distinct_and_random_shared` | Both first-use orders acquire only the necessary config, share Random, keep configs distinct, and retain identities across resets. |
| `recovered_catalog_metadata_initializes_only_function_owners` | A fresh EmbeddedCommands over the same native store initializes function data on LIST, DUMP or STATS; exact responses match the producing runtime, FCALL works, EVAL data stays at its initial state, reset retains live owner identity. |
| `reset_before_first_owner_acquisition_keeps_uninitialized_resources_cold` | Bounded before-acquisition pause for EVAL and FUNCTION; real reset does not create owners; subsequent first VM sees defaults. |
| `reset_after_first_owner_publication_reaches_the_pending_vm` | Bounded after-publication pause for EVAL and FUNCTION; the real received Arc identities remain stable through reset; a pending first EVAL VM observes the actual config reset after a second VM set it to 6. |
| `simultaneous_first_vms_receive_one_eval_config_and_one_random_owner` | Four first VM preparations report the same actual config/random Arcs, and changed cjson precision is shared by later fresh VMs. |
| `eval_functions_flushes_and_restore_consume_one_service_random_sequence` | A nine-draw control within one VM equals the sequence split across EVAL, two libraries, SCRIPT FLUSH, FUNCTION FLUSH and RESTORE; a failed random interval consumes a draw. No copy of RNG arithmetic is used. |

Thread pause observers are thread-local and one-shot. Resume senders release on
unwind; worker waits use a bounded ten-second deadline. No sleep-based timing
expectation is used. These source properties do not establish that the tests
compile or pass.

## Inherited real oracles

These are copied byte-for-byte from f1 under `inherited/` and pinned by Git blob
and SHA256, not rewritten:

- `tests/lua_runtime.rs::script_and_function_settings_share_only_their_own_lifecycle`
  covers EVAL config across connections, separate function config, SCRIPT FLUSH
  isolation, FUNCTION FLUSH and reload defaults.
- `tools/redis_compat/lua_random.py::run` covers the shared stream across two
  function libraries, EVAL, both flushes, failure draw order, argument/coercion
  cases, failed and replaced library LOAD, DUMP/RESTORE, and RESP2/RESP3.
- `tests/protocol/lua_bootstrap.rs` preserves the existing cold/warm and native
  Memory/Write/Sync recovery exercise; no body or expectation was changed here.

The broader existing RNG contract must run once artifacts are scheduled; the new
metamorphic subset is not a replacement for it.

## Costs and acceptance limits

This removes three default heap owners according to the source path, but adds
inline OnceLock state and actual Lua-path initialization reads. The initialized
EVAL path accesses two OnceLocks; function catalog cache hits keep their existing
VMs, while LOAD/RESTORE or nonempty cache rebuild obtains a pair. The extra empty
body branch is in deserialization. Exact structure size, allocator totals,
resident memory, instructions and latency are still unmeasured for this candidate.

Ordinary command code is unchanged, but altered Scripts/VmCatalog layout may
still affect neighboring state and generated code. The source is not evidence of
zero ordinary-path performance change. Full-feature TCP P1/P16/multiple-reactor,
embedded, cold Lua, warm Lua and resource-footprint results remain necessary.
First-use allocation/latency must be included, not hidden by prewarming. The prior
worker/completion/registry negative evidence remains untouched and is not relabeled
as support for candidate A.

No candidate is accepted based on three removed initial Arc allocations.

# Session D: fresh-VM allocation boundary

2026-12-11; static source review only. Frozen production inputs are
`7b434a55b2d6718453ed5857234efed7c9eda8cb` and
`c75287c813c0bd89055128c993192cf76de910c5`. The Lua runtime/VM/type files cited
below are byte-identical across that pair. No product was edited, compiled or
measured. The original demand study `7e98…` / run `48839008374` remains unchanged.

## What is already minimal, and what must remain local

`script/vm.rs::Vm::create` constructs a new Lua 5.1 runtime, installs the execution
observer and memory sandbox, then creates its base/API/callback/environment
tables. It copies same-VM values from globals into the base table; that loop
does not deep-copy the standard-library graph. Runtime bootstrap
(`nazo-lua-runtime/src/lib.rs:4093–4121`) opens libraries inside the heap's
bootstrap window. Its permanent-for-that-VM objects are still released when
that VM is dropped. They cannot simply become process-global mutable tables.

The tempting blanket claim that every standard function allocates an Rc closure
is false. `nazo-lua-vm/src/state.rs:235–280` already has
`LuaCallable::Bare(fn)` and `LuaCallable::Rust(Rc<dyn Fn>)`. Standard-library
registration uses bare function pointers; `api.rs:1325–1368` uses `LightC(index)`
for zero upvalues, allocating a GC C closure only when upvalues exist. The
stdlib roster is already static (`nazo-lua-stdlib/src/init.rs`). Replacing these
callbacks with another global function-pointer table is not an unexplored
zero-allocation opportunity.

Standard library tables are also not all grown from zero:
`api.rs:844–877` pre-sizes `new_lib` / `new_lib_table` by the known roster length.
Version-specific additions may still grow a table, and server-owned base/API
tables use the empty rooted-table API (`runtime/lib.rs:1330`). Reserving more
space is a possible local change, but it changes allocation timing, GC debt,
memory-limit failure boundaries and possibly hash iteration layout. It should
not be presented as a semantics-free universal improvement without actual
capacity/allocation evidence. Oversizing every VM would introduce its own
retained-memory counterexample.

Short strings already use one per-heap intern lookup without an owned-key copy
on hits (`state.rs:2681–2708`), with a separate static-string cache. Long strings
deliberately retain fresh-object behavior, documented as visible to `%p`.
Sharing full string objects across heaps or pretending permanent bytes cost
nothing would break the ownership/accounting boundary. A static-byte-backed
string representation is a larger type/GC change, not a small reservation fix.

## One concrete diagnostic candidate: remove a redundant Rust forwarding Rc

The higher-level host callback path has a different structure:

1. `Lua::create_function` (`runtime/lib.rs:1391–1419`) allocates an Rc callback
   that captures the user closure and a weak Lua owner. It performs argument
   conversion, panic/memory translation and return conversion.
2. `create_registered_function` (`1457–1509`) wraps that callback in a second
   Rc closure solely to install/restore `active_state` for the calling coroutine.
3. An existing `Rc<RustCallbackCell>` is stored in the GC userdata payload; its
   function field currently holds the second Rc. The GC C closure and one
   userdata upvalue provide Lua-visible identity and lifetime.
4. `rust_callback_trampoline` (`4057–4084`) already clones/downcasts the existing
   cell before invoking its function.

A limited candidate would store the same weak owner directly in
`RustCallbackCell`, put the same active-state guard around invocation from the
trampoline/cell, and retain the original inner callback Rc. This can eliminate
one separate Rc allocation/deallocation and one dynamic forwarding call per
registered host callback, while preserving the existing GC userdata/C-closure
graph, function identity, upvalue representation, argument conversion, panic
boundary and weak-owner cycle prevention. It does not pool a VM, share a heap,
strip debug data, replace native storage, or move work outside the accounting
window. No amount or timing of total EVAL savings has been measured.

The required semantic proof is specific: nested coroutine callbacks and native
reentry must restore the previous active state on success, Lua error, memory
trip and panic; callbacks firing with a dead weak owner must retain the current
fallback/error behavior; scope invalidation and captured Lua handles must still
break cycles. Existing runtime tests around callback-owner drop and reentry are
relevant, but the crate's excluded-workspace tests require an explicit gate.
The userdata buffer accounting (`nazo-lua-types/src/userdata.rs:61`) charges its
data/user-value buffers, not an opaque Rust host object's full transitive
allocation. Therefore unchanged Lua GC objects do not by themselves prove the
complete allocator/memory-budget contract: that needs an actual diagnostic and
boundary tests, not a synthetic byte claim.

## Decision and handoff

This is sufficiently concrete to justify a future allocation/owner diagnostic,
but not yet a production candidate or a performance result. Measure fresh VM
construction and complete EVAL lifecycles with an explicit callback-allocation
ledger, then pair Embedded/TCP ordinary and Lua controls; never subtract EVAL
and FCALL times to manufacture a stage duration. Keep cold creation, first ACK,
normal close, retained memory, budgets and durability in the total account.

The existing bootstrap-bytecode, count-only-hook, FrozenProto and VM-pool
research boundaries remain closed for this task. Bare stdlib callbacks and
known-roster table preallocation are confirmed existing mechanisms. No further
engine change is started while the original demand study runs. The next active
task is the independent demand-metric reader, with this note as its static
research handoff.

# Lua host callback payload consolidation — independent source candidate

## Scope

Base is c776ac89d4a645539c3fa47358a83733aeb9d73c, tree a3f328bb3c94eb1d1337841874361bf4d675f60d. The only production file is crates/nazo-lua-runtime/src/lib.rs. This source candidate includes neither the registry Entry change nor Arc/completion changes. No compiler, product, semantic test or performance experiment has run. rustfmt parsed/formatted the new external oracle and isolated changed production items; that is not typechecking or an execution gate.

This follows the registry ownership audit in ../lua-registry-entry-c776-r1/AUDIT.md. The old public Vec replacement counterexample remains valid and its rejected cache is not reintroduced.

## Concrete existing work

create_registered_function at base line 1457 receives an already Rc-owned LuaRustFunction. It creates another LuaRustFunction Rc closure which captures Weak<LuaInner> and the original callable. That wrapper only upgrades the Weak, temporarily points active_state at the incoming LuaState, invokes the original callable and restores the previous state through ActiveStateGuard. The function then stores this wrapper in an Rc<RustCallbackCell> inside the existing GC userdata payload of a C closure.

rust_callback_trampoline at 4057 already obtains a strong Rc to that exact RustCallbackCell by reading the C closure's first userdata upvalue and downcasting its Rc<dyn Any>. It then invokes the wrapper. Thus the payload and trampoline already provide the lifetime and dispatch point needed by the wrapper's two responsibilities.

The source has an additional Rc::new allocation and an additional dynamic function layer for every registered host callback. This is a source-level cost, not yet an allocator/profile measurement. The compiler may optimize some costs, and allocator size classes can change the net physical saving. No exact RSS or latency claim is made.

This path is used by create_function, userdata and scoped callbacks, and make_capture. Server Vm::create sets capture_tracebacks(true), so make_capture can create this handler during protected calls as well as during VM binding initialization. The candidate therefore addresses repeated Lua-internal work, not just resource initialization. Bare standard-library functions and the separate c_functions trampoline search retain their original behavior.

## Production change

The private existing RustCallbackCell gains Weak<LuaInner> before its existing function field. create_registered_function still creates the same Weak before entering with_state, but stores that Weak and the original callable directly in the same payload. It no longer constructs the second Rc closure.

After successfully obtaining and type-checking the payload, rust_callback_trampoline performs the exact old Weak upgrade and active-state guard around the original callable. If upgrade fails it calls the original callable exactly as the old wrapper did; it does not invent a different owner-drop error or suppress execution. In normal create_function callbacks, that inner callable's own existing Weak check then supplies the original dropped-owner error.

The bare trampoline identity, linear registry lookup, raw append behavior, GC userdata and C-closure construction, upvalues, external roots, sandbox limits, Lua version handling, error conversion, panic handling and all public types/methods are unchanged.

## State and lifetime equivalence

| Boundary | Existing wrapper | Proposed payload/trampoline |
|---|---|---|
| Construction | One Weak is made and captured by the extra wrapper Rc. | The same Weak is made and moved into the existing cell. |
| Valid owner | Upgrade creates a temporary strong LuaInner owner. | Same upgrade before calling the original callable. |
| Active state | Guard stores the previous pointer and selects the incoming calling state, including a coroutine state. | Same unchanged enter_active and ActiveStateGuard implementation, around the same callable. |
| Nested host calls | with_state uses active_state while the outer state borrow is held. | Same guard scope; no shortcut to the main state. |
| Return/error/unwind | Guard drops before the temporary upgraded owner, then the trampoline releases its payload Rc. | Same local ownership order and guard restoration. No extra catch_unwind. |
| Dead owner | Wrapper invokes its inner callable without a guard. | Trampoline invokes the same callable without a guard. |
| Last payload owner | Dropping the wrapper drops its Weak and original callable Rc. | Dropping the existing cell drops the moved Weak and original callable Rc. No strong LuaInner cycle is added. |

The original callable remains owned once by the cell and still survives the entire trampoline call through the locally held Rc<RustCallbackCell>. The new field is weak; LuaInner, GlobalState, LuaState and service ownership structures are not enlarged. The same Weak upgrade occurs once per wrapper-equivalent dispatch, rather than being removed or deferred. Ordinary commands gain no branch or poll operation.

The existing private host Rc allocation is untracked by LuaUserData.buffer_bytes; moving Weak into the same Rc<dyn Any> payload does not change the GC userdata type, upvalue vector or reservation/limit path. This does not reduce a sandbox allowance or transfer accounting to a later query. Real process memory still must be measured, including the larger private cell and removed wrapper.

## Common public oracle

common/callback_contract.rs is one external Rust test root, byte-identical for both arms. It uses public APIs only and adds no production instrumentation or allocator. The seven tests cover:

1. V51 and V54 nested host/coroutine calls; argument access must follow the executing coroutine; collection inside the callback must preserve the coroutine's local table and returned table; parent argument access must be restored after nested execution.
2. Explicit Rust callback error and caught Rust panic with traceback capture; nested failure must leave the parent's active argument state intact.
3. A host capture stays alive while rooted in globals, then drops exactly once after unrooting and GC. The test explicitly requires the ordinary non-quarantine GC environment rather than skipping the assertion.
4. A Function handle keeps its Lua state and capture callable after the original Lua handle drops; releasing the last Function must release the capture without a strong ownership cycle.
5. Scoped mutable callback calls through a coroutine, post-scope invalidation, and nested FnMut borrow refusal.
6. Userdata method dispatch on a coroutine, including argument positions and GC while the method body runs.
7. A public raw-registry/host-value escape retains only Rc<dyn Any> payload and the bare trampoline address after the original Lua owner drops. Reinstalling that still-valid Rust payload in a fresh raw VM must produce the original inner callable's dropped-owner error and must not call user code. No GcRef from the old heap is retained or dereferenced.

The last oracle specifically exercises the failed Weak-upgrade branch without exposing a private constructor or assuming the high-level owner was sealed. All new oracles are still source-only; common must run first and any fixture failure remains evidence. No passing count is inferred from rustfmt.

## Existing test availability

The normalized omnilua Cargo.toml lists test paths such as tests/callback_in_coroutine.rs, but those external files are not present in this checkout. They cannot be claimed as existing gates. The actual runtime lib.rs has existing unit tests for re-entry, collectable returns, dropped captures, state release and scope invalidation. Earlier excluded-lib gates also found unrelated preexisting unit-fixture compilation errors. An external common oracle avoids silently treating those listed-but-absent targets or known fixture problems as a pass. A later full unit run must retain and resolve any actual compile failure explicitly.

## Decision boundary

The source design removes a redundant wrapper object; it does not prove speed or a Pareto improvement. Correctness must be confirmed against actual arm libraries, then normal full-feature TCP and embedded Lua panels must assess cold construction, repeated captures, warm native calls and non-Lua controls. The candidate remains independent; unfavorable CPU/P99/memory or complexity results reject it. Nothing has been published or applied to the PR.

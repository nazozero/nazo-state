# Exact eager feature gate: first remote failure and narrow revision

The first actual gate used remote commit `038b5b305c42e5d9b4e2bfb0a1972b969c9b28dc`,
run `48783165635`, job `149976581967`. It failed overall. Its untouched artifact
is `16522531499`, 2,772,694 bytes, SHA256
`df3d61f2221e55a7833fd006e4025109ee98ab5503584dd118f77630170ad333`.

The all-features configuration actually completed all 16 selected exact calls.
The no-Lua configuration stopped in its ordinary-library Clippy invocation:
`database.rs:3` unconditionally imported `crate::resp::Args`, whose only use in
that file is the already Lua-gated `replicate_function` method. Cargo exited
101 for `unused-imports` under the unchanged `-D warnings` policy. No no-Lua
runtime test was executed by that attempt.

The revision adds the same `#[cfg(feature = "lua")]` to that import. It changes
no function body, public interface, enabled dependency, test, gate threshold,
worker, reactor, admission, or completion implementation. The source-equivalence
receipt retains the original ported hash and records the new candidate hash.
No lint allowance is added. The original artifact and failure remain evidence;
a new exact-tree remote gate is required to establish the no-Lua result.

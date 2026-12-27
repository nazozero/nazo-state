# Rust conventions

## Place a change by ownership

Follow the [module map](README.md). A new command can cross several boundaries.
Keep argument validation and RESP errors in the service, value edits in the storage
owner and the durable representation in the WAL codec. Reuse the existing edit
and dispatch paths. A new command alone does not justify a new crate or trait.

Use a module's opening documentation to explain what it owns and which invariant
callers rely on. Name modules for their role, such as `checkpoint` or `dispatch`.
Keep module roots focused on declarations, shared types and deliberate exports.
Use `pub(super)` for siblings and `pub(crate)` only when the crate needs it.
Keep tests with their owning crate under [tests/unit](testing.md).

## Make dependencies visible

Prefer explicit imports in production. Group imports from the same module.
Import test-only names in the test file or under `#[cfg(test)]`. Match the
feature and platform gates of the code that uses a dependency. A platform
adapter sharing its parent's private context may import that context together
when splitting it would duplicate platform selection.

Declare shared dependency versions and lint policy in the root [workspace](../../Cargo.toml).
Keep feature activation with the consuming crate. For example, the core's Vector
and JSON features select `serde_json`. A minimal core should not link it solely
because the server accepts JSON.

The `vector` feature uses the [DiskANN fork](https://github.com/nazozero/DiskANN).
Keep the fork's `main` in sync with Microsoft and merge upstream changes into
`nazo-state`. Pin both DiskANN dependencies in the [core manifest](../../crates/nazo-state/Cargo.toml)
to the same tested commit. Review the lockfile and run the vector, recovery and
release notice tests when updating that revision.

## Keep errors and costs at their boundary

Document what a successful return guarantees, how a borrow ends and which
failures leave effects visible. Preserve typed errors or `io::Error` through
storage and recovery. Translate them to protocol replies at the existing service
boundary. Test the returned error and the resulting state. A failed sync can
leave data visible even though a successful durable reply was withheld.

Keep static dispatch in the command loop and choose the backend during assembly.
Avoid allocating or formatting on successful requests. Preserve inline and cold
annotations unless a paired measurement justifies a change. The storage core
forbids unsafe code. Platform I/O that needs it must document the safety
invariant at the call site and retain the workspace unsafe-operation lint.

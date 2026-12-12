# lua-vm 0.7.6 compatibility patch

Source: https://github.com/ianm199/omnilua, published crates.io `lua-vm` 0.7.6.
MIT license; see LICENSE. `upstream.patch` is the exact diff against that
published crate's Rust sources and manifest. Only required source files and
license material are vendored; this crate is pinned by the workspace patch.

Debug names, source prefixes, display strings and argument diagnostics retain checked byte buffers throughout construction. Adds fallible execution observers shared by main and coroutine dispatch, including scoped owner callbacks restored before borrowed state expires. Catches typed memory rejection at protected-call boundaries, and accounts stack/compiler/coroutine/metadata storage. String interning builds a complete replacement before publishing it. Weak-table metatable changes reserve registry storage first. GC temporary storage consumes the precharged collection allowance and is released after each collection.

Published crate SHA-256: `9e89b5f96de681c0d29c058df50f94a6358c0f3c77b3daae8cfebb02fe369e5e`.

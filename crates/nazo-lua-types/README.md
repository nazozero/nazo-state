# lua-types 0.7.6 compatibility patch

Source: https://github.com/ianm199/omnilua, published crates.io `lua-types` 0.7.6.
MIT license; see LICENSE. `upstream.patch` is the exact diff against that
published crate's Rust sources and manifest. Only required source files and
license material are vendored; this crate is pinned by the workspace patch.

Owned runtime/syntax diagnostics reserve before formatting, and byte display no longer allocates a lossy UTF-8 intermediate. Charges Lua string payloads before object publication, preflights table replacement storage before mutation, and accounts compiler/prototype buffers. Weak-table visiting APIs let collection trace retained strings/values directly without copying a list proportional to table entries.

Published crate SHA-256: `858339c83c3717c06eb43567ae16028e14f319ae9ee64e275280eddd7d8f72da`.

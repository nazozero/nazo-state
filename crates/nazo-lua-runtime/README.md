# omnilua 0.7.6 compatibility patch

Source: https://github.com/ianm199/omnilua, published crates.io `omnilua` 0.7.6.
MIT license; see LICENSE. `upstream.patch` is the exact diff against that
published crate's Rust sources and manifest. Only required source files and
license material are vendored; this crate is pinned by the workspace patch.

Exposes budget buffers/reservations to the Redis data libraries, translates typed quota rejection through host callback boundaries, and retains multi-value buffer charges through native conversion. Provides budgeted raw string and table-pair access. The execution engine remains Rust-only; no native Lua library is linked.

Published crate SHA-256: `0c49a71dd61bb4315c5d91098ee7bb3589dd36fbce1849f31e4f3d04e0ac30d7`.

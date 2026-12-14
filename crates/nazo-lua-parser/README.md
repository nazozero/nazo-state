# lua-parse 0.7.6 compatibility patch

Source: https://github.com/ianm199/omnilua, published crates.io `lua-parse` 0.7.6.
MIT license, see LICENSE. Compare this directory's src/ and Cargo.toml
with the checksummed crate below to reproduce the local changes.

Restores Lua 5.1 numeric-pool emission and equal-zero deduplication, preserving the first zero sign in each function. Compiler constants/code/debug/scope storage is charged before growth, including boxed parser frames. Lua 5.1 numeric compatibility is exercised by the Redis differential cases and server Lua tests.

Published crate SHA-256: `b486c85b41fa1bd0d8fca48c0594d8e1a08705cea56667b6b3334edc154aad60`.

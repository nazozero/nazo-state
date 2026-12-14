# lua-stdlib 0.7.6 compatibility patch

Source: https://github.com/ianm199/omnilua, published crates.io `lua-stdlib` 0.7.6.
MIT license, see LICENSE. Compare this directory's src/ and Cargo.toml
with the checksummed crate below to reproduce the local changes.

Preserves the actual load syntax/memory status instead of collapsing it to a Boolean. Traceback/debug-name and dynamic error construction use checked buffers. Checks script-controlled output growth in string construction/format/substitution/concatenation and table concatenation; native string scans and table movement/sort loops poll the fallible observer. Input format/data copies are charged before allocation. Coroutine temporary storage uses the same checked buffers. Removes a duplicate parser input copy.

This is a private workspace patch for the Redis-compatible Lua runtime.
The only optional libraries used by workspace consumers are coroutine and debug.
It does not provide the full upstream feature set.

Published crate SHA-256: `cd273427d7a5b8a38fc05de74c63fed5a8892085e6a7a8cc8881139fd9204402`.

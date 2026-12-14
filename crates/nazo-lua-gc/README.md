# lua-gc 0.7.6 compatibility patch

Source: https://github.com/ianm199/omnilua, published crates.io `lua-gc` 0.7.6.
MIT license, see LICENSE. Compare this directory's src/ and Cargo.toml
with the checksummed crate below to reproduce the local changes.

Adds checked Buffer/Map/Set capacity growth, temporary reservations with Weak heap ownership, and a typed memory rejection caught at protected VM boundaries. Persistent mark/revisit capacity is reserved before object publication. Collection scratch has an object-count upper bound charged to the same quota; collection failure discards the incomplete mark before any later sweep. Weak/finalizer registries retain their storage on failure. The three new quota tests supplement the upstream collector tests.

Published crate SHA-256: `dfadc26dd4bcfb6593c6d52b97af80699c5061179b436cc8a74100a9642eb0fd`.

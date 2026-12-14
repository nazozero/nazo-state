# lua-lex 0.7.6 compatibility patch

Source: https://github.com/ianm199/omnilua, published crates.io `lua-lex` 0.7.6.
MIT license, see LICENSE. Compare this directory's src/ and Cargo.toml
with the checksummed crate below to reproduce the local changes.

Uses checked lexer token buffers and literal-anchor maps, so compilation shares the runtime allocation quota before copying source-sized data.

Published crate SHA-256: `ad9dc4091ef3a438d27c36cf315c1e4a7efdeff14f80f1021a284fedd8df642d`.

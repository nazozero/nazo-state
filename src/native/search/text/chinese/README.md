# Chinese Search dictionary

`words.fst` is an immutable finite-state map of the 185,370 dictionary entries
used by Chinese Search tokenization. Each key starts with a lexical class byte;
the value is its single-character frequency for the MMSEG tie breaker.
`traditional.bin` is a little-endian table of 65,536 `u16` traditional-to-simple
Chinese mappings (zero means unchanged). Both are read directly from the binary
and shared across indexes; neither is deserialized into a heap dictionary.

The data comes from the bundled Friso dictionary and character map in RediSearch
v8.12.1, commit `2cb41792d2e075ea0950172659d47f7e074dedf2`. The accompanying
Apache 2.0 license is retained from `deps/friso/LICENSE.md`. The runtime tokenizer
is independently implemented in Rust in `../chinese.rs`; it uses the four MMSEG
selection rules, mixed-word dictionaries, numeric units, and bounded BMP input
decoding required by the reference's observable tokenization.

Reproduction requires a local git repository containing that exact source
commit, the Rust toolchain, and the cached `fst =0.4.7` Rust crate:

```sh
python tools/generate_search_dictionary.py --source /path/to/RediSearch
```

The maintenance tool verifies both output SHA-256 digests before replacing the
files. It creates a temporary pure Rust builder. Normal Cargo builds do not run
the generator, compile C code, or fetch external dictionaries.

# Chinese Search dictionary

`words.fst` is an immutable finite-state map of 185,370 lexical entries. Each
key starts with a lexical class byte; its value is the single-character
frequency used by the MMSEG tie breaker. `traditional.bin` is a little-endian
table of 65,536 `u16` entries, with zero indicating no character substitution.
Both assets are read directly from the binary and shared across indexes.

## Sources and licenses

The word dictionary is generated directly from the UTF-8 lexical files of
[Friso v1.6.4-release](https://github.com/lionsoul2014/friso/tree/f10465d44bc9acaa3b84006e25c2de7eb02acc09),
commit `f10465d44bc9acaa3b84006e25c2de7eb02acc09`. The complete upstream
`LICENSE.md` is preserved as `LICENSE`, including both its Apache 2.0 text
and its appended Friso library notice. The 25 lexical files are byte-identical
to those bundled in RediSearch v8.12.1, and all selected words and frequencies
match the bundled dictionary. The canonical sorted word/frequency stream has
SHA-256 `845b65c692a092acb3c537a32dcc80b021c91d3f622ee542401836e7447c4076`.

The 2,885 base character mappings come directly from
[TongWen Core](https://github.com/tongwentang/tongwen-core/tree/3d0214a5f691a06e9c8df325dcf95de30ee50331),
commit `3d0214a5f691a06e9c8df325dcf95de30ee50331`,
`dictionaries/t2s-char.json`. The upstream MIT copyright and permission notice
is preserved as `LICENSE-TONGWEN`. The source JSON SHA-256 is
`9c72e53ddc5010348cd8ab363b693a035ba8425a1e0b7f3ab94215eb8e3ee3bf`.
Fifteen additional Search compatibility substitutions are explicitly listed
in the generator; they are separate behavior rules, not TongWen dictionary
entries. The resulting 2,900 mappings retain the reference character table.
No generator input is taken from RediSearch's compressed C data or JSON table.

The runtime tokenizer is independently implemented in Rust in `../chinese.rs`.
It uses the four MMSEG selection rules, mixed-word dictionaries, numeric units,
and bounded BMP input decoding required by the observable tokenization.

## Reproduction

Use local git repositories containing the exact source revisions, the Rust
toolchain, and the cached `fst =0.4.7` Rust crate:

```sh
python tools/generate_search_dictionary.py \
  --friso-source /path/to/friso \
  --character-source /path/to/tongwen-core
```

The tool verifies the input character file, canonical lexical stream, and both
output SHA-256 digests before replacing any assets. It preserves the complete
upstream license files and builds the FST with a temporary pure Rust package.
Normal Cargo builds do not invoke the generator or fetch external data.

Output SHA-256:

- `words.fst`: `8876e11d93e2b320267bbcaef960d60b2575dd1cc1578eaeee6047da6e6ee8d7`
- `traditional.bin`: `5e38dc082d8fdf5f814dcdbf1ec8033258045169ca70abbb7075d1cc9410344e`

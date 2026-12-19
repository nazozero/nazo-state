# Chinese Search dictionary

The 185,370 lexical entries in `words.bin` use a two-level BMP index
with shared empty pages. A little-endian u32 index length precedes the index.
Nonzero offsets into the data section select a first-character bucket, holding
a u32 single-character frequency, a u8 maximum suffix byte length, and sorted
fixed-width suffix groups with u16 counts. CJK suffixes use big-endian BMP
units for bytewise search. Classes 1–10 keep the original UTF-8 bytes.
`traditional.bin` uses the same page layout with u16 character substitutions.
Both tables are read in place without decompression or heap initialization.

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

Use local git repositories containing the exact source revisions and Python 3:

```sh
python tools/generate_search_dictionary.py \
  --friso-source /path/to/friso \
  --character-source /path/to/tongwen-core
```

The tool verifies the input character file, canonical lexical stream, and both
output SHA-256 digests before replacing any assets. It preserves the complete
upstream license files.
Normal Cargo builds do not invoke the generator or fetch external data.

Output SHA-256:

- `words.bin`: `d3ea4a4b6fcedda39d3c2568b677030cb6acee36611d5cc8bef43b73a0596988`
- `traditional.bin`: `cc0299703273a345bd7021dee8f2b51df30f8d6bf00c76fad7deb6ea71a5218d`

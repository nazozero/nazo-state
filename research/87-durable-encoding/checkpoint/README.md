# Whole-checkpoint compression using real V1 images

The source of every input is the unmodified af3f425 public API. A Rust 1.100.0, Edition 2024 executable inserts 64 `u64 -> Vec<u8>` entries individually, then opens the directory again, verifies the values and invokes `DurableStore::checkpoint`. On this schema each complete V1 image is 262,493 B (8 B magic + 20 B frame header + 262,465 B Postcard payload). The codec receives the whole actual checkpoint payload. Normal acknowledged inserts and the production checkpoint execute before export. The exporter never supplies a test dictionary or reorders keys.

| Values of 4 KiB each | Raw export B | LZ4 export B | Zstd-1 export B | Recent equal values within LZ4 offset / repeated equal values |
|---|---:|---:|---:|---:|
| 64 independent OS-random draws | 262,517 | 263,548 | 262,535 | 0 / 0 |
| One OS-random value shared by all keys | 262,517 | 5,500 | 4,440 | 63 / 63 |
| Eight OS-random values reused across keys | 262,517 | 83,333 | 33,262 | 50 / 56 |
| 32 OS-random values reused across keys | 262,517 | 198,019 | 192,785 | 17 / 32 |
| Structured text with key-specific field and repeated records | 262,517 | 2,243 | 2,814 | 0 / 0 |

These counts come from a parser of the observed checkpoint order. For each repeated full value, it measures the distance in **encoded bytes** to its nearest previous equal value. For 8 and 32 unique draws the maximum distances were 110,727 and 241,959 B. A distance inside the LZ4 block's valid offset range allows a match; hash collisions, search heuristics and the selected match can still change the actual encoding. A longer-distance duplicate may share shorter sequences with closer data. The observed ratios include input entropy within values and correlation between keys. The structured case lacks whole-value duplicates and still compresses well internally. Production hash iteration order can vary on another run.

### CPU, memory and availability

The executables use the dynamically linked LZ4 1.10.0 block default and Zstandard 1.5.7 one-shot level 1 frame. Each export and each restoration starts a distinct Python process and loads the codec afresh. The `codec_cpu_ns` timer includes destination allocation/zeroing and the FFI output-to-Python copy as well as the C transform. The raw control returns its existing source slice from that callback. Full CPU includes codec load, input read, slicing, checksums, result assembly, write, file fsync and parent-directory fsync. Child interpreter startup/import time precedes the worker timers. Both running high-water RSS and proc time include host/runtime contributions; the fresh-process `getrusage(RUSAGE_SELF).ru_maxrss` metric appears under `VmHWM_KiB` in the JSON. It cannot be interpreted as compressor workspace. Full fsync-inclusive elapsed and resource values are in `summary.tsv` and the three individual measurements per path in `receipts.jsonl`. All times are on one shared Linux/ext4 host with page cache available.

| Corpus | LZ4 encode / decode CPU µs | Zstd encode / decode CPU µs | LZ4 complete export / restore CPU µs | Zstd complete export / restore CPU µs |
|---|---:|---:|---:|---:|
| Independent | 446 / 1,164 | 583 / 418 | 1,739 / 2,629 | 2,067 / 1,673 |
| One shared value | 263 / 392 | 384 / 427 | 1,288 / 1,313 | 1,329 / 1,409 |
| Eight shared values | 384 / 432 | 557 / 397 | 1,745 / 1,654 | 1,776 / 1,276 |
| 32 shared values | 516 / 341 | 627 / 658 | 2,288 / 1,786 | 2,547 / 2,745 |
| Structured | 287 / 623 | 607 / 791 | 1,373 / 1,718 | 1,757 / 1,891 |

The original public checkpoint took 1.232–1.759 ms CPU and 2.505–3.052 ms elapsed across the five fixtures and remains payable in full. Decompression and writing the full original image precede normal availability in this restore procedure. Afterward the public V1 opener plus its first read spent 0.654–0.861 ms CPU across the 15 per-path medians. Each process then fetched all 64 keys and compared every byte with the original input. Validating all keys is separately timed. Across the 45 restores the reconstructed images also matched their corresponding originals byte-for-byte. Worker process RSS high-water was about 13–16 MiB, including interpreter. The implementation bounds encoded and decoded fixture lengths at 1 MiB. It temporarily holds the input file, its payload slice, a codec destination, a copied result and/or an assembled output, plus library state and the page cache. Raw V1 and archive coexist on export; archive and reconstructed V1 coexist on restore. The 4,440-byte result therefore describes archive capacity, not the live database's footprint or its export peak.

### Format and negative controls

The experimental archive is a standalone derivative. A 48-byte LE header includes `ECP1`, a codec ID plus three reserved zero bytes written by the fixture, the original 28-byte V1 magic and frame header, coded length and coded CRC32. Four additional bytes checksum the preceding 48 bytes. The decoder checks the metadata and the exact end of the coded region, enforces a fixture cap on the declared plain length, decodes, and checks the original V1 length, complement and payload CRC. Each of the 15 corpus/codec pairs rejects five scenarios: last-byte truncation, header-bit mutation, payload-bit mutation, a wrong original CRC with a valid recomputed outer header CRC, and a CRC-valid header declaring an inflated length above the fixture cap. CRCs cover accidental corruption, and provide no encryption or authenticity. A standalone sealed archive that is cut short fails as a unit. Production V1's incomplete final WAL handling is delegated unchanged to its own implementation after faithful restoration.

The experiment creates files in private scratch directories and verifies on reopen. It does not implement live import, backup generation selection, crash-atomic on-disk replacement, incremental reclamation, concurrent checkpoint scheduling or streaming decompression. Its output format has no production migration contract. A product decision to compress a live checkpoint would need to account for publication ordering, total bytes on the filesystem including old generations, incremental update behavior, write+fsync during replacement, lock hold time or immutable ownership, recovery-to-availability and fault injection against that actual path. The existing checkpoint must not hold every shard through extra compression on the strength of these offline results.

### Reproduce

Build the V1 executable with `engine/probe.rs` as described in this research branch, and choose a scratch directory on the filesystem being evaluated. Python 3 and installed `liblz4.so.1` and `libzstd.so.1` are required. The captured ELF SHA-256 is `fa4c3ededf3fe4aff05f42d010f39825efb060c31e3f2d0c04dc291d5ce10aea`.

```sh
python checkpoint_codec.py /path/to/probe-v1 --workdir /path/to/scratch --trials 3 > run.jsonl
python summarize.py run.jsonl > run.tsv
```

Each run draws new bytes from the OS and uses normal engine hash order. Content digests, actual ordering-distance summaries, versions and per-trial outcomes are recorded. This reproduces the procedure and tests without a fixed random fixture or a preload dictionary. Each triplet of codecs operates on exactly the same source image.

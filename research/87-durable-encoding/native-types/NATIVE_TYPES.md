# Public typed persistence fixture

The same source builds against the independently staged production and F12 engine snapshots. It uses the existing DurableStore<Key,Value> public API, the persistence feature and the locked dependency graph. Key is a structured owned Rust key; Value is a non-Clone enum with a unit variant, empty byte vector, signed integer, nested struct, UTF-8 text, option/tuple sequence, fixed boolean array and u64/u128 integer maxima. Ordinary reads access the native values. The explicit rejecting Serde branch tests an ordinary encoding error without any external resource or destructor constraints.

Each format runs three separate processes:

1. Populate through public sync calls. A four-key transaction replaces a nested value, deletes a different key, keeps an empty native value, and creates a signed minimum value with a live deadline. The checker counts exactly one newly complete checksummed frame. A following three-key transaction stages a replacement before a deliberate serialization refusal, plus a deletion. It returns InvalidData; the WAL bytes are unchanged and all three logical outcomes retain their old values. A successful write to the refused key on the same handle adds one frame.
2. Reopen after the original near deadline. Verify ten keys, seven live. Natural expiry and explicitly elapsed expiration give absences. PERSIST survives expiry of the former deadline, a renewed deadline remains live, and the mixed transaction's own deadline survives. Check two live deadline fields and the absence of a deadline after PERSIST. Run sweep, shrink_to_fit and the public checkpoint, and count one complete checksummed frame in the replacement.
3. Reopen the compacted file in a fresh process. Repeat the value, TTL, resident-count and compacted-frame checks.

The generator schedules a 2 s initial deadline and waits past it before opening the next process. The interval is solely for correctness and is excluded from all performance claims. The callback uses no G3 external-resource objects. This control says nothing about clock rollback, crash at arbitrary device write boundaries or cross-version schema migration.

With the fixture directories from engine/build.py, Rust 1.100.0 (0ef1bc386 2026-11-09) and the locked crate sources available:

```sh
sh run.sh /path/to/work | diff - receipt.txt
```

The script copies the two source snapshots into its temporary directory and places all build and database outputs there. Production and F12 receive the same test program, workload and assertions. The small independent frame walker used only for accounting checks the magic, finite record length, complement and IEEE CRC of every fixture frame. Real reconstruction and checkpointing use the public Rust store.

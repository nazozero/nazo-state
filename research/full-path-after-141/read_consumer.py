"""Materialize the same arity/size-selectable #139 consumer in a disposable checkout."""
import sys
from pathlib import Path

checkout = Path(sys.argv[1])
s = (checkout / 'research/full-path-after-138/memory.rs').read_text()
assert 'ByteStore::new(64);\n    let n = 1u64 << 20;' in s
s = s.replace('ByteStore::new(64);\n    let n = 1u64 << 20;', 'ByteStore::new(std::env::var("SHARDS").ok().and_then(|s| s.parse().ok()).unwrap_or(64));\n    let n = std::env::var("ROWS").ok().and_then(|s| s.parse().ok()).unwrap_or(1u64 << 20);')
assert 'fn reads(mode: &str, ops: usize)' in s
s = s.replace('fn reads(mode: &str, ops: usize)', 'fn reads<const K: usize>(mode: &str, ops: usize)')
assert 'let keys: [_; 8] =' in s
s = s.replace('let keys: [_; 8] =', 'let keys: [_; K] =')
assert '=> reads(&mode, ops),' in s
s = s.replace('=> reads(&mode, ops),', '=> match std::env::var("WIDTH").as_deref().unwrap_or("8") { "2" => reads::<2>(&mode, ops), "3" => reads::<3>(&mode, ops), "4" => reads::<4>(&mode, ops), "8" => reads::<8>(&mode, ops), "16" => reads::<16>(&mode, ops), "32" => reads::<32>(&mode, ops), "64" => reads::<64>(&mode, ops), _ => unreachable!(), },')
(checkout / 'examples' / 'shared_reads.rs').write_text(s)

"""Changes from H35 release code, applied separately."""
from pathlib import Path
import sys
def patch(p,b,a):
    path=root/p
    s=path.read_text()
    assert s.count(b)==1,(p,b)
    path.write_text(s.replace(b,a))
t=sys.argv[1]
root=Path(t)/'src'
assert t in ('anchor','rank','decode')
if t=='rank':
    p='byte_memory/mod.rs'
    patch(p,'''            let mut guards = tables.iter_mut().enumerate();
            let mut slot_for = [0u8; DIRECT_SHARDS];
            for (group, mut bits) in required.into_iter().enumerate() {''','''            let mut base = [0u8; DIRECT_SHARDS / 64];
            let mut taken = 0;
            for (group, mut bits) in required.into_iter().enumerate() {
                base[group] = taken as u8;''')
    patch(p,'''                    let (slot, guard) = guards.next().unwrap();
                    *guard = Some(self.shards[shard].table.read());
                    slot_for[shard] = slot as u8;''','''                    tables[taken] = Some(self.shards[shard].table.read());
                    taken += 1;''')
    patch(p,'''                *slot = slot_for[self.shard_id(hash)];''','''                let shard = self.shard_id(hash);
                let group = shard / 64;
                let lower = (1u64 << (shard % 64)) - 1;
                *slot = base[group] + (required[group] & lower).count_ones() as u8;''')
if t=='decode':
    p='native/mod.rs'
    patch(p,'''    match value {
        [ESC, ESC, ..] => Ok(&value[1..]),
        [ESC, ..] => Err(wrong_type()),
        _ => Ok(value),
    }''','''    stored_string(value).ok_or_else(wrong_type)
}

fn stored_string(value: &[u8]) -> Option<&[u8]> {
    match value {
        [ESC, ESC, ..] => Some(&value[1..]),
        [ESC, ..] => None,
        _ => Some(value),
    }''')
    p='native/string.rs'
    patch(p,'''                .map(|row| row.and_then(|s| decode_string(s).ok()))''','''                .map(|row| row.and_then(super::stored_string))''')
    patch(p,'''        self.mread(keys, |rows| {
            rows.iter().map(|v| v.map(<[u8]>::to_vec)).collect()''','''        self.0.native_read_many(keys, |rows| {
            rows.iter().map(|row| row.and_then(super::stored_string).map(<[u8]>::to_vec)).collect()''')

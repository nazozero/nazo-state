//! Precisely one canonical contiguous value; the index stores a fixed projection.
//! Width zero is the same table without the prefix. Business data stays encoded.
use ahash::RandomState;
use hashbrown::HashTable;
use parking_lot::RwLock;
struct Row<const W: usize> {
    key: Box<[u8]>,
    wire: Vec<u8>,
    head: [u8; W],
}
pub struct Cover<const W: usize> {
    hash: RandomState,
    shards: Box<[RwLock<HashTable<Row<W>>>]>,
}
impl<const W: usize> Cover<W> {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        Self {
            hash: RandomState::new(),
            shards: (0..n).map(|_| RwLock::new(HashTable::new())).collect(),
        }
    }
    fn route(&self, k: &[u8]) -> (u64, &RwLock<HashTable<Row<W>>>) {
        let h = self.hash.hash_one(k);
        (
            h,
            &self.shards[(h >> 32) as usize & (self.shards.len() - 1)],
        )
    }
    pub fn set(&self, k: &[u8], mut wire: Vec<u8>) {
        let n = wire.len().min(W);
        let mut head = [0; W];
        head[..n].copy_from_slice(&wire[..n]);
        let (h, s) = self.route(k);
        let mut table = s.write();
        if let Some(row) = table.find_mut(h, |row| row.key.as_ref() == k) {
            std::mem::swap(&mut wire, &mut row.wire);
            row.head = head;
            drop(table);
            drop(wire);
        } else {
            table.insert_unique(
                h,
                Row {
                    key: k.into(),
                    wire,
                    head,
                },
                |row| self.hash.hash_one(&*row.key),
            );
        }
    }
    fn view<R>(&self, k: &[u8], f: impl FnOnce(Option<&Row<W>>) -> R) -> R {
        let (h, s) = self.route(k);
        let table = s.read();
        f(table.find(h, |row| row.key.as_ref() == k))
    }
    pub fn prefix<R>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.view(k, |r| {
            f(r.map(|r| {
                if W == 0 {
                    r.wire.as_slice()
                } else {
                    &r.head[..W.min(r.wire.len())]
                }
            }))
        })
    }
    pub fn raw<R>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.view(k, |r| f(r.map(|r| r.wire.as_slice())))
    }
    pub fn take(&self, k: &[u8]) -> Option<Vec<u8>> {
        let (h, s) = self.route(k);
        let output = s
            .write()
            .find_entry(h, |r| r.key.as_ref() == k)
            .ok()?
            .remove()
            .0;
        Some(output.wire)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_canonical_bytes_and_index_prefix_is_atomic() {
        let db = Cover::<12>::new(1);
        db.set(b"x", vec![0; 12]);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for i in 0..5000 {
                    let n = [0, 3, 12, 194, 4096][i % 5];
                    db.set(b"x", vec![i as u8; n]);
                }
            });
            for _ in 0..2 {
                scope.spawn(|| {
                    for _ in 0..5000 {
                        db.view(b"x", |r| {
                            let r = r.unwrap();
                            let n = r.wire.len().min(12);
                            assert_eq!(&r.head[..n], &r.wire[..n]);
                        });
                    }
                });
            }
        });
    }
    #[test]
    fn removal_and_reinsertion_preserve_the_prefix_and_transfer_the_wire() {
        let db = Cover::<12>::new(4);
        for k in [b"key".as_slice(), b"key-long-binary-key", b""] {
            for n in [1000, 0, 9, 7, 12, 13, 1, 32, 999] {
                let bytes = vec![n as u8; n];
                let ptr = bytes.as_ptr();
                db.set(k, bytes.clone());
                assert_eq!(db.prefix(k, |v| v.unwrap().to_vec()), bytes[..n.min(12)]);
                let stored = db.raw(k, |v| v.unwrap().as_ptr());
                let result = db.take(k).unwrap();
                assert_eq!(result, bytes);
                assert_eq!(result.as_ptr(), stored);
                if n > 0 {
                    assert_ne!(ptr, stored);
                }
            }
        }
    }
}

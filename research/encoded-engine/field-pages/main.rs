#[cfg(not(old))]
mod cover;
#[cfg(not(old))]
mod page;
use std::{env, fs, hint::black_box, time::Instant};
struct Account {
    version: u64,
    label: Vec<u8>,
    body: Vec<u8>,
}
impl Account {
    fn wire(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.label.len() + self.body.len());
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&(self.label.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.label);
        out.extend_from_slice(&self.body);
        out
    }
    fn from_wire(mut bytes: Vec<u8>) -> Self {
        let version = u64::from_le_bytes(bytes[..8].try_into().unwrap());
        let split = 12 + u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let label = bytes[12..split].to_vec();
        bytes.copy_within(split.., 0);
        bytes.truncate(bytes.len() - split);
        Self {
            version,
            label,
            body: bytes,
        }
    }
}
fn fields<'a>(head: &[u8], tail: &'a [u8]) -> (u64, &'a [u8], &'a [u8]) {
    let v = u64::from_le_bytes(head[..8].try_into().unwrap());
    let n = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    let (label, body) = tail.split_at(n);
    (v, label, body)
}
fn verify(v: u64, label: &[u8], body: &[u8], id: u64) {
    assert_eq!(v, id);
    assert_eq!(label.first().copied(), Some(id as u8));
    assert_eq!(body.last().copied(), Some(!id as u8));
    black_box((label, body));
}
trait Engine {
    fn put(&self, key: &[u8], a: Account);
    fn projected(&self, key: &[u8]) -> u64;
    fn full(&self, key: &[u8], id: u64);
    fn raw(&self, key: &[u8]);
    fn delete(&self, key: &[u8]);
    fn take(&self, key: &[u8]) -> Account;
}

#[cfg(old)]
impl Engine for nazo_state::Store<Vec<u8>, Account> {
    fn put(&self, k: &[u8], v: Account) {
        self.insert(k.to_vec(), v);
    }
    fn projected(&self, k: &[u8]) -> u64 {
        self.read(k, |v| v.unwrap().version)
    }
    fn full(&self, k: &[u8], id: u64) {
        self.read(k, |v| {
            let v = v.unwrap();
            verify(v.version, &v.label, &v.body, id)
        })
    }
    fn raw(&self, k: &[u8]) {
        self.read(k, |v| {
            let wire = v.unwrap().wire();
            black_box(wire.as_slice());
        })
    }
    fn delete(&self, k: &[u8]) {
        assert!(self.remove(k).is_some());
    }
    fn take(&self, k: &[u8]) -> Account {
        self.remove(k).unwrap()
    }
}
#[cfg(old)]
impl Engine for nazo_state::Store<u64, Account> {
    fn put(&self, k: &[u8], v: Account) {
        self.insert(u64::from_le_bytes(k.try_into().unwrap()), v);
    }
    fn projected(&self, k: &[u8]) -> u64 {
        self.read(&u64::from_le_bytes(k.try_into().unwrap()), |v| {
            v.unwrap().version
        })
    }
    fn full(&self, k: &[u8], id: u64) {
        self.read(&u64::from_le_bytes(k.try_into().unwrap()), |v| {
            let v = v.unwrap();
            verify(v.version, &v.label, &v.body, id)
        })
    }
    fn raw(&self, k: &[u8]) {
        self.read(&u64::from_le_bytes(k.try_into().unwrap()), |v| {
            let wire = v.unwrap().wire();
            black_box(wire.as_slice());
        })
    }
    fn delete(&self, k: &[u8]) {
        assert!(
            self.remove(&u64::from_le_bytes(k.try_into().unwrap()))
                .is_some()
        );
    }
    fn take(&self, k: &[u8]) -> Account {
        self.remove(&u64::from_le_bytes(k.try_into().unwrap()))
            .unwrap()
    }
}

#[cfg(not(old))]
impl Engine for nazo_state::ByteStore {
    fn put(&self, k: &[u8], v: Account) {
        let wire = v.wire();
        self.update(k, |_| (nazo_state::Change::set(wire), ()))
            .unwrap();
    }
    fn projected(&self, k: &[u8]) -> u64 {
        self.read(k, |v| {
            u64::from_le_bytes(v.unwrap()[..8].try_into().unwrap())
        })
    }
    fn full(&self, k: &[u8], id: u64) {
        self.read(k, |v| {
            let (h, t) = v.unwrap().split_at(12);
            let (v, l, b) = fields(h, t);
            verify(v, l, b, id);
        })
    }
    fn raw(&self, k: &[u8]) {
        self.read(k, |b| {
            black_box(b.unwrap());
        });
    }
    fn delete(&self, k: &[u8]) {
        assert!(self.delete(k).unwrap());
    }
    fn take(&self, k: &[u8]) -> Account {
        Account::from_wire(self.take(k).unwrap())
    }
}
#[cfg(not(old))]
impl<const W: usize, const I: usize> Engine for page::Pages<W, I> {
    fn put(&self, k: &[u8], v: Account) {
        let mut head = [0u8; 12];
        head[..8].copy_from_slice(&v.version.to_le_bytes());
        head[8..].copy_from_slice(&(v.label.len() as u32).to_le_bytes());
        self.set_parts(k, &head, &v.label, &v.body);
    }
    fn projected(&self, k: &[u8]) -> u64 {
        self.project(k, |head| {
            u64::from_le_bytes(head.unwrap()[..8].try_into().unwrap())
        })
    }
    fn full(&self, k: &[u8], id: u64) {
        self.read(k, |row| {
            let (h, t) = row.unwrap();
            let (v, l, b) = fields(h, t);
            verify(v, l, b, id);
        })
    }
    fn raw(&self, k: &[u8]) {
        self.read(k, |r| {
            let (h, t) = r.unwrap();
            let wire = [h, t].concat();
            black_box(wire.as_slice());
        });
    }
    fn delete(&self, k: &[u8]) {
        self.remove(k, false);
    }
    fn take(&self, k: &[u8]) -> Account {
        Account::from_wire(self.remove(k, true).unwrap())
    }
}

#[cfg(not(old))]
impl<const W: usize> Engine for cover::Cover<W> {
    fn put(&self, k: &[u8], a: Account) {
        self.set(k, a.wire());
    }
    fn projected(&self, k: &[u8]) -> u64 {
        self.prefix(k, |h| {
            u64::from_le_bytes(h.unwrap()[..8].try_into().unwrap())
        })
    }
    fn full(&self, k: &[u8], id: u64) {
        self.raw(k, |r| {
            let (h, t) = r.unwrap().split_at(12);
            let (v, l, b) = fields(h, t);
            verify(v, l, b, id);
        })
    }
    fn raw(&self, k: &[u8]) {
        self.raw(k, |v| {
            black_box(v.unwrap());
        });
    }
    fn delete(&self, k: &[u8]) {
        assert!(self.take(k).is_some());
    }
    fn take(&self, k: &[u8]) -> Account {
        Account::from_wire(self.take(k).unwrap())
    }
}
fn pss() -> u64 {
    fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find_map(|s| s.strip_prefix("Pss:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn measure(phase: &str, n: usize, mut f: impl FnMut(usize)) {
    let mut samples = Vec::new();
    let start = Instant::now();
    for i in 0..n {
        if i % 64 == 0 {
            let t = Instant::now();
            f(i);
            samples.push(t.elapsed().as_nanos());
        } else {
            f(i);
        }
    }
    let ns = start.elapsed().as_nanos();
    samples.sort_unstable();
    println!(
        "{phase},{n},{ns},{},{},{}",
        pss(),
        samples[samples.len() * 95 / 100],
        samples[samples.len() * 99 / 100]
    );
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Dense,
    Mixed,
    Large,
}
fn key(id: u64, shape: Shape, buf: &mut [u8; 64]) -> &[u8] {
    let n = if shape == Shape::Mixed {
        [8, 15, 29, 60][id as usize % 4]
    } else {
        8
    };
    buf[..8].copy_from_slice(&id.to_le_bytes());
    for (i, b) in buf[8..n].iter_mut().enumerate() {
        *b = (id as u8).wrapping_add(i as u8);
    }
    &buf[..n]
}
fn account(id: u64, shape: Shape, rev: usize) -> Account {
    let i = (id as usize).wrapping_mul(97) + rev;
    let (label, body) = match shape {
        Shape::Dense => (7, if rev % 2 == 0 { 512 } else { 1024 }),
        Shape::Mixed => (
            [1, 7, 2, 131, 35][i % 5],
            [1, 7, 63, 19, 129, 4096, 193][i % 7],
        ),
        Shape::Large => ([3, 37][i % 2], if rev % 2 == 0 { 65536 } else { 131072 }),
    };
    Account {
        version: id,
        label: vec![id as u8; label],
        body: vec![!id as u8; body],
    }
}
fn run(db: impl Engine, shape: Shape) {
    let n = match shape {
        Shape::Dense => 65536,
        Shape::Mixed => 32768,
        Shape::Large => 512,
    };
    let r = |i: usize| (i.wrapping_mul(2654435761) & (n - 1)) as u64;
    measure("load", n, |i| {
        let id = i as u64;
        db.put(key(id, shape, &mut [0; 64]), account(id, shape, 0));
    });
    measure("project", n * 16, |i| {
        let id = r(i);
        assert_eq!(db.projected(key(id, shape, &mut [0; 64])), id);
    });
    measure("borrow_fields", n * 4, |i| {
        let id = r(i);
        db.full(key(id, shape, &mut [0; 64]), id);
    });
    measure("borrow_wire", n, |i| {
        let id = r(i);
        db.raw(key(id, shape, &mut [0; 64]));
    });
    measure("resize", n * 2, |i| {
        let id = r(i);
        db.put(key(id, shape, &mut [0; 64]), account(id, shape, 1 + i / n));
    });
    measure("thin", n, |i| {
        if i % 16 != 0 {
            db.delete(key(i as u64, shape, &mut [0; 64]));
        }
    });
    measure("sparse_project", n, |i| {
        let id = (r(i) & !15) as u64;
        assert_eq!(db.projected(key(id, shape, &mut [0; 64])), id);
    });
    measure("take_owned_fields", n / 16, |i| {
        let id = (i * 16) as u64;
        let a = db.take(key(id, shape, &mut [0; 64]));
        verify(a.version, &a.label, &a.body, id);
        black_box(a);
    });
}
fn ownership() {
    for n in [8, 60] {
        let key = vec![7u8; n];
        let source = vec![42u8; 65536];
        let before = source.as_ptr();
        #[cfg(old)]
        {
            let db = nazo_state::Store::<Vec<u8>, Account>::with_shards(0, 1);
            db.insert(
                key.to_vec(),
                Account {
                    version: 7,
                    label: vec![1],
                    body: source,
                },
            );
            let stored = db.read(key.as_slice(), |r| r.unwrap().body.as_ptr());
            let out = db.remove(key.as_slice()).unwrap();
            println!(
                "native_body,{n},{},{}",
                before == stored,
                stored == out.body.as_ptr()
            );
        }
        #[cfg(not(old))]
        {
            let db = nazo_state::ByteStore::new(1);
            db.update(&key, |_| (nazo_state::Change::set(source), ()))
                .unwrap();
            let stored = db.read(&key, |r| r.unwrap().as_ptr());
            let out = db.take(&key).unwrap();
            println!(
                "current_wire,{n},{},{}",
                before == stored,
                stored == out.as_ptr()
            );
            let covered = cover::Cover::<12>::new(1);
            let buffer = vec![0xab; 65536];
            let input = buffer.as_ptr();
            covered.set(&key, buffer);
            let stored = covered.raw(&key, |v| v.unwrap().as_ptr());
            let exported = covered.take(&key).unwrap();
            println!(
                "cover_wire,{n},{},{}",
                input == stored,
                stored == exported.as_ptr()
            );
            let head = [8; 12];
            let cold = vec![7; 65536];
            let raw = cold.as_ptr();
            let pages = page::Pages::<12>::new(1);
            pages.set_parts(&key, &head, &cold, &[]);
            let stored = pages.read(&key, |row| row.unwrap().1.as_ptr());
            let out = pages.remove(&key, true).unwrap();
            println!(
                "page_cold,{n},{},{}",
                raw == stored,
                stored == out[12..].as_ptr()
            );
            let indexed = page::Pages::<0, 12>::new(1);
            indexed.set_parts(&key, &head, &cold, &[]);
            let stored = indexed.read(&key, |row| row.unwrap().1.as_ptr());
            let out = indexed.remove(&key, true).unwrap();
            println!(
                "indexed_cold,{n},{},{}",
                raw == stored,
                stored == out[12..].as_ptr()
            );
        }
    }
}
fn main() {
    let mode = env::args().nth(1).unwrap();
    if mode == "ownership" {
        return ownership();
    }
    let shape = match env::args().nth(2).unwrap().as_str() {
        "dense" => Shape::Dense,
        "mixed" => Shape::Mixed,
        "large" => Shape::Large,
        _ => panic!(),
    };
    #[cfg(old)]
    {
        match mode.as_str() {
            "native" => run(
                nazo_state::Store::<Vec<u8>, Account>::with_shards(0, 256),
                shape,
            ),
            "native64" if shape != Shape::Mixed => run(
                nazo_state::Store::<u64, Account>::with_shards(0, 256),
                shape,
            ),
            _ => panic!(),
        }
    }
    #[cfg(not(old))]
    {
        match mode.as_str() {
            "current" => run(nazo_state::ByteStore::new(256), shape),
            "page" => run(page::Pages::<12>::new(256), shape),
            "cover0" => run(cover::Cover::<0>::new(256), shape),
            "cover12" => run(cover::Cover::<12>::new(256), shape),
            "indexed" => run(page::Pages::<0, 12>::new(256), shape),
            _ => panic!(),
        }
    }
}

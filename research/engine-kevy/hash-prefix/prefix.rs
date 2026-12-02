use std::collections::hash_map::{DefaultHasher, RandomState};
use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::OnceLock;

// Cache only the hasher state after a length word. No bytes from a key enter the
// shared state. The next write must be a slice of that length to use the cache.
pub(crate) struct PrefixBuilder {
    seed: RandomState,
    common: OnceLock<(usize, DefaultHasher)>,
}

impl PrefixBuilder {
    pub(crate) fn from_seed(seed: RandomState) -> Self {
        Self { seed, common: OnceLock::new() }
    }

    #[inline]
    fn after_length(&self, n: usize) -> DefaultHasher {
        let mut h = self.seed.build_hasher();
        h.write_usize(n);
        h
    }
}

struct Stream<'a> {
    source: &'a PrefixBuilder,
    first: Option<usize>,
    inner: Option<DefaultHasher>,
}

impl Stream<'_> {
    #[inline]
    fn materialize(&mut self) -> &mut DefaultHasher {
        self.inner.get_or_insert_with(|| {
            self.first.take().map_or_else(|| self.source.seed.build_hasher(), |n| self.source.after_length(n))
        })
    }
}

impl Hasher for Stream<'_> {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        if self.first == Some(bytes.len()) && !bytes.is_empty() {
            let n = self.first.take().unwrap();
            let cached = self.source.common.get_or_init(|| (n, self.source.after_length(n)));
            self.inner = Some(if cached.0 == n { cached.1.clone() } else { self.source.after_length(n) });
        }
        self.materialize().write(bytes);
    }

    #[inline]
    fn write_usize(&mut self, n: usize) {
        if self.inner.is_none() && self.first.is_none() {
            self.first = Some(n);
        } else {
            self.materialize().write_usize(n);
        }
    }

    #[inline]
    fn finish(&self) -> u64 {
        if let Some(h) = &self.inner {
            h.finish()
        } else if let Some(n) = self.first {
            self.source.after_length(n).finish()
        } else {
            self.source.seed.build_hasher().finish()
        }
    }
}

impl BuildHasher for PrefixBuilder {
    type Hasher = DefaultHasher;

    fn build_hasher(&self) -> DefaultHasher {
        self.seed.build_hasher()
    }

    #[inline]
    fn hash_one<T: Hash>(&self, key: T) -> u64 {
        let mut s = Stream { source: self, first: None, inner: None };
        key.hash(&mut s);
        s.finish()
    }
}

pub(crate) fn verify() {
    fn same<T: Hash>(seed: &RandomState, candidate: &PrefixBuilder, value: T) {
        assert_eq!(seed.hash_one(&value), candidate.hash_one(&value));
        let mut standard = candidate.build_hasher();
        value.hash(&mut standard);
        assert_eq!(standard.finish(), candidate.hash_one(value));
    }
    for init in [1, 7, 16, 31, 64, 255] {
        let seed = RandomState::new();
        let candidate = PrefixBuilder::from_seed(seed.clone());
        same(&seed, &candidate, vec![7u8; init]);
        assert_eq!(candidate.common.get().unwrap().0, init);
        for n in 0usize..=257 {
            let bytes: Vec<_> = (0..n).map(|i| (i*13+n) as u8).collect();
            same(&seed, &candidate, n);
            same(&seed, &candidate, bytes.as_slice());
            same(&seed, &candidate, &bytes);
            same(&seed, &candidate, format!("key/{n}"));
            same(&seed, &candidate, (n, bytes.as_slice(), 0u32, n as u128));
        }
        same(&seed, &candidate, ());
        same(&seed, &candidate, [5u8; 16]);
    }
}

//! Measurement support; none of this instrumentation enters the state engine.
use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasher, BuildHasherDefault, Hash, Hasher};
use std::hint::black_box;
use std::time::Instant;

pub type Sip = BuildHasherDefault<DefaultHasher>;
pub type Fold = foldhash::fast::FixedState;

pub trait Seeded: BuildHasher + Clone {
    fn seeded(seed: u64) -> Self;
}
impl Seeded for Fold {
    fn seeded(seed: u64) -> Self {
        Self::with_seed(seed)
    }
}
impl Seeded for Sip {
    fn seeded(_: u64) -> Self {
        Self::default()
    }
}

#[inline]
pub fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub trait Key: Eq + Hash {
    fn make(id: u64) -> Self;
}
impl Key for u64 {
    fn make(id: u64) -> Self {
        mix(id)
    }
}

/// Long keys share a prefix or differ at the front; all keys still hash in full.
#[derive(Eq, PartialEq)]
pub struct Bytes<const N: usize, const PREFIX: bool>(pub Vec<u8>);
impl<const N: usize, const PREFIX: bool> Key for Bytes<N, PREFIX> {
    fn make(id: u64) -> Self {
        assert!(N >= 8);
        let mut data = vec![0x91; N];
        let offset = if PREFIX { N - 8 } else { 0 };
        data[offset..offset + 8].copy_from_slice(&mix(id).to_le_bytes());
        Self(data)
    }
}
impl<const N: usize, const PREFIX: bool> Hash for Bytes<N, PREFIX> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

/// Values deliberately have no Clone implementation.
pub trait Payload {
    fn make(id: u64) -> Self;
    fn id(&self) -> u64;
    fn word(&self) -> u64;
    fn valid(&self) -> bool;
}
pub struct Owned {
    id: u64,
    data: Vec<u8>,
}
impl Payload for Owned {
    fn make(id: u64) -> Self {
        let mut data = vec![id as u8; 64];
        data[56..].copy_from_slice(&mix(id).to_le_bytes());
        Self { id, data }
    }
    #[inline]
    fn id(&self) -> u64 {
        self.id
    }
    #[inline]
    fn word(&self) -> u64 {
        self.id ^ u64::from_le_bytes(self.data[56..].try_into().unwrap())
    }
    fn valid(&self) -> bool {
        self.data.len() == 64
            && self.data[..56].iter().all(|&b| b == self.id as u8)
            && self.word() == expected_word(self.id)
    }
}
pub struct Large {
    id: u64,
    data: [u64; 31],
}
impl Payload for Large {
    fn make(id: u64) -> Self {
        Self {
            id,
            data: [mix(id); 31],
        }
    }
    #[inline]
    fn id(&self) -> u64 {
        self.id
    }
    #[inline]
    fn word(&self) -> u64 {
        self.id ^ self.data[30]
    }
    fn valid(&self) -> bool {
        self.data.iter().all(|&x| x == mix(self.id))
    }
}
impl Payload for Box<Large> {
    fn make(id: u64) -> Self {
        Box::new(Large::make(id))
    }
    fn id(&self) -> u64 {
        self.as_ref().id()
    }
    fn word(&self) -> u64 {
        self.as_ref().word()
    }
    fn valid(&self) -> bool {
        self.as_ref().valid()
    }
}
#[inline]
pub fn expected_word(id: u64) -> u64 {
    id ^ mix(id)
}

pub fn permutation(n: usize, seed: u64) -> Vec<usize> {
    let mut result: Vec<_> = (0..n).collect();
    let mut state = seed;
    for i in (1..n).rev() {
        state = mix(state.wrapping_add(0x9e37_79b9_7f4a_7c15));
        result.swap(i, state as usize % (i + 1));
    }
    result
}

pub fn cpu_ns() -> u128 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: CLOCK_PROCESS_CPUTIME_ID writes exactly one initialized timespec.
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
    assert_eq!(rc, 0);
    ts.tv_sec as u128 * 1_000_000_000 + ts.tv_nsec as u128
}
pub fn measure<R>(f: impl FnOnce() -> R) -> (R, u128, u128) {
    let before_cpu = cpu_ns();
    let start = Instant::now();
    let result = black_box(f());
    let elapsed = start.elapsed().as_nanos();
    let cpu = cpu_ns() - before_cpu;
    (result, elapsed, cpu)
}
pub fn memory() -> (u64, u64) {
    let data = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let find = |name: &str| -> u64 {
        data.lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            * 1024
    };
    (find("Rss:"), find("Pss:"))
}

pub struct Context<'a> {
    pub map: &'a str,
    pub hasher: &'a str,
    pub key: &'a str,
    pub value: &'a str,
    pub n: usize,
    pub seed: u64,
    pub shards: usize,
    pub sampling: &'a str,
}
impl Context<'_> {
    #[allow(clippy::too_many_arguments)]
    pub fn row(
        &self,
        phase: &str,
        ops: usize,
        elapsed: u128,
        cpu: u128,
        checksum: u64,
        len: usize,
        capacity: usize,
        bytes: usize,
    ) {
        let (rss, pss) = memory();
        let capacity = if capacity == usize::MAX {
            "null".to_owned()
        } else {
            capacity.to_string()
        };
        let bytes = if bytes == usize::MAX {
            "null".to_owned()
        } else {
            bytes.to_string()
        };
        println!(
            "{{\"kind\":\"batch\",\"map\":\"{}\",\"hasher\":\"{}\",\"key\":\"{}\",\"value\":\"{}\",\"n\":{},\"seed\":{},\"shards\":{},\"sampling\":\"{}\",\"phase\":\"{}\",\"ops\":{},\"elapsed_ns\":{},\"cpu_ns\":{},\"checksum\":{},\"len\":{},\"capacity\":{},\"table_bytes\":{},\"rss_bytes\":{},\"pss_bytes\":{}}}",
            self.map,
            self.hasher,
            self.key,
            self.value,
            self.n,
            self.seed,
            self.shards,
            self.sampling,
            phase,
            ops,
            elapsed,
            cpu,
            checksum,
            len,
            capacity,
            bytes,
            rss,
            pss
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_payloads_and_permutation() {
        for id in 0..1000 {
            for value in [
                Owned::make(id).word(),
                Large::make(id).word(),
                Box::<Large>::make(id).word(),
            ] {
                assert_eq!(value, expected_word(id));
            }
            assert!(Owned::make(id).valid());
            assert!(Large::make(id).valid());
        }
        let mut order = permutation(10000, 17);
        order.sort_unstable();
        assert_eq!(order, (0..10000).collect::<Vec<_>>());
    }
}

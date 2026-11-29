//! One process, one map, a reconstructible variable-key allocation lifecycle.
//!
//! Usage: memory_lifecycle <orbit|explicit|residue|hashbrown_boxed> [n]
//! Default n=131072. This is not a latency benchmark or a production reclaimer.
//! RSS/PSS include code, allocator state, and common checking buffers. Their
//! difference from requested live bytes is NOT an exact fragmentation metric.
//! Post-drop RSS is process/allocator retention, not remaining live map data.
#![forbid(unsafe_code)]

use hashbrown::HashMap;
use line_orbits::{ExplicitMap, LineMap, OrbitMap, ResidueMap};
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::fs::File;
use std::hash::BuildHasherDefault;
use std::io::{self, BufWriter, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

type HashBuilder = BuildHasherDefault<DefaultHasher>;
type Key = Box<[u8]>;

static CREATED: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);

/// The Drop implementation prevents a Clone/Copy payload substitution, while
/// counters live outside the allocation and do not enlarge the native object.
#[repr(C)]
struct Payload {
    id: u64,
    generation: u64,
    pad: [u8; 16],
}

impl Payload {
    fn new(id: usize, generation: usize) -> Self {
        CREATED.fetch_add(1, Ordering::Relaxed);
        Self {
            id: id as u64,
            generation: generation as u64,
            pad: [(id ^ generation) as u8; 16],
        }
    }

    fn check(&self, id: usize, generation: usize) {
        assert_eq!(self.id, id as u64);
        assert_eq!(self.generation, generation as u64);
        assert!(self.pad.iter().all(|&byte| byte == (id ^ generation) as u8));
    }
}

impl Drop for Payload {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

/// No trace owns a second copy of any key. Queries use this bounded stack
/// buffer; only an inserted map key allocates its complete byte sequence.
struct KeyScratch([u8; 256]);

impl KeyScratch {
    fn make(&mut self, id: usize, generation: usize) -> &[u8] {
        let length = key_length(id, generation);
        self.0[..length].fill(0x5a ^ generation as u8);
        self.0[length - 16..length - 8].copy_from_slice(&(generation as u64).to_le_bytes());
        self.0[length - 8..length].copy_from_slice(&(id as u64).to_le_bytes());
        &self.0[..length]
    }
}

fn key_length(id: usize, generation: usize) -> usize {
    let original = (id % 241) * 73 % 241;
    // The second-generation offset is never zero modulo 241. Every reinserted
    // key changes size, not only its contents, across the range 16..=256.
    let offset = if generation == 0 { 0 } else { 121 + id % 7 };
    16 + (original + offset) % 241
}

#[derive(Default)]
struct Requested {
    directory: usize,
    auxiliary: usize,
    nodes: usize,
}

trait MemoryMap: Sized {
    fn new(capacity: usize) -> Self;
    fn get(&self, key: &[u8]) -> Option<&Payload>;
    fn insert(&mut self, key: Key, value: Payload) -> Option<Payload>;
    fn remove(&mut self, key: &[u8]) -> Option<Payload>;
    fn len(&self) -> usize;
    fn capacity(&self) -> usize;
    fn shrink(&mut self);
    fn requested(&self) -> Requested;
}

impl<const ORBIT: bool, const RESIDUE: bool> MemoryMap
    for LineMap<Key, Payload, HashBuilder, ORBIT, RESIDUE>
{
    fn new(capacity: usize) -> Self {
        Self::with_capacity_and_hasher(capacity, HashBuilder::default())
    }
    fn get(&self, key: &[u8]) -> Option<&Payload> {
        LineMap::get(self, key)
    }
    fn insert(&mut self, key: Key, value: Payload) -> Option<Payload> {
        LineMap::insert(self, key, value)
    }
    fn remove(&mut self, key: &[u8]) -> Option<Payload> {
        LineMap::remove(self, key)
    }
    fn len(&self) -> usize {
        LineMap::len(self)
    }
    fn capacity(&self) -> usize {
        LineMap::capacity(self)
    }
    fn shrink(&mut self) {
        self.shrink_to_fit();
    }
    fn requested(&self) -> Requested {
        let footprint = self.footprint();
        Requested {
            directory: footprint.directory_bytes,
            auxiliary: footprint.overflow_bytes,
            nodes: footprint.node_bytes,
        }
    }
}

impl MemoryMap for HashMap<Key, Box<Payload>, HashBuilder> {
    fn new(capacity: usize) -> Self {
        Self::with_capacity_and_hasher(capacity, HashBuilder::default())
    }
    fn get(&self, key: &[u8]) -> Option<&Payload> {
        HashMap::get(self, key).map(Box::as_ref)
    }
    fn insert(&mut self, key: Key, value: Payload) -> Option<Payload> {
        match self.entry(key) {
            hashbrown::hash_map::Entry::Occupied(mut entry) => {
                Some(std::mem::replace(entry.get_mut().as_mut(), value))
            }
            hashbrown::hash_map::Entry::Vacant(entry) => {
                entry.insert(Box::new(value));
                None
            }
        }
    }
    fn remove(&mut self, key: &[u8]) -> Option<Payload> {
        HashMap::remove(self, key).map(|value| *value)
    }
    fn len(&self) -> usize {
        HashMap::len(self)
    }
    fn capacity(&self) -> usize {
        HashMap::capacity(self)
    }
    fn shrink(&mut self) {
        self.shrink_to_fit();
    }
    fn requested(&self) -> Requested {
        Requested {
            directory: self.allocation_size(),
            auxiliary: 0,
            nodes: self.len() * std::mem::size_of::<Payload>(),
        }
    }
}

#[derive(Default)]
struct ProcessMemory {
    read_ok: bool,
    rss: Option<usize>,
    pss: Option<usize>,
    private_anon: Option<usize>,
    anonymous: Option<usize>,
    pss_anon: Option<usize>,
    private_clean: Option<usize>,
    private_dirty: Option<usize>,
}

impl ProcessMemory {
    fn read(buffer: &mut String) -> Self {
        buffer.clear();
        let mut sample = Self::default();
        let result =
            File::open("/proc/self/smaps_rollup").and_then(|mut file| file.read_to_string(buffer));
        if result.is_err() {
            return sample;
        }
        sample.read_ok = true;
        for line in buffer.lines() {
            let Some((name, raw)) = line.split_once(':') else {
                continue;
            };
            let mut words = raw.split_whitespace();
            let value = words.next().and_then(|number| number.parse::<usize>().ok());
            let value = if words.next() == Some("kB") {
                value.and_then(|number| number.checked_mul(1024))
            } else {
                None
            };
            match name {
                "Rss" => sample.rss = value,
                "Pss" => sample.pss = value,
                // Ordinary smaps_rollup does not expose this exact partition.
                // Do not rename Private_Dirty or Anonymous as private anonymous.
                "Private_Anon" | "Private_Anonymous" => sample.private_anon = value,
                "Anonymous" => sample.anonymous = value,
                "Pss_Anon" => sample.pss_anon = value,
                "Private_Clean" => sample.private_clean = value,
                "Private_Dirty" => sample.private_dirty = value,
                _ => {}
            }
        }
        sample
    }
}

struct Optional(Option<usize>);
impl fmt::Display for Optional {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(value) => write!(formatter, "{value}"),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Copy)]
enum State {
    Built,
    Deleted,
    Mixed,
}

fn check<M: MemoryMap>(map: &M, n: usize, state: State, addresses: &[usize]) -> usize {
    let mut scratch = KeyScratch([0; 256]);
    let mut checked = 0;
    for (id, &expected_address) in addresses.iter().enumerate().take(n) {
        if matches!(state, State::Deleted) && id % 2 == 0 {
            assert!(map.get(scratch.make(id, 0)).is_none());
            continue;
        }
        let generation = usize::from(matches!(state, State::Mixed) && id % 2 == 0);
        let value = map
            .get(scratch.make(id, generation))
            .expect("missing exact key");
        value.check(id, generation);
        assert_eq!(value as *const Payload as usize, expected_address);
        checked += 1;
        if generation == 1 {
            assert!(
                map.get(scratch.make(id, 0)).is_none(),
                "deleted old key survived"
            );
        }
    }
    let expected_live = if matches!(state, State::Deleted) {
        n / 2
    } else {
        n
    };
    assert_eq!(map.len(), expected_live);
    assert_eq!(
        CREATED.load(Ordering::Relaxed) - DROPPED.load(Ordering::Relaxed),
        map.len()
    );
    checked
}

struct Reporter<W> {
    out: W,
    proc_buffer: String,
    structure: &'static str,
    n: usize,
    checker_address_bytes: usize,
}

impl<W: Write> Reporter<W> {
    fn row<M: MemoryMap>(
        &mut self,
        stage: &str,
        map: Option<&M>,
        key_bytes: usize,
        address_checks: usize,
    ) -> io::Result<()> {
        let requested = map.map_or_else(Requested::default, MemoryMap::requested);
        let live = map.map_or(0, MemoryMap::len);
        let capacity = map.map_or(0, MemoryMap::capacity);
        let total = requested.directory + requested.auxiliary + requested.nodes + key_bytes;
        let memory = ProcessMemory::read(&mut self.proc_buffer);
        writeln!(
            self.out,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            self.structure,
            self.n,
            std::process::id(),
            stage,
            live,
            capacity,
            requested.directory,
            requested.auxiliary,
            requested.nodes,
            key_bytes,
            total,
            self.checker_address_bytes,
            self.proc_buffer.capacity(),
            address_checks,
            CREATED.load(Ordering::Relaxed),
            DROPPED.load(Ordering::Relaxed),
            memory.read_ok,
            Optional(memory.rss),
            Optional(memory.pss),
            Optional(memory.private_anon),
            Optional(memory.anonymous),
            Optional(memory.pss_anon),
            Optional(memory.private_clean),
            Optional(memory.private_dirty)
        )?;
        self.out.flush()
    }
}

fn run<M: MemoryMap>(structure: &'static str, n: usize) -> io::Result<()> {
    assert_eq!(std::mem::size_of::<Payload>(), 32);
    // Write every instrumentation page before the baseline. A lazy zeroed Vec
    // would otherwise charge later address-checker page faults to the map.
    let mut addresses: Vec<usize> = (0..n).collect();
    for (id, address) in addresses.iter_mut().enumerate() {
        *std::hint::black_box(address) = id;
    }
    let mut reporter = Reporter {
        out: BufWriter::new(io::stdout().lock()),
        proc_buffer: String::with_capacity(8192),
        structure,
        n,
        checker_address_bytes: addresses.capacity() * std::mem::size_of::<usize>(),
    };
    writeln!(
        reporter.out,
        "structure,n,pid,stage,logical_live,capacity,requested_directory_bytes,requested_auxiliary_bytes,requested_node_bytes,requested_key_bytes,requested_map_total_bytes,checker_address_bytes,proc_buffer_bytes,address_checks,values_created,values_dropped,proc_read_ok,rss_bytes,pss_bytes,private_anon_bytes,anonymous_bytes,pss_anon_bytes,private_clean_bytes,private_dirty_bytes"
    )?;
    reporter.out.flush()?;
    let _ = ProcessMemory::read(&mut reporter.proc_buffer);
    reporter.row::<M>("before", None, 0, 0)?;

    let mut scratch = KeyScratch([0; 256]);
    let mut map = M::new(n);
    let mut key_bytes = 0;
    for (id, address) in addresses.iter_mut().enumerate() {
        let key = scratch.make(id, 0);
        key_bytes += key.len();
        assert!(
            map.insert(key.to_vec().into_boxed_slice(), Payload::new(id, 0))
                .is_none()
        );
        *address = map.get(key).unwrap() as *const Payload as usize;
    }
    let checks = check(&map, n, State::Built, &addresses);
    reporter.row("build", Some(&map), key_bytes, checks)?;

    for id in (0..n).step_by(2) {
        let key = scratch.make(id, 0);
        let removed = map.remove(key).expect("missing key during delete_half");
        removed.check(id, 0);
        key_bytes -= key.len();
        drop(removed);
    }
    assert_eq!(DROPPED.load(Ordering::Relaxed), n.div_ceil(2));
    let checks = check(&map, n, State::Deleted, &addresses);
    reporter.row("delete_half", Some(&map), key_bytes, checks)?;

    map.shrink();
    let checks = check(&map, n, State::Deleted, &addresses);
    reporter.row("shrink", Some(&map), key_bytes, checks)?;

    for id in (0..n).step_by(2) {
        let key = scratch.make(id, 1);
        assert_ne!(key.len(), key_length(id, 0));
        key_bytes += key.len();
        assert!(
            map.insert(key.to_vec().into_boxed_slice(), Payload::new(id, 1))
                .is_none()
        );
        addresses[id] = map.get(key).unwrap() as *const Payload as usize;
    }
    let checks = check(&map, n, State::Mixed, &addresses);
    reporter.row("reinsert_mixed", Some(&map), key_bytes, checks)?;

    drop(map);
    assert_eq!(CREATED.load(Ordering::Relaxed), n + n.div_ceil(2));
    assert_eq!(
        DROPPED.load(Ordering::Relaxed),
        CREATED.load(Ordering::Relaxed)
    );
    // Keep common instrumentation alive just as at "before". Remaining RSS
    // belongs to process/allocator state; all map-native Values were dropped.
    reporter.row::<M>("drop", None, 0, 0)?;
    std::hint::black_box(addresses);
    Ok(())
}

fn main() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let structure = arguments
        .next()
        .expect("usage: memory_lifecycle <orbit|explicit|residue|hashbrown_boxed> [n]");
    let n = arguments.next().map_or(131_072, |value| {
        value.parse().expect("n must be an unsigned integer")
    });
    assert!(arguments.next().is_none(), "too many arguments");
    match structure.as_str() {
        "orbit" => run::<OrbitMap<Key, Payload, HashBuilder>>("orbit", n),
        "explicit" => run::<ExplicitMap<Key, Payload, HashBuilder>>("explicit", n),
        "residue" => run::<ResidueMap<Key, Payload, HashBuilder>>("residue", n),
        "hashbrown_boxed" => run::<HashMap<Key, Box<Payload>, HashBuilder>>("hashbrown_boxed", n),
        _ => panic!("unknown structure; choose orbit, explicit, residue, or hashbrown_boxed"),
    }
}

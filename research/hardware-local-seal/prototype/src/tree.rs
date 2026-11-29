//! Same fixed tree and packed word as Issue #25, without diagnostic stepping.
//! RA=true: every writer installation Release, first collection Acquire,
//! validation Relaxed. See the independent serial-writer-prefix proof.

use residual_publication_research::parent;
use residual_publication_research::seal::{MAX_GENERATION, Summary, Word};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

struct Shared {
    cells: Box<[AtomicU64]>,
}

pub struct Writer<const RA: bool> {
    shared: Arc<Shared>,
    generation: u32,
}

#[derive(Clone)]
pub struct Reader<const RA: bool> {
    shared: Arc<Shared>,
}

fn pack(base: u16, delta: u16, generation: u32, sealed: bool) -> u64 {
    u64::from(base)
        | (u64::from(delta) << 16)
        | (u64::from(generation) << 32)
        | (u64::from(sealed) << 63)
}

fn row(n: usize, i: usize) -> ([usize; 3], usize) {
    assert!(i < n);
    let v = i + 1;
    let mut out = [i, 0, 0];
    let mut len = 1;
    for child in (2 * v + 2)..(2 * v + 4).min(n + 1) {
        out[len] = child - 1;
        len += 1;
    }
    (out, len)
}

pub fn new<const RA: bool>(values: &[u16]) -> (Writer<RA>, Reader<RA>) {
    assert!(values.len() <= 65_535);
    let mut encoded = values.to_vec();
    for v in (1..=encoded.len()).rev() {
        let p = parent(v);
        if p != 0 {
            encoded[p - 1] ^= encoded[v - 1];
        }
    }
    let shared = Arc::new(Shared {
        cells: encoded
            .into_iter()
            .map(|v| AtomicU64::new(pack(v, 0, 0, false)))
            .collect(),
    });
    (
        Writer {
            shared: Arc::clone(&shared),
            generation: 0,
        },
        Reader { shared },
    )
}

impl<const RA: bool> Writer<RA> {
    /// Reject exhaustion before any mutation. No closure or allocation after
    /// installing the first cell; the sole writer is an exclusive capability.
    pub fn replace(&mut self, i: usize, value: u16) -> Result<usize, &'static str> {
        let (edges, len) = row(self.shared.cells.len(), i);
        let mut old = 0;
        for &e in &edges[..len] {
            let w = Word::unpack(self.shared.cells[e].load(Ordering::Relaxed));
            old ^= w.base ^ w.delta;
        }
        let delta = old ^ value;
        if delta == 0 {
            return Ok(0);
        }
        if self.generation == MAX_GENERATION {
            return Err("generation exhausted");
        }
        self.generation += 1;
        let mut v = parent(i + 1);
        let mut stores = 1;
        while v != 0 {
            self.install(v - 1, delta, false);
            stores += 1;
            v = parent(v);
        }
        self.install(i, delta, true);
        Ok(stores)
    }

    #[inline]
    fn install(&self, e: usize, delta: u16, sealed: bool) {
        let old = Word::unpack(self.shared.cells[e].load(Ordering::Relaxed));
        let word = pack(old.base ^ old.delta, delta, self.generation, sealed);
        self.shared.cells[e].store(
            word,
            if RA {
                Ordering::Release
            } else {
                Ordering::SeqCst
            },
        );
    }
}

impl<const RA: bool> Reader<RA> {
    #[inline]
    pub fn read(&self, i: usize) -> (u16, usize) {
        let (edges, len) = row(self.shared.cells.len(), i);
        let first_order = if RA {
            Ordering::Acquire
        } else {
            Ordering::SeqCst
        };
        // A visible leaf is itself one complete atomic representation. Its
        // correctness does not depend on generation equality or a second load.
        if len == 1 {
            let w = Word::unpack(self.shared.cells[edges[0]].load(first_order));
            return (w.base ^ if w.sealed { w.delta } else { 0 }, 0);
        }
        let second_order = if RA {
            Ordering::Relaxed
        } else {
            Ordering::SeqCst
        };
        let mut retries = 0;
        loop {
            let mut words = [0; 3];
            for (slot, &e) in words[..len].iter_mut().zip(&edges[..len]) {
                *slot = self.shared.cells[e].load(first_order);
            }
            let mut same = true;
            for (&word, &e) in words[..len].iter().zip(&edges[..len]) {
                same &= self.shared.cells[e].load(second_order) == word;
            }
            if same {
                let mut summary = Summary::default();
                for &word in &words[..len] {
                    summary = summary.combine(Summary::word(Word::unpack(word)));
                }
                return (summary.value(), retries);
            }
            retries += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn equivalence<const RA: bool>() {
        let mut values: Vec<u16> = (0..127).collect();
        let (mut w, r) = new::<RA>(&values);
        for step in 0..2000 {
            let i = (step * 37) % values.len();
            values[i] = step as u16;
            w.replace(i, values[i]).unwrap();
            for (j, &expected) in values.iter().enumerate() {
                assert_eq!(r.read(j).0, expected);
            }
        }
        w.generation = MAX_GENERATION;
        let before = r.read(0).0;
        assert!(w.replace(0, before ^ 1).is_err());
        assert_eq!(r.read(0).0, before);
    }

    #[test]
    fn sc_and_ra_match_exact_direct_specification() {
        equivalence::<false>();
        equivalence::<true>();
    }

    fn paused_and_threaded<const RA: bool>() {
        let (mut w, r) = new::<RA>(&[0; 127]);
        std::thread::scope(|s| {
            s.spawn(move || {
                for v in 1..=40_000 {
                    w.replace(126, v).unwrap();
                }
            });
            for _ in 0..3 {
                let reader = r.clone();
                s.spawn(move || {
                    for _ in 0..40_000 {
                        // Ancestors of the changing leaf must remain zero.
                        for ancestor in [61, 29, 13, 5, 1] {
                            assert_eq!(reader.read(ancestor).0, 0);
                        }
                        assert_eq!(reader.read(30).0, 0); // off-path control
                    }
                });
            }
        });
        assert_eq!(r.read(126).0, 40_000);
    }

    #[test]
    fn actual_threads_preserve_unrelated_rows() {
        paused_and_threaded::<false>();
        paused_and_threaded::<true>();
    }
}

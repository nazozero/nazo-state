//! Two-word stable dependency stamps. Exact up-growing width-two model only.
//! Rust 1.100.0, Edition 2024. No clocks, atomics, payloads or hidden graph oracle.
use std::io::{self, BufRead};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stamp([usize; 2]);

impl Stamp {
    fn union(self, other: Self) -> Self {
        Self([self.0[0].max(other.0[0]), self.0[1].max(other.0[1])])
    }

    fn intersection(self, other: Self) -> Self {
        Self([self.0[0].min(other.0[0]), self.0[1].min(other.0[1])])
    }

    /// Valid when `self` is an event's principal stamp and `ideal` is generated.
    fn member_of(self, ideal: Self) -> bool {
        self.0[0] <= ideal.0[0] && self.0[1] <= ideal.0[1]
    }
}

#[derive(Default)]
struct Clock {
    events: Vec<Stamp>,
    latest: [usize; 2],
}

impl Clock {
    fn insert(&mut self, parents: &[usize]) -> Result<Stamp, &'static str> {
        let n = self.events.len();
        if parents.iter().any(|&p| p >= n) { return Err("unknown parent") }
        let mut downset = Stamp::default();
        for &parent in parents { downset = downset.union(self.events[parent]); }
        let d = downset.0;
        let below = [d[0] >= self.latest[0], d[1] >= self.latest[1]];
        if below == [false, false] { return Err("width exceeds two") }
        let frozen = self.latest[0].max(self.latest[1]);
        let mut stamp = downset;
        if below == [true, true] {
            if n == frozen || d == [n, n] {
                stamp = Stamp([n + 1, n + 1]);
            } else {
                // Only a proper suffix of the singleton tail is incomparable.
                self.latest = [n, n + 1];
                stamp.0[1] = n + 1;
            }
        } else {
            let touched = usize::from(below[0]);
            let own = 1 - touched;
            if n > frozen { self.latest[touched] = n; }
            self.latest[own] = n + 1;
            stamp.0[own] = n + 1;
        }
        self.events.push(stamp);
        Ok(stamp)
    }

    fn mask(&self, cert: Stamp) -> u64 {
        assert!(self.events.len() <= 63);
        self.events.iter().enumerate().filter(|(_, s)| s.member_of(cert))
            .fold(0, |bits, (i, _)| bits | (1 << i))
    }
}

fn finite_trace(parent_masks: &[u64]) -> String {
    let mut clock = Clock::default();
    let mut frontiers = Vec::new();
    for (n, &mask) in parent_masks.iter().enumerate() {
        if n >= 63 || mask >> n != 0 { return "{\"error\":\"invalid parent mask\"}".into() }
        let parents: Vec<usize> = (0..n).filter(|&e| mask & (1 << e) != 0).collect();
        let old_latest = clock.latest;
        if let Err(reason) = clock.insert(&parents) {
            assert_eq!(clock.latest, old_latest);
            assert_eq!(clock.events.len(), n);
            return format!("{{\"error\":\"{reason}\",\"at\":{n}}}");
        }
        frontiers.push(clock.latest);
    }
    let stamps: Vec<[usize; 2]> = clock.events.iter().map(|s| s.0).collect();
    let closures: Vec<u64> = clock.events.iter().map(|&s| clock.mask(s)).collect();
    let joins: Vec<u64> = clock.events.iter().flat_map(|&a| clock.events.iter().map(move |&b| (a,b)))
        .map(|(a,b)| clock.mask(a.union(b))).collect();
    let meets: Vec<u64> = clock.events.iter().flat_map(|&a| clock.events.iter().map(move |&b| (a,b)))
        .map(|(a,b)| clock.mask(a.intersection(b))).collect();
    format!("{{\"stamps\":{stamps:?},\"frontiers\":{frontiers:?},\"closures\":{closures:?},\"joins\":{joins:?},\"meets\":{meets:?},\"stamp_bytes\":{}}}", std::mem::size_of::<Stamp>())
}

fn family(kind: &str, n: usize) -> String {
    assert!(n >= 4);
    let mut clock = Clock::default();
    let mut parents_read = 0;
    for e in 0..n {
        let parents = if e < 2 { Vec::new() }
        else if kind == "tail" {
            if e == n - 1 { vec![0] }
            else if e == 2 { vec![0, 1] }
            else { vec![e - 1] }
        } else if kind == "alternating" { vec![e - 2] }
        else { panic!("unknown family") };
        parents_read += parents.len();
        clock.insert(&parents).unwrap();
    }
    let last = *clock.events.last().unwrap();
    assert!(clock.events[0].member_of(last) == (kind == "tail" || n % 2 == 1));
    format!("{{\"family\":\"{kind}\",\"events\":{n},\"parent_stamps_read\":{parents_read},\"new_stamp_records\":{n},\"old_stamp_rewrites\":0,\"color_index_records\":0,\"max_new_stamp_records_per_insert\":1,\"control_words\":2,\"stamp_bytes\":{},\"final_stamp\":{:?}}}",
        std::mem::size_of::<Stamp>(), last.0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(kind) = args.get(1) {
        let n = args.get(2).expect("family length").parse().expect("usize");
        println!("{}", family(kind, n));
        return;
    }
    for line in io::stdin().lock().lines() {
        let line = line.expect("stdin");
        if line.trim().is_empty() { continue }
        let masks: Vec<u64> = line.split_whitespace().map(|s| s.parse().expect("u64 parent masks")).collect();
        println!("{}", finite_trace(&masks));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_certificate_does_not_invent_independence_edges() {
        let mut clock = Clock::default();
        clock.insert(&[]).unwrap();
        clock.insert(&[]).unwrap();
        let c = clock.insert(&[1, 1]).unwrap();
        assert_eq!(clock.mask(c), 0b110);
    }

    #[test]
    fn invisible_binding_preserves_old_event_stamps() {
        let mut clock = Clock::default();
        for parents in [vec![], vec![], vec![0,1], vec![2], vec![0]] {
            clock.insert(&parents).unwrap();
        }
        assert_eq!(clock.events, vec![Stamp([1,1]), Stamp([0,2]), Stamp([3,3]), Stamp([4,4]), Stamp([5,1])]);
        assert_eq!(clock.mask(clock.events[3]), 0b01111);
        assert_eq!(clock.mask(clock.events[4]), 0b10001);
    }

    #[test]
    fn empty_ideal_has_noncanonical_generated_encodings() {
        let mut clock = Clock::default();
        let a = clock.insert(&[]).unwrap();
        let b = clock.insert(&[]).unwrap();
        let meet = a.intersection(b);
        assert_eq!(meet, Stamp([0,1]));
        assert_eq!(clock.mask(meet), 0);
        assert_eq!(clock.mask(Stamp::default()), 0);
        assert_ne!(meet, Stamp::default());
        assert!(!meet.member_of(Stamp::default())); // Not a semantic subset test.
    }

    #[test]
    fn rejection_is_staged_before_any_clock_mutation() {
        let mut clock = Clock::default();
        assert_eq!(clock.insert(&[0]).unwrap_err(), "unknown parent");
        for parents in [vec![], vec![], vec![0,1], vec![2], vec![2]] {
            clock.insert(&parents).unwrap();
        }
        let before = (clock.latest, clock.events.clone());
        assert_eq!(clock.insert(&[2]).unwrap_err(), "width exceeds two");
        assert_eq!(before, (clock.latest, clock.events));
    }
}

//! Issue #29, finite sequential dependency representation; no payload engine.
//! Rust 1.100.0, Edition 2024. Standard library only; no unsafe code.
use std::io::{self, BufRead};

type Root = Option<usize>;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Run,
    Concat(usize, usize),
}

#[derive(Clone, Copy, Debug)]
struct Node {
    lo: usize,
    hi: usize,
    len: usize,
    height: usize,
    kind: Kind,
}

#[derive(Default, Debug)]
struct Cost {
    dependency_tests: usize,
    parent_queries: usize,
    node_visits: usize,
}

#[derive(Default)]
struct Arena(Vec<Node>);

impl Arena {
    fn run(&mut self, lo: usize, hi: usize) -> Root {
        if lo == hi {
            return None;
        }
        assert!(lo < hi);
        let id = self.0.len();
        self.0.push(Node { lo, hi, len: hi - lo, height: 1, kind: Kind::Run });
        Some(id)
    }

    fn concat(&mut self, a: Root, b: Root) -> Root {
        let (Some(a), Some(b)) = (a, b) else { return a.or(b) };
        let (left, right) = (self.0[a], self.0[b]);
        assert!(left.hi <= right.lo);
        let id = self.0.len();
        self.0.push(Node {
            lo: left.lo, hi: right.hi, len: left.len + right.len,
            height: 1 + left.height.max(right.height), kind: Kind::Concat(a, b),
        });
        Some(id)
    }

    fn contains(&self, root: Root, event: usize, cost: &mut Cost) -> bool {
        let Some(mut at) = root else { return false };
        loop {
            cost.node_visits += 1;
            let node = self.0[at];
            if event < node.lo || event >= node.hi {
                return false;
            }
            match node.kind {
                Kind::Run => return true,
                Kind::Concat(left, right) => {
                    at = if event < self.0[right].lo { left } else { right };
                }
            }
        }
    }

    fn last_prefix<F>(&self, root: Root, mut predicate: F, cost: &mut Cost) -> Option<usize>
    where F: FnMut(usize, &mut Cost) -> bool {
        let Some(mut at) = root else { return None };
        loop {
            cost.node_visits += 1;
            let node = self.0[at];
            if predicate(node.hi - 1, cost) {
                return Some(node.hi - 1);
            }
            if !predicate(node.lo, cost) {
                return None;
            }
            match node.kind {
                Kind::Run => {
                    let (mut yes, mut no) = (node.lo, node.hi - 1);
                    while no - yes > 1 {
                        let mid = yes + (no - yes) / 2;
                        if predicate(mid, cost) { yes = mid } else { no = mid }
                    }
                    return Some(yes);
                }
                Kind::Concat(left, right) => {
                    at = if predicate(self.0[right].lo, cost) { right } else { left };
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Certificate {
    roots: [Root; 2],
    cuts: [Option<usize>; 2],
}

impl Certificate {
    fn contains(&self, arena: &Arena, event: usize, cost: &mut Cost) -> bool {
        (0..2).any(|i| self.cuts[i].is_some_and(|cut| event <= cut)
            && arena.contains(self.roots[i], event, cost))
    }
}

#[derive(Clone, Copy)]
struct Active { roots: [Root; 2] }

#[derive(Default)]
struct Frontier {
    arena: Arena,
    prefix: [Root; 2],
    active: Option<Active>,
    tail_lo: usize,
    events: Vec<Certificate>,
    snapshots: Vec<[Root; 2]>,
}

impl Frontier {
    fn predecessors_contain(&self, parents: &[usize], event: usize, cost: &mut Cost) -> bool {
        cost.dependency_tests += 1;
        parents.iter().any(|&parent| {
            cost.parent_queries += 1;
            self.events[parent].contains(&self.arena, event, cost)
        })
    }

    fn snapshot(&mut self) -> [Root; 2] {
        let active = self.active.map_or([None; 2], |a| a.roots);
        let mut roots = [None; 2];
        for i in 0..2 { roots[i] = self.arena.concat(self.prefix[i], active[i]); }
        let tail = self.arena.run(self.tail_lo, self.events.len() + 1);
        roots[0] = self.arena.concat(roots[0], tail);
        roots
    }

    /// `parents` defines the dependencies, not merely a hint subset.
    /// Width <= 2 and exact principal-ideal certificates are maintained.
    fn insert(&mut self, parents: &[usize]) -> Result<(usize, Cost), &'static str> {
        let n = self.events.len();
        if parents.iter().any(|&p| p >= n) { return Err("unknown parent") }
        let before = self.arena.0.len();
        let mut cost = Cost::default();
        let mut touched = None;
        if let Some(active) = self.active {
            let top = active.roots.map(|r| self.arena.0[r.expect("nonempty rigid side")].hi - 1);
            let below = top.map(|e| self.predecessors_contain(parents, e, &mut cost));
            match below {
                [false, false] => return Err("width exceeds two"),
                [false, true] => touched = Some(0),
                [true, false] => touched = Some(1),
                [true, true] => {},
            }
        }
        if let Some(side) = touched {
            let mut active = self.active.expect("touched rigid component");
            let tail = self.arena.run(self.tail_lo, n);
            active.roots[side] = self.arena.concat(active.roots[side], tail);
            let new = self.arena.run(n, n + 1);
            active.roots[1 - side] = self.arena.concat(active.roots[1 - side], new);
            self.active = Some(active);
            self.tail_lo = n + 1;
        } else {
            // D intersect tail is a prefix. No scan of sealed components.
            let (mut lo, mut hi) = (self.tail_lo, n);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if self.predecessors_contain(parents, mid, &mut cost) { lo = mid + 1 }
                else { hi = mid }
            }
            let cut = lo;
            if cut < n {
                if let Some(active) = self.active {
                    for i in 0..2 { self.prefix[i] = self.arena.concat(self.prefix[i], active.roots[i]); }
                }
                let prefix_tail = self.arena.run(self.tail_lo, cut);
                self.prefix[0] = self.arena.concat(self.prefix[0], prefix_tail);
                self.active = Some(Active { roots: [self.arena.run(cut, n), self.arena.run(n, n + 1)] });
                self.tail_lo = n + 1;
            }
            // Otherwise x becomes the next singleton, extending tail.
        }
        let roots = self.snapshot();
        let cuts = roots.map(|root| self.arena.last_prefix(root,
            |event, c| event == n || self.predecessors_contain(parents, event, c), &mut cost));
        self.events.push(Certificate { roots, cuts });
        self.snapshots.push(roots);
        let created = self.arena.0.len() - before;
        assert!(created <= 8, "structural bound exceeded: {created}");
        Ok((created, cost))
    }

    fn combine(&self, a: Certificate, b: Certificate, intersection: bool, cost: &mut Cost) -> Certificate {
        let roots = self.snapshots.last().copied().unwrap_or([None; 2]);
        let cuts = roots.map(|root| self.arena.last_prefix(root, |e, c| {
            let left = a.contains(&self.arena, e, c);
            if intersection { left && b.contains(&self.arena, e, c) }
            else { left || b.contains(&self.arena, e, c) }
        }, cost));
        Certificate { roots, cuts }
    }

    fn mask(&self, cert: Certificate) -> u64 {
        assert!(self.events.len() <= 63);
        (0..self.events.len()).filter(|&e| cert.contains(&self.arena, e, &mut Cost::default()))
            .fold(0, |bits, e| bits | (1 << e))
    }
}

fn finite_trace(parent_masks: &[u64]) -> String {
    let mut f = Frontier::default();
    let mut created = Vec::new();
    let mut costs = Vec::new();
    let mut colors = Vec::new();
    let mut recourse = Vec::new();
    let mut old_colors = 0_u64;
    for (n, &mask) in parent_masks.iter().enumerate() {
        if n >= 63 || mask >> n != 0 { return "{\"error\":\"invalid parent mask\"}".into() }
        let parents: Vec<usize> = (0..n).filter(|&e| mask & (1 << e) != 0).collect();
        let old_nodes = f.arena.0.clone();
        let (nodes, cost) = match f.insert(&parents) {
            Ok(result) => result,
            Err(reason) => {
                assert_eq!(f.arena.0.len(), old_nodes.len());
                return format!("{{\"error\":\"{reason}\",\"at\":{n}}}");
            }
        };
        // Test-only byte-level semantics: old immutable nodes remain identical.
        for (a, b) in old_nodes.iter().zip(&f.arena.0) {
            assert_eq!(format!("{a:?}"), format!("{b:?}"));
        }
        let roots = *f.snapshots.last().unwrap();
        let c = (0..=n).filter(|&e| f.arena.contains(roots[1], e, &mut Cost::default()))
            .fold(0_u64, |bits, e| bits | (1 << e));
        recourse.push(((c ^ old_colors) & ((1_u64 << n) - 1)).count_ones());
        old_colors = c;
        colors.push(c);
        created.push(nodes);
        costs.push([cost.dependency_tests, cost.parent_queries, cost.node_visits]);
    }
    let closures: Vec<u64> = f.events.iter().map(|&c| f.mask(c)).collect();
    let snapshot_masks: Vec<[u64; 2]> = f.snapshots.iter().map(|roots| roots.map(|r| {
        (0..f.events.len()).filter(|&e| f.arena.contains(r, e, &mut Cost::default()))
            .fold(0, |bits, e| bits | (1 << e))
    })).collect();
    let joins: Vec<u64> = f.events.iter().flat_map(|&a| f.events.iter().map(move |&b| (a, b)))
        .map(|(a,b)| f.mask(f.combine(a, b, false, &mut Cost::default()))).collect();
    let meets: Vec<u64> = f.events.iter().flat_map(|&a| f.events.iter().map(move |&b| (a, b)))
        .map(|(a,b)| f.mask(f.combine(a, b, true, &mut Cost::default()))).collect();
    let height = f.arena.0.iter().map(|n| n.height).max().unwrap_or(0);
    format!("{{\"colors\":{colors:?},\"new_nodes\":{created:?},\"costs\":{costs:?},\"recourse\":{recourse:?},\"closures\":{closures:?},\"snapshots\":{snapshot_masks:?},\"joins\":{joins:?},\"meets\":{meets:?},\"height\":{height},\"nodes\":{},\"node_bytes\":{},\"certificate_bytes\":{}}}",
        f.arena.0.len(), std::mem::size_of::<Node>(), std::mem::size_of::<Certificate>())
}

fn main() {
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
    fn rejects_invalid_inputs_before_mutation() {
        let mut f = Frontier::default();
        assert_eq!(f.insert(&[0]).unwrap_err(), "unknown parent");
        f.insert(&[]).unwrap();
        f.insert(&[]).unwrap();
        let before = (f.arena.0.len(), f.events.len(), f.snapshots.len());
        assert_eq!(f.insert(&[]).unwrap_err(), "width exceeds two");
        assert_eq!(before, (f.arena.0.len(), f.events.len(), f.snapshots.len()));
    }

    #[test]
    fn old_certificates_survive_parent_four_event_repair() {
        let mut f = Frontier::default();
        f.insert(&[]).unwrap();
        f.insert(&[]).unwrap();
        f.insert(&[0, 1]).unwrap();
        let old = f.events[2];
        f.insert(&[0]).unwrap();
        assert_eq!(f.mask(old), 0b0111);
        assert_eq!(f.mask(f.events[3]), 0b1001);
        assert_eq!(f.mask(f.combine(old, f.events[3], false, &mut Cost::default())), 0b1111);
        assert_eq!(f.mask(f.combine(old, f.events[3], true, &mut Cost::default())), 0b0001);
    }
}

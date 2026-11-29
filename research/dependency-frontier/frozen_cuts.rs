//! Rootless exact dependency ideals for up-growing width-two presentations.
//! Rust 1.100.0 / Edition 2024. Sequential research prototype, no native engine.
use std::io::{self, BufRead};

type Cuts = [Option<usize>; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Certificate {
    Prefix(usize),
    Frozen(Cuts),
}

#[derive(Default, Debug)]
struct Cost { parent_certificates: usize, index_reads: usize }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row { color: usize, other: Option<usize> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run { lo: usize, hi: usize, row: Row }

enum Store { Dense(Vec<Row>), Runs(Vec<Run>) }

struct ColorIndex {
    store: Store,
    end: usize,
    latest: Cuts,
}

impl ColorIndex {
    fn new(runs: bool) -> Self {
        Self { store: if runs { Store::Runs(Vec::new()) } else { Store::Dense(Vec::new()) },
               end: 0, latest: [None; 2] }
    }

    fn records(&self) -> usize {
        match &self.store { Store::Dense(v) => v.len(), Store::Runs(v) => v.len() }
    }

    fn append(&mut self, hi: usize, color: usize) {
        assert!(hi >= self.end && color < 2);
        if hi == self.end { return }
        let row = Row { color, other: self.latest[1 - color] };
        match &mut self.store {
            Store::Dense(v) => v.resize(v.len() + hi - self.end, row),
            Store::Runs(v) => v.push(Run { lo: self.end, hi, row }),
        }
        self.latest[color] = Some(hi - 1);
        self.end = hi;
    }

    fn row(&self, event: usize, cost: &mut Cost) -> Row {
        assert!(event < self.end, "unfinalized identity queried as permanent");
        match &self.store {
            Store::Dense(rows) => { cost.index_reads += 1; rows[event] },
            Store::Runs(runs) => {
                let (mut lo, mut hi) = (0, runs.len());
                while lo < hi {
                    cost.index_reads += 1;
                    let mid = lo + (hi - lo) / 2;
                    let run = runs[mid];
                    if event < run.lo { hi = mid }
                    else if event >= run.hi { lo = mid + 1 }
                    else { return run.row }
                }
                unreachable!("runs partition the finalized prefix")
            }
        }
    }

    fn prefix_cuts(&self, event: usize, cost: &mut Cost) -> Cuts {
        let row = self.row(event, cost);
        let mut cuts = [row.other; 2];
        cuts[row.color] = Some(event);
        cuts
    }

    fn normalize(&self, cert: Certificate, cost: &mut Cost) -> Certificate {
        match cert {
            Certificate::Prefix(k) if k < self.end => Certificate::Frozen(self.prefix_cuts(k, cost)),
            _ => cert,
        }
    }

    fn contains(&self, cert: Certificate, event: usize, cost: &mut Cost) -> bool {
        match cert {
            Certificate::Prefix(k) => event <= k,
            Certificate::Frozen(cuts) => {
                if !cuts.iter().flatten().any(|&cut| event <= cut) { return false }
                let color = self.row(event, cost).color;
                cuts[color].is_some_and(|cut| event <= cut)
            }
        }
    }

    fn combine(&self, a: Certificate, b: Certificate, intersection: bool, cost: &mut Cost) -> Certificate {
        let (a, b) = (self.normalize(a, cost), self.normalize(b, cost));
        match (a, b) {
            (Certificate::Frozen(a), Certificate::Frozen(b)) => Certificate::Frozen(
                std::array::from_fn(|i| if intersection { a[i].min(b[i]) } else { a[i].max(b[i]) })),
            (Certificate::Prefix(a), Certificate::Prefix(b)) => Certificate::Prefix(
                if intersection { a.min(b) } else { a.max(b) }),
            (prefix @ Certificate::Prefix(_), frozen @ Certificate::Frozen(_)) |
            (frozen @ Certificate::Frozen(_), prefix @ Certificate::Prefix(_)) => {
                if intersection { frozen } else { prefix }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Snapshot { n: usize, frozen: usize }

struct Frontier {
    index: ColorIndex,
    // Principal ideals, NOT chronological prefix summaries.
    events: Vec<Certificate>,
    snapshots: Vec<Snapshot>,
}

impl Frontier {
    fn new(runs: bool) -> Self {
        Self { index: ColorIndex::new(runs), events: Vec::new(), snapshots: Vec::new() }
    }

    fn insert(&mut self, parents: &[usize]) -> Result<(usize, usize, Cost), &'static str> {
        let n = self.events.len();
        if parents.iter().any(|&p| p >= n) { return Err("unknown parent") }
        let mut cost = Cost::default();
        let mut downset = Certificate::Frozen([None; 2]);
        for &parent in parents {
            cost.parent_certificates += 1;
            downset = self.index.combine(downset, self.events[parent], false, &mut cost);
        }
        let below = self.index.latest.map(|top| top.is_none_or(|e|
            self.index.contains(downset, e, &mut cost)));
        if below == [false, false] { return Err("width exceeds two") }
        let before_records = self.index.records();
        let before_finalized = self.index.end;
        let cert;
        if below == [true, true] {
            let cut = match downset {
                Certificate::Prefix(k) => k + 1,
                Certificate::Frozen(_) => self.index.end,
            };
            assert!(cut <= n);
            if cut == n {
                cert = Certificate::Prefix(n);
            } else {
                // Old tail prefix is sealed; suffix and x become the new rigid component.
                self.index.append(n, 0);
                self.index.append(n + 1, 1);
                let Certificate::Frozen(mut cuts) = self.index.normalize(downset, &mut cost)
                    else { unreachable!("tail now finalized") };
                cuts[1] = Some(n);
                cert = Certificate::Frozen(cuts);
            }
        } else {
            let touched = usize::from(below[0]);
            let own = 1 - touched;
            let Certificate::Frozen(mut cuts) = downset else { unreachable!("live prefix includes rigid tops") };
            self.index.append(n, touched);
            self.index.append(n + 1, own);
            cuts[own] = Some(n);
            cert = Certificate::Frozen(cuts);
        }
        self.events.push(cert);
        self.snapshots.push(Snapshot { n: n + 1, frozen: self.index.end });
        let records = self.index.records() - before_records;
        if matches!(&self.index.store, Store::Runs(_)) { assert!(records <= 2) }
        Ok((records, self.index.end - before_finalized, cost))
    }

    fn snapshot_color(&self, snapshot: Snapshot, event: usize, cost: &mut Cost) -> usize {
        assert!(event < snapshot.n);
        if event < snapshot.frozen { self.index.row(event, cost).color } else { 0 }
    }

    fn mask(&self, cert: Certificate) -> u64 {
        assert!(self.events.len() <= 63);
        (0..self.events.len()).filter(|&e| self.index.contains(cert, e, &mut Cost::default()))
            .fold(0, |bits, e| bits | (1 << e))
    }
}

fn finite_trace(parent_masks: &[u64], runs: bool) -> String {
    let mut f = Frontier::new(runs);
    let mut records = Vec::new();
    let mut finalized = Vec::new();
    let mut costs = Vec::new();
    let mut colors = Vec::new();
    let mut recourse = Vec::new();
    let mut old_colors = 0_u64;
    for (n, &mask) in parent_masks.iter().enumerate() {
        if n >= 63 || mask >> n != 0 { return "{\"error\":\"invalid parent mask\"}".into() }
        let parents: Vec<usize> = (0..n).filter(|&e| mask & (1 << e) != 0).collect();
        let old_end = f.index.end;
        let old_records = f.index.records();
        let (count, filled, cost) = match f.insert(&parents) {
            Ok(result) => result,
            Err(reason) => {
                assert_eq!((f.index.end, f.index.records(), f.events.len()), (old_end, old_records, n));
                return format!("{{\"error\":\"{reason}\",\"at\":{n}}}");
            }
        };
        let snapshot = *f.snapshots.last().unwrap();
        let c = (0..=n).filter(|&e| f.snapshot_color(snapshot, e, &mut Cost::default()) == 1)
            .fold(0_u64, |bits, e| bits | (1 << e));
        recourse.push(((c ^ old_colors) & ((1_u64 << n) - 1)).count_ones());
        old_colors = c;
        colors.push(c);
        records.push(count);
        finalized.push(filled);
        costs.push([cost.parent_certificates, cost.index_reads]);
    }
    let closures: Vec<u64> = f.events.iter().map(|&c| f.mask(c)).collect();
    let snapshots: Vec<[u64; 2]> = f.snapshots.iter().map(|&s| {
        let b = (0..s.n).filter(|&e| f.snapshot_color(s, e, &mut Cost::default()) == 1)
            .fold(0_u64, |bits, e| bits | (1 << e));
        [((1_u64 << s.n) - 1) ^ b, b]
    }).collect();
    let joins: Vec<u64> = f.events.iter().flat_map(|&a| f.events.iter().map(move |&b| (a, b)))
        .map(|(a,b)| f.mask(f.index.combine(a, b, false, &mut Cost::default()))).collect();
    let meets: Vec<u64> = f.events.iter().flat_map(|&a| f.events.iter().map(move |&b| (a, b)))
        .map(|(a,b)| f.mask(f.index.combine(a, b, true, &mut Cost::default()))).collect();
    format!("{{\"colors\":{colors:?},\"new_records\":{records:?},\"finalized\":{finalized:?},\"costs\":{costs:?},\"recourse\":{recourse:?},\"closures\":{closures:?},\"snapshots\":{snapshots:?},\"joins\":{joins:?},\"meets\":{meets:?},\"records\":{},\"frozen\":{},\"row_bytes\":{},\"run_bytes\":{},\"certificate_bytes\":{}}}",
        f.index.records(), f.index.end, std::mem::size_of::<Row>(), std::mem::size_of::<Run>(), std::mem::size_of::<Certificate>())
}

fn family(kind: &str, n: usize, runs: bool) -> String {
    assert!(n >= 4);
    let mut f = Frontier::new(runs);
    let mut max_records = 0;
    let mut max_finalized = 0;
    let mut total_records = 0;
    let mut total_parent = 0;
    let mut total_reads = 0;
    let mut max_reads = 0;
    for e in 0..n {
        let parents = if e < 2 { Vec::new() }
        else if kind == "tail" {
            if e == n - 1 { vec![0] }
            else if e == 2 { vec![0, 1] }
            else { vec![e - 1] }
        } else if kind == "alternating" { vec![e - 2] }
        else { panic!("unknown family") };
        let (new, fill, cost) = f.insert(&parents).unwrap();
        total_records += new;
        max_records = max_records.max(new);
        max_finalized = max_finalized.max(fill);
        total_parent += cost.parent_certificates;
        total_reads += cost.index_reads;
        max_reads = max_reads.max(cost.index_reads);
    }
    let last = *f.events.last().unwrap();
    let mut query_cost = Cost::default();
    assert!(f.index.contains(last, n - 1, &mut query_cost));
    assert!(f.index.contains(last, 0, &mut query_cost) == (kind == "tail" || n % 2 == 1));
    format!("{{\"family\":\"{kind}\",\"events\":{n},\"backend\":\"{}\",\"records\":{total_records},\"max_records_per_insert\":{max_records},\"max_finalized_events_per_insert\":{max_finalized},\"parent_certificates\":{total_parent},\"index_reads\":{total_reads},\"max_insert_index_reads\":{max_reads},\"two_membership_index_reads\":{},\"frozen\":{}}}",
        if runs { "runs" } else { "dense" }, query_cost.index_reads, f.index.end)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let runs = args.get(1).is_some_and(|arg| arg == "runs");
    if let Some(kind) = args.get(2) {
        let n = args.get(3).expect("family length").parse().expect("usize");
        println!("{}", family(kind, n, runs));
        return;
    }
    for line in io::stdin().lock().lines() {
        let line = line.expect("stdin");
        if line.trim().is_empty() { continue }
        let masks: Vec<u64> = line.split_whitespace().map(|s| s.parse().expect("u64 parent masks")).collect();
        println!("{}", finite_trace(&masks, runs));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn causal_certificate_is_not_chronological_prefix() {
        for runs in [false, true] {
            let mut f = Frontier::new(runs);
            f.insert(&[]).unwrap();
            f.insert(&[]).unwrap();
            f.insert(&[1, 1]).unwrap();
            assert_eq!(f.mask(f.events[2]), 0b110);
            assert_eq!(f.mask(Certificate::Prefix(1)), 0b011);
        }
    }

    #[test]
    fn published_certificates_survive_late_tail_binding() {
        for runs in [false, true] {
            let mut f = Frontier::new(runs);
            for parents in [vec![], vec![], vec![0,1], vec![2], vec![0]] {
                f.insert(&parents).unwrap();
            }
            assert_eq!(f.mask(f.events[2]), 0b00111);
            assert_eq!(f.mask(f.events[3]), 0b01111);
            assert_eq!(f.mask(f.events[4]), 0b10001);
        }
    }

    #[test]
    fn rejection_leaves_public_history_unchanged() {
        for runs in [false, true] {
            let mut f = Frontier::new(runs);
            assert_eq!(f.insert(&[0]).unwrap_err(), "unknown parent");
            for parents in [vec![], vec![], vec![0,1], vec![2], vec![2]] {
                f.insert(&parents).unwrap();
            }
            let before = (f.index.end, f.index.records(), f.events.len());
            assert_eq!(f.insert(&[2]).unwrap_err(), "width exceeds two");
            assert_eq!(before, (f.index.end, f.index.records(), f.events.len()));
        }
    }
}

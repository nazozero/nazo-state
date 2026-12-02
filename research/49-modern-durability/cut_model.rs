// rustc 1.100.0 --edition=2024 -O cut_model.rs
use std::collections::HashSet;

const HOMES: usize = 4;
const JOIN: usize = HOMES;
const FILES: usize = HOMES + 1;
type Values = [u32; HOMES];
type Counts = [usize; FILES];
const NEW: u8 = 0;
const WRITTEN: u8 = 1;
const SYNCED: u8 = 2;
const PUBLISHED: u8 = 3;
const ACK: u8 = 4;
const ERROR: u8 = 5;
const RETURN_ERR: u8 = 6; // committed by its own batch; the public health check sees poison

#[derive(Clone, Copy)]
struct Op { mask: u8, after_ack: Option<usize> }
fn op(mask: u8) -> Op { Op { mask, after_ack: None } }
fn homes(mask: u8) -> impl Iterator<Item = usize> {
    (0..HOMES).filter(move |h| mask & (1 << h) != 0)
}
fn file(mask: u8) -> usize {
    if mask.count_ones() == 1 { mask.trailing_zeros() as usize } else { JOIN }
}

// Use a noncommuting read-modify-write over all participating homes. Unique operation
// identities make order and all-or-none checks observable; recovery uses stored images.
fn execute(values: &mut Values, mask: u8, id: usize) {
    let basis = homes(mask).fold(17 + id as u32, |n,h| n * 3 + values[h]);
    for h in homes(mask) { values[h] = basis + h as u32; }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Record { id: usize, mask: u8, cut: [usize; HOMES], image: Values }
#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
struct State { phase: [u8; 4], records: Vec<Record> }
fn publicly_visible(p: u8) -> bool { matches!(p, PUBLISHED | ACK | RETURN_ERR) }
fn stable(p: u8) -> bool { matches!(p, SYNCED | PUBLISHED | ACK | RETURN_ERR) }
fn holds(p: u8) -> bool { matches!(p, WRITTEN | SYNCED) }

fn install(values: &mut Values, record: &Record) {
    for h in homes(record.mask) { values[h] = record.image[h]; }
}
fn visible(s: &State) -> Values {
    let mut values = Values::default();
    for r in &s.records {
        if publicly_visible(s.phase[r.id]) { install(&mut values, r); }
    }
    values
}
fn next(s: &State, ops: &[Op], id: usize) -> Vec<State> {
    let phase = s.phase[id];
    let mask = ops[id].mask;
    if phase == NEW {
        let conflict = s.records.iter().any(|r| holds(s.phase[r.id]) &&
            (r.mask & mask != 0 || (file(mask) == JOIN && file(r.mask) == JOIN)));
        if s.phase.contains(&ERROR) || conflict ||
            ops[id].after_ack.is_some_and(|pre| s.phase[pre] != ACK) { return vec![]; }
        let mut cut = [0; HOMES];
        if file(mask) == JOIN {
            for h in homes(mask) {
                cut[h] = s.records.iter().filter(|r| file(r.mask) == h).count();
                // A participant cannot pass the join barrier with an unresolved local write.
                assert!(s.records.iter().filter(|r| file(r.mask) == h)
                                      .all(|r| publicly_visible(s.phase[r.id])));
            }
        }
        let mut image = visible(s);
        execute(&mut image, mask, id);
        let mut n = s.clone();
        n.phase[id] = WRITTEN;
        n.records.push(Record { id, mask, cut, image });
        return vec![n];
    }
    let targets: &[u8] = match phase {
        WRITTEN => &[SYNCED, ERROR], SYNCED => &[PUBLISHED],
        PUBLISHED if s.phase.contains(&ERROR) => &[RETURN_ERR], PUBLISHED => &[ACK], _ => &[]
    };
    targets.iter().map(|&p| { let mut n = s.clone(); n.phase[id] = p; n }).collect()
}

fn recover(files: &[Vec<&Record>; FILES], end: Counts) -> Result<Values, &'static str> {
    let mut cursor = [0; HOMES];
    let mut values = Values::default();
    for join in &files[JOIN][..end[JOIN]] {
        for h in homes(join.mask) {
            let cut = join.cut[h];
            if cut < cursor[h] || cut > end[h] { return Err("invalid participant cut"); }
            for r in &files[h][cursor[h]..cut] { install(&mut values, r); }
            cursor[h] = cut;
        }
        install(&mut values, join);
    }
    for h in 0..HOMES {
        for r in &files[h][cursor[h]..end[h]] { install(&mut values, r); }
    }
    Ok(values)
}

#[derive(Default)]
struct Stats { states: usize, images: usize, errors: usize, independent: usize, preack: usize }
fn check(s: &State, stats: &mut Stats) {
    let mut files: [Vec<&Record>; FILES] = std::array::from_fn(|_| vec![]);
    let mut low = [0; FILES];
    let mut high = [0; FILES];
    for r in &s.records {
        let f = file(r.mask);
        files[f].push(r);
        high[f] += 1;
        if stable(s.phase[r.id]) { low[f] = high[f]; }
    }
    let mut end = low;
    loop {
        let mut included = [false; 4];
        for f in 0..FILES { for r in &files[f][..end[f]] { included[r.id] = true; } }
        // Independent oracle uses actual admission order and reruns logical operations,
        // ignoring the disk after-images and cut fields. Omitted proposals were not visible.
        let mut reference = Values::default();
        for r in &s.records {
            if included[r.id] { execute(&mut reference, r.mask, r.id); }
            assert!(s.phase[r.id] != ACK || included[r.id]);
        }
        assert_eq!(recover(&files, end), Ok(reference));
        stats.images += 1;
        if s.phase.contains(&ERROR) { stats.errors += 1; }
        if s.records.iter().any(|r| included[r.id] && !publicly_visible(s.phase[r.id])) {
            stats.preack += 1;
        }
        if s.records.iter().any(|a| holds(s.phase[a.id]) && s.records.iter()
            .any(|b| s.phase[b.id] == ACK && a.mask & b.mask == 0)) { stats.independent += 1; }
        let Some(f) = (0..FILES).find(|&f| end[f] < high[f]) else { break; };
        end[..f].copy_from_slice(&low[..f]);
        end[f] += 1;
    }
}

fn explore(name: &str, ops: &[Op]) {
    let mut seen = HashSet::new();
    let mut pending = vec![State::default()];
    let mut stats = Stats::default();
    while let Some(s) = pending.pop() {
        if !seen.insert(s.clone()) { continue; }
        stats.states += 1;
        check(&s, &mut stats);
        for id in 0..ops.len() { pending.extend(next(&s, ops, id)); }
    }
    println!("{name}\t{}\t{}\t{}\t{}\t{}", stats.states, stats.images, stats.errors,
             stats.independent, stats.preack);
}

fn rec(id: usize, mask: u8, cut: [usize; HOMES], image: Values) -> Record {
    Record { id, mask, cut, image }
}
fn controls() {
    let a = rec(0,1,[0;4],[1,0,0,0]);
    let x = rec(1,3,[1,0,0,0],[2,2,0,0]);
    let y = rec(2,3,[1,0,0,0],[3,3,0,0]);
    let b = rec(3,2,[0;4],[0,4,0,0]);
    let f = [vec![&a],vec![&b],vec![],vec![],vec![&x,&y]];
    let end = [1,1,0,0,2];
    assert_eq!(recover(&f,end),Ok([3,4,0,0]));
    assert_eq!(recover(&f,[0,1,0,0,2]),Err("invalid participant cut"));
    let reversed = [vec![&a],vec![&b],vec![],vec![],vec![&y,&x]];
    assert_ne!(recover(&reversed,end),recover(&f,end));
    // Omitting the equal-cut second join loses a committed value even with identical local positions.
    assert_ne!(recover(&f,[1,1,0,0,1]),recover(&f,end));
    let back = rec(2,3,[0;4],[3,3,0,0]);
    let backward = [vec![&a],vec![&b],vec![],vec![],vec![&x,&back]];
    assert_eq!(recover(&backward,end), Err("invalid participant cut"));
    // A fully erased join suffix is indistinguishable from its absence. A later local
    // can depend on it, and local CRCs alone cannot prove that it ever existed.
    assert_eq!(recover(&f,[1,1,0,0,0]),Ok([1,4,0,0]));
    // Same physical pair of one-record files after changing homes on reopen;
    // their real-time last writer differs across the two histories.
    let physical = |order: [usize;2]| {
        let mut streams = [vec![],vec![]];
        for h in order { streams[h].push((7_u8, h+1)); }
        (streams, order[1]+1)
    };
    let (ab,last_ab) = physical([0,1]); let (ba,last_ba) = physical([1,0]);
    assert_eq!(ab,ba); assert_ne!(last_ab,last_ba);
    let ops = [op(1), op(2), Op {mask:4, after_ack:Some(0)}];
    let mut s = State::default();
    let step = |s: &State, id, phase| next(s, &ops, id).into_iter().find(|n| n.phase[id] == phase).unwrap();
    s = step(&s,0,WRITTEN); // hold A in its real protocol step, then finish B independently
    for phase in [WRITTEN,SYNCED,PUBLISHED,ACK] { s = step(&s,1,phase); }
    s = step(&s,0,ERROR);
    assert!(next(&s,&ops,2).is_empty());
    check(&s,&mut Stats::default());
    let mut p = State::default();
    p = step(&p,0,WRITTEN);
    for phase in [WRITTEN,SYNCED,PUBLISHED] { p = step(&p,1,phase); }
    p = step(&p,0,ERROR);
    assert!(next(&p,&ops,1).iter().all(|n| n.phase[1] == RETURN_ERR));
    println!("controls\tcut beyond EOF rejected; cut regression rejected; equal-cut reorder/omission yield wrong states; erased suffix indistinguishable; changed-home histories collide; B ACK while A held then A EIO, suffix absent; B final health check after A EIO returns error");
}
fn main() {
    println!("workload\tstates\tprefix_checks\terror_state_checks\tindependent_ack_checks\tdurable_or_present_before_publication_checks");
    explore("local4",&[op(1),op(2),op(4),op(8)]);
    explore("local-cross-samecut",&[op(1),op(3),op(3),op(2)]);
    explore("three-overlapping-cross",&[op(3),op(6),op(5),op(8)]);
    explore("disjoint-cross-and-locals",&[op(3),op(12),op(1),op(8)]);
    explore("ordered-client-independent",&[op(1),Op {mask:2,after_ack:Some(0)},op(4),op(6)]);
    controls();
}

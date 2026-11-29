//! Finite endpoint oracle for a one-minimum versus two-minimum-witness family.
//! No timing, unsafe code, heap ownership claim, or Rust engine comparison.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
enum Family {
    Pair,
    Single,
}

fn permutations(ids: &[usize]) -> Vec<Vec<usize>> {
    fn visit(a: &mut [usize], at: usize, out: &mut Vec<Vec<usize>>) {
        if at == a.len() {
            out.push(a.to_vec());
            return;
        }
        for i in at..a.len() {
            a.swap(i, at);
            visit(a, at + 1, out);
            a.swap(i, at);
        }
    }
    let mut out = Vec::new();
    visit(&mut ids.to_vec(), 0, &mut out);
    out
}

fn valid(f: Family, p: &[usize], keys: &[usize], deadlines: &[usize], bit: bool) -> bool {
    if p.is_empty() {
        return true;
    }
    let minimum = p.iter().map(|&id| deadlines[id]).min().unwrap();
    match f {
        Family::Pair => {
            p.len() == 1
                || ((keys[p[0]] < keys[p[1]]) == bit
                    && deadlines[p[0]].min(deadlines[p[1]]) == minimum)
        }
        Family::Single => {
            deadlines[p[0]] == minimum && (p.len() <= 2 || (keys[p[1]] < keys[p[2]]) == bit)
        }
    }
}

fn position(f: Family, p: &[usize], id: usize, bit: bool) -> usize {
    if p.len() == 1 && matches!(f, Family::Pair) {
        usize::from(bit)
    } else {
        p.iter().position(|&x| x == id).unwrap()
    }
}

fn moves(f: Family, before: &[usize], after: &[usize], bit: bool) -> usize {
    before
        .iter()
        .filter(|&&id| {
            after.contains(&id) && position(f, before, id, bit) != position(f, after, id, bit)
        })
        .count()
}

fn best(
    f: Family,
    before: &[usize],
    targets: &[Vec<usize>],
    keys: &[usize],
    deadlines: &[usize],
    bit: bool,
) -> usize {
    targets
        .iter()
        .filter(|p| valid(f, p, keys, deadlines, bit))
        .map(|p| moves(f, before, p, bit))
        .min()
        .expect("static coverage")
}

fn main() {
    for family in [Family::Pair, Family::Single] {
        let mut states = 0usize;
        let mut requests = 0usize;
        let mut maxima = BTreeMap::<&str, usize>::new();
        let mut witnesses = BTreeMap::<&str, String>::new();
        for n in 0..=4usize {
            let ids = (0..n).collect::<Vec<_>>();
            let orders = permutations(&ids);
            let insertion_orders = if n < 4 {
                permutations(&(0..n + 1).collect::<Vec<_>>())
            } else {
                Vec::new()
            };
            let deletion_orders = ids
                .iter()
                .map(|&removed| {
                    permutations(
                        &ids.iter()
                            .copied()
                            .filter(|&x| x != removed)
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>();
            for encoded in 0..5usize.pow(n as u32) {
                let mut digits = encoded;
                let deadlines = (0..n)
                    .map(|_| {
                        let d = digits % 5;
                        digits /= 5;
                        d
                    })
                    .collect::<Vec<_>>();
                let keys = (0..n).map(|i| 2 * i + 1).collect::<Vec<_>>();
                for bit in [false, true] {
                    for old in orders
                        .iter()
                        .filter(|p| valid(family, p, &keys, &deadlines, bit))
                    {
                        states += 1;
                        let mut record = |name: &'static str, cost: usize, detail: String| {
                            requests += 1;
                            if !maxima.contains_key(name) || cost > maxima[name] {
                                maxima.insert(name, cost);
                                witnesses.insert(name, detail);
                            }
                        };
                        for removed in 0..n {
                            let cost = best(
                                family,
                                old,
                                &deletion_orders[removed],
                                &keys,
                                &deadlines,
                                bit,
                            );
                            record(
                                "delete",
                                cost,
                                format!(
                                    "old={old:?} deadlines={deadlines:?} bit={bit} remove={removed}"
                                ),
                            );
                            for new_deadline in 0..5 {
                                let mut changed = deadlines.clone();
                                changed[removed] = new_deadline;
                                let cost = best(family, old, &orders, &keys, &changed, bit);
                                record(
                                    "renew",
                                    cost,
                                    format!(
                                        "old={old:?} deadlines={deadlines:?} bit={bit} key={removed} new={new_deadline}"
                                    ),
                                );
                            }
                        }
                        if n < 4 {
                            for rank in 0..=n {
                                let mut new_keys = keys.clone();
                                new_keys.push(2 * rank);
                                for new_deadline in 0..5 {
                                    let mut new_deadlines = deadlines.clone();
                                    new_deadlines.push(new_deadline);
                                    let cost = best(
                                        family,
                                        old,
                                        &insertion_orders,
                                        &new_keys,
                                        &new_deadlines,
                                        bit,
                                    );
                                    record(
                                        "insert",
                                        cost,
                                        format!(
                                            "old={old:?} deadlines={deadlines:?} bit={bit} rank={rank} new={new_deadline}"
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        let expected = match family {
            Family::Pair => [1, 3, 2],
            Family::Single => [2, 3, 3],
        };
        assert_eq!(
            [maxima["insert"], maxima["delete"], maxima["renew"]],
            expected
        );
        println!(
            "family={family:?} states={states} requests={requests} endpoint_maxima={maxima:?}"
        );
        for (operation, witness) in witnesses {
            println!("{operation}: {witness}");
        }
    }
}

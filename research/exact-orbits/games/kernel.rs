#![forbid(unsafe_code)]

//! Finite perfect-information safety game. All states are observationally valid;
//! the environment chooses a request, then the controller chooses one endpoint.
//! Input is an explicit integer adjacency table; semantic validation is external.

use std::io::{self, Read};

fn numbers<I: Iterator<Item = usize>>(values: I) -> String {
    format!(
        "[{}]",
        values.map(|v| v.to_string()).collect::<Vec<_>>().join(",")
    )
}

fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut tokens = input
        .split_whitespace()
        .map(|s| s.parse::<usize>().unwrap());
    let n = tokens.next().expect("state count");
    let mut graph = Vec::with_capacity(n);
    for _ in 0..n {
        let actions = tokens.next().expect("action count");
        let mut row = Vec::with_capacity(actions);
        for _ in 0..actions {
            let degree = tokens.next().expect("successor count");
            let mut endpoints = Vec::with_capacity(degree);
            for _ in 0..degree {
                let q = tokens.next().expect("successor");
                assert!(q < n, "successor outside the graph");
                endpoints.push(q);
            }
            row.push(endpoints);
        }
        graph.push(row);
    }
    assert!(tokens.next().is_none(), "trailing input");

    // Rank 0 denotes the final winning kernel. Removals in a round use exactly
    // the previous round's live set, never partly updated state.
    let mut rank = vec![0; n];
    let mut spoil = vec![None; n];
    let mut round = 1;
    loop {
        let removed: Vec<_> = graph
            .iter()
            .enumerate()
            .filter_map(|(p, actions)| {
                if rank[p] != 0 {
                    return None;
                }
                actions
                    .iter()
                    .position(|ends| ends.iter().all(|&q| rank[q] != 0))
                    .map(|a| (p, a))
            })
            .collect();
        if removed.is_empty() {
            break;
        }
        for (p, a) in removed {
            rank[p] = round;
            spoil[p] = Some(a);
        }
        round += 1;
    }

    let strategies: Vec<_> = graph
        .iter()
        .enumerate()
        .map(|(p, actions)| {
            if rank[p] != 0 {
                "null".to_string()
            } else {
                numbers(
                    actions
                        .iter()
                        .map(|ends| *ends.iter().filter(|&&q| rank[q] == 0).min().unwrap()),
                )
            }
        })
        .collect();
    let spoils: Vec<_> = spoil
        .iter()
        .map(|a| a.map_or("null".into(), |v| v.to_string()))
        .collect();
    println!(
        "{{\"schema\":1,\"ranks\":{},\"spoils\":[{}],\"strategy\":[{}]}}",
        numbers(rank.into_iter()),
        spoils.join(","),
        strategies.join(",")
    );
}

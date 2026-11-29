//! Issue #27 finite scalar prototype. Rust 1.100.0, Edition 2024.
//! Uniform gain upgrade; see UNIFORM_THEORY.md. No per-edge metadata tables.

#![forbid(unsafe_code)]

use std::io::{self, BufWriter, Write};

#[derive(Clone, Copy, Debug)]
struct Edge {
    u: usize,
    v: usize,
    a: u8,
}

fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b != 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        a = (a << 1) ^ if a & 0x80 != 0 { 0x1b } else { 0 };
        b >>= 1;
    }
    out
}

fn inv(a: u8) -> u8 {
    assert_ne!(a, 0);
    let mut power = a;
    let mut exponent = 254_u8;
    let mut out = 1;
    while exponent != 0 {
        if exponent & 1 != 0 {
            out = mul(out, power);
        }
        power = mul(power, power);
        exponent >>= 1;
    }
    out
}

struct Code {
    h: usize,
}

impl Code {
    fn construct(h: usize) -> Self {
        assert!(h >= 3);
        h.checked_mul(h - 1).and_then(|n| n.checked_mul(4)).unwrap();
        Self { h }
    }

    fn len(&self) -> usize {
        self.h * (self.h - 1)
    }

    fn id(u: usize, v: usize, copy: usize) -> usize {
        assert!(u < v && copy < 2);
        v * (v - 1) + 2 * u + copy
    }

    fn edge(&self, id: usize) -> Edge {
        assert!(id < self.len());
        let v = (1 + (1 + 4 * id).isqrt()) / 2;
        let u = (id - v * (v - 1)) / 2;
        assert!(u < v && v < self.h);
        Edge {
            u,
            v,
            a: if id & 1 == 0 { 2 } else { 8 },
        }
    }

    fn potential(seed: usize, forbidden: &[Edge]) -> Option<Vec<(usize, u8)>> {
        let mut q = vec![(seed, 1_u8)];
        let mut cursor = 0;
        while cursor < q.len() {
            let (vertex, value) = q[cursor];
            cursor += 1;
            for &edge in forbidden {
                let next = if edge.u == vertex {
                    Some((edge.v, mul(value, inv(edge.a))))
                } else if edge.v == vertex {
                    Some((edge.u, mul(value, edge.a)))
                } else {
                    None
                };
                if let Some((other, expected)) = next {
                    if let Some(&(_, observed)) = q.iter().find(|&&(v, _)| v == other) {
                        if observed != expected {
                            return None;
                        }
                    } else {
                        q.push((other, expected));
                    }
                }
            }
        }
        Some(q)
    }

    fn value(q: &[(usize, u8)], vertex: usize) -> u8 {
        q.iter().find(|&&(v, _)| v == vertex).map_or(0, |&(_, a)| a)
    }

    fn coefficient(q: &[(usize, u8)], edge: Edge) -> u8 {
        Self::value(q, edge.u) ^ mul(edge.a, Self::value(q, edge.v))
    }

    fn plan(&self, target: usize, unavailable: &[usize]) -> Plan {
        assert!(unavailable.len() <= 2 && !unavailable.contains(&target));
        let forbidden: Vec<_> = unavailable.iter().map(|&i| self.edge(i)).collect();
        let target_edge = self.edge(target);
        let mut selected: Option<Vec<(usize, u8)>> = None;
        for seed in [target_edge.u, target_edge.v] {
            let Some(mut q) = Self::potential(seed, &forbidden) else {
                continue;
            };
            let coefficient = Self::coefficient(&q, target_edge);
            if coefficient == 0 {
                continue;
            }
            let scale = inv(coefficient);
            for (_, a) in &mut q {
                *a = mul(*a, scale);
            }
            q.sort_unstable_by_key(|&(v, _)| v);
            if selected.as_ref().is_none_or(|old| q.len() < old.len()) {
                selected = Some(q);
            }
        }
        let q = selected.expect("three-column independence guarantees a component certificate");
        let mut raw = Vec::new();
        for &(vertex, _) in &q {
            for other in 0..self.h {
                if vertex == other || (vertex > other && Self::value(&q, other) != 0) {
                    continue;
                }
                let (u, v) = (vertex.min(other), vertex.max(other));
                for copy in 0..2 {
                    let id = Self::id(u, v, copy);
                    let edge = Edge {
                        u,
                        v,
                        a: if copy == 0 { 2 } else { 8 },
                    };
                    let a = Self::coefficient(&q, edge);
                    if id != target && a != 0 {
                        assert!(!unavailable.contains(&id));
                        raw.push((id, a));
                    }
                }
            }
        }
        raw.sort_unstable_by_key(|&(id, _)| id);
        assert!(q.len() <= 3);
        assert_eq!(q.len() + raw.len(), q.len() * (2 * self.h - q.len() - 1));
        Plan { q, raw }
    }

    fn encode(&self, raw: &[u8]) -> Vec<u8> {
        let mut hints = vec![0; self.h];
        for (id, &value) in raw.iter().enumerate() {
            let edge = self.edge(id);
            hints[edge.u] ^= value;
            hints[edge.v] ^= mul(edge.a, value);
        }
        hints
    }

    fn delta(&self, raw: &mut [u8], hints: &mut [u8], target: usize, delta: u8) {
        let edge = self.edge(target);
        raw[target] ^= delta;
        hints[edge.u] ^= delta;
        hints[edge.v] ^= mul(edge.a, delta);
    }
}

struct Plan {
    q: Vec<(usize, u8)>,
    raw: Vec<(usize, u8)>,
}

impl Plan {
    fn read(&self, hints: &[u8], raw: &[u8], unavailable: &[usize], target: usize) -> u8 {
        let mut answer = 0;
        for &(id, a) in &self.q {
            answer ^= mul(a, hints[id]);
        }
        for &(id, a) in &self.raw {
            assert!(id != target && !unavailable.contains(&id));
            answer ^= mul(a, raw[id]);
        }
        answer
    }
}

fn list_pairs(out: &mut impl Write, entries: &[(usize, u8)]) -> io::Result<()> {
    write!(out, "[")?;
    for (index, &(id, a)) in entries.iter().enumerate() {
        if index != 0 {
            write!(out, ",")?;
        }
        write!(out, "[{id},{a}]")?;
    }
    write!(out, "]")
}

fn run() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let h: usize = args
        .get(1)
        .expect("usage: uniform-family H [--certificates]")
        .parse()
        .unwrap();
    let emit = args.get(2).is_some_and(|s| s == "--certificates");
    let code = Code::construct(h);
    let l = code.len();
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    write!(
        out,
        "{{\"kind\":\"code\",\"h\":{h},\"l\":{l},\"field\":256,\"polynomial\":283,\"edges\":["
    )?;
    for i in 0..l {
        let edge = code.edge(i);
        if i != 0 {
            write!(out, ",")?;
        }
        write!(out, "[{},{},{}]", edge.u, edge.v, edge.a)?;
    }
    writeln!(out, "]}}")?;
    let raw: Vec<_> = (0..l).map(|i| ((i * 37 + 91) & 255) as u8).collect();
    let hints = code.encode(&raw);
    let mut cases = 0;
    let mut max_cost = 0;
    let mut max_hints = 0;
    for target in 0..l {
        let others: Vec<_> = (0..l).filter(|&id| id != target).collect();
        let mut queries = vec![Vec::new()];
        queries.extend(others.iter().map(|&id| vec![id]));
        for i in 0..others.len() {
            for j in i + 1..others.len() {
                queries.push(vec![others[i], others[j]]);
            }
        }
        for unavailable in queries {
            let plan = code.plan(target, &unavailable);
            assert_eq!(plan.read(&hints, &raw, &unavailable, target), raw[target]);
            cases += 1;
            max_cost = max_cost.max(plan.q.len() + plan.raw.len());
            max_hints = max_hints.max(plan.q.len());
            if emit {
                write!(
                    out,
                    "{{\"kind\":\"query\",\"target\":{target},\"forbidden\":{unavailable:?},\"q\":"
                )?;
                list_pairs(&mut out, &plan.q)?;
                write!(out, ",\"raw\":")?;
                list_pairs(&mut out, &plan.raw)?;
                writeln!(out, "}}")?;
            }
        }
    }
    let mut raw = raw;
    let mut hints = hints;
    let mut rng = 0x27a1_9d3b_4c68_507f_u64;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let steps = 2048;
    for _ in 0..steps {
        let changed = (next() % l as u64) as usize;
        let delta = (next() % 255 + 1) as u8;
        let before = hints.clone();
        code.delta(&mut raw, &mut hints, changed, delta);
        assert_eq!(before.iter().zip(&hints).filter(|(a, b)| a != b).count(), 2);
        assert_eq!(hints, code.encode(&raw));
        let target = (next() % l as u64) as usize;
        let first = (target + 1 + (next() % (l - 1) as u64) as usize) % l;
        let mut second = (next() % l as u64) as usize;
        while second == target || second == first {
            second = (second + 1) % l;
        }
        let unavailable = [first, second];
        let plan = code.plan(target, &unavailable);
        assert_eq!(plan.read(&hints, &raw, &unavailable, target), raw[target]);
    }
    let grown = Code::construct(h + 1);
    for id in 0..l {
        let old = code.edge(id);
        let new = grown.edge(id);
        assert_eq!((old.u, old.v, old.a), (new.u, new.v, new.a));
    }
    raw.resize(grown.len(), 0);
    hints.push(0);
    assert_eq!(grown.encode(&raw), hints);
    for id in l..grown.len() {
        grown.delta(&mut raw, &mut hints, id, (id % 255 + 1) as u8);
    }
    assert_eq!(grown.encode(&raw), hints);
    writeln!(
        out,
        "{{\"kind\":\"summary\",\"h\":{h},\"queries\":{cases},\"max_cost\":{max_cost},\"max_hints\":{max_hints},\"dynamic_steps\":{steps},\"growth_added_coordinates\":{},\"field\":256}}",
        2 * h
    )?;
    out.flush()
}

fn main() {
    run().unwrap();
}

//! Issue #27 explicit polynomial-exponent gain prototype over F_257.
//! Rust 1.100.0 / Edition 2024. See FOUR_UNAVAILABLE.md for exact scope.

#![forbid(unsafe_code)]

use std::io::{self, BufWriter, Write};

type F = u16;
const P: u32 = 257;

fn add(a: F, b: F) -> F {
    ((u32::from(a) + u32::from(b)) % P) as F
}
fn sub(a: F, b: F) -> F {
    ((u32::from(a) + P - u32::from(b)) % P) as F
}
fn mul(a: F, b: F) -> F {
    ((u32::from(a) * u32::from(b)) % P) as F
}

fn power(mut a: F, mut n: usize) -> F {
    let mut out = 1;
    while n != 0 {
        if n & 1 != 0 {
            out = mul(out, a);
        }
        a = mul(a, a);
        n >>= 1;
    }
    out
}

fn inv(a: F) -> F {
    assert_ne!(a, 0);
    power(a, 255)
}

#[derive(Clone, Copy)]
struct Edge {
    u: usize,
    v: usize,
    a: F,
}

struct Code {
    h: usize,
}

impl Code {
    fn new(h: usize) -> Self {
        assert!((3..=9).contains(&h));
        assert_eq!(power(3, 128), 256);
        Self { h }
    }

    fn len(&self) -> usize {
        self.h * (self.h - 1) / 2
    }

    fn id(u: usize, v: usize) -> usize {
        assert!(u < v);
        v * (v - 1) / 2 + u
    }

    fn edge(&self, id: usize) -> Edge {
        assert!(id < self.len());
        let v = (1 + (1 + 8 * id).isqrt()) / 2;
        let u = id - v * (v - 1) / 2;
        assert!(u < v && v < self.h);
        Edge {
            u,
            v,
            a: power(3, (u + 1) * (v + 1)),
        }
    }

    fn value(q: &[(usize, F)], vertex: usize) -> F {
        q.iter().find(|&&(v, _)| v == vertex).map_or(0, |&(_, a)| a)
    }

    fn coefficient(q: &[(usize, F)], edge: Edge) -> F {
        sub(Self::value(q, edge.u), mul(edge.a, Self::value(q, edge.v)))
    }

    fn potential(seed: usize, forbidden: &[Edge]) -> Option<Vec<(usize, F)>> {
        let mut q = vec![(seed, 1)];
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
                        if expected != observed {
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

    fn plan(&self, target: usize, unavailable: &[usize]) -> Plan {
        assert!(unavailable.len() <= 3 && !unavailable.contains(&target));
        let forbidden: Vec<_> = unavailable.iter().map(|&id| self.edge(id)).collect();
        let target_edge = self.edge(target);
        let mut selected: Option<Vec<(usize, F)>> = None;
        for seed in [target_edge.u, target_edge.v] {
            let Some(mut q) = Self::potential(seed, &forbidden) else {
                continue;
            };
            let c = Self::coefficient(&q, target_edge);
            if c == 0 {
                continue;
            }
            for (_, value) in &mut q {
                *value = mul(*value, inv(c));
            }
            q.sort_unstable_by_key(|&(v, _)| v);
            if selected.as_ref().is_none_or(|old| q.len() < old.len()) {
                selected = Some(q);
            }
        }
        let q = selected.expect("four-column independence guarantees a certificate");
        let mut raw = Vec::new();
        for &(vertex, _) in &q {
            for other in 0..self.h {
                if vertex == other || (vertex > other && Self::value(&q, other) != 0) {
                    continue;
                }
                let id = Self::id(vertex.min(other), vertex.max(other));
                let c = Self::coefficient(&q, self.edge(id));
                if id != target && c != 0 {
                    assert!(!unavailable.contains(&id));
                    raw.push((id, c));
                }
            }
        }
        raw.sort_unstable_by_key(|&(id, _)| id);
        let m = q.len();
        assert!(m <= 4);
        assert_eq!(m + raw.len(), m * self.h - m * (m + 1) / 2);
        Plan { q, raw }
    }

    fn encode(&self, raw: &[F]) -> Vec<F> {
        let mut hints = vec![0; self.h];
        for (id, &value) in raw.iter().enumerate() {
            let edge = self.edge(id);
            hints[edge.u] = add(hints[edge.u], value);
            hints[edge.v] = sub(hints[edge.v], mul(edge.a, value));
        }
        hints
    }

    fn delta(&self, raw: &mut [F], hints: &mut [F], id: usize, delta: F) {
        let edge = self.edge(id);
        raw[id] = add(raw[id], delta);
        hints[edge.u] = add(hints[edge.u], delta);
        hints[edge.v] = sub(hints[edge.v], mul(edge.a, delta));
    }
}

struct Plan {
    q: Vec<(usize, F)>,
    raw: Vec<(usize, F)>,
}

impl Plan {
    fn read(&self, hints: &[F], raw: &[F], target: usize, unavailable: &[usize]) -> F {
        let mut result = 0;
        for &(id, a) in &self.q {
            result = add(result, mul(a, hints[id]));
        }
        for &(id, a) in &self.raw {
            assert!(id != target && !unavailable.contains(&id));
            result = sub(result, mul(a, raw[id]));
        }
        result
    }
}

fn pairs(out: &mut impl Write, values: &[(usize, F)]) -> io::Result<()> {
    write!(out, "[")?;
    for (index, &(id, a)) in values.iter().enumerate() {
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
        .expect("usage: four-unavailable H [--certificates]")
        .parse()
        .unwrap();
    let emit = args.get(2).is_some_and(|s| s == "--certificates");
    let code = Code::new(h);
    let l = code.len();
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    write!(
        out,
        "{{\"kind\":\"code\",\"h\":{h},\"l\":{l},\"prime\":257,\"alpha\":3,\"edges\":["
    )?;
    for id in 0..l {
        let edge = code.edge(id);
        if id != 0 {
            write!(out, ",")?;
        }
        write!(out, "[{},{},{}]", edge.u, edge.v, edge.a)?;
    }
    writeln!(out, "]}}")?;
    let mut raw: Vec<_> = (0..l).map(|i| ((31 * i + 7) % 257) as F).collect();
    let mut hints = code.encode(&raw);
    let mut count = 0;
    let mut max_cost = 0;
    let mut max_hints = 0;
    for target in 0..l {
        let others: Vec<_> = (0..l).filter(|&i| i != target).collect();
        let mut queries = vec![vec![]];
        for i in 0..others.len() {
            queries.push(vec![others[i]]);
            for j in i + 1..others.len() {
                queries.push(vec![others[i], others[j]]);
                for k in j + 1..others.len() {
                    queries.push(vec![others[i], others[j], others[k]]);
                }
            }
        }
        for unavailable in queries {
            let plan = code.plan(target, &unavailable);
            assert_eq!(plan.read(&hints, &raw, target, &unavailable), raw[target]);
            count += 1;
            max_cost = max_cost.max(plan.q.len() + plan.raw.len());
            max_hints = max_hints.max(plan.q.len());
            if emit {
                write!(
                    out,
                    "{{\"kind\":\"query\",\"target\":{target},\"forbidden\":{unavailable:?},\"q\":"
                )?;
                pairs(&mut out, &plan.q)?;
                write!(out, ",\"raw\":")?;
                pairs(&mut out, &plan.raw)?;
                writeln!(out, "}}")?;
            }
        }
    }
    for step in 0..1024 {
        let id = (step * 17 + 3) % l;
        let delta = (step % 256 + 1) as F;
        let before = hints.clone();
        code.delta(&mut raw, &mut hints, id, delta);
        assert_eq!(before.iter().zip(&hints).filter(|(a, b)| a != b).count(), 2);
        assert_eq!(hints, code.encode(&raw));
        let target = (step * 7) % l;
        let unavailable: Vec<_> = (1..=3.min(l - 1))
            .map(|offset| (target + offset) % l)
            .collect();
        let plan = code.plan(target, &unavailable);
        assert_eq!(plan.read(&hints, &raw, target, &unavailable), raw[target]);
    }
    let growth = if h < 9 {
        let grown = Code::new(h + 1);
        for id in 0..l {
            let a = code.edge(id);
            let b = grown.edge(id);
            assert_eq!((a.u, a.v, a.a), (b.u, b.v, b.a));
        }
        raw.resize(grown.len(), 0);
        hints.push(0);
        assert_eq!(hints, grown.encode(&raw));
        grown.len() - l
    } else {
        0
    };
    writeln!(
        out,
        "{{\"kind\":\"summary\",\"h\":{h},\"queries\":{count},\"max_cost\":{max_cost},\"max_hints\":{max_hints},\"dynamic_steps\":1024,\"growth_added_coordinates\":{growth}}}"
    )?;
    out.flush()
}

fn main() {
    run().unwrap();
}

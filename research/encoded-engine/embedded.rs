//! Built against each checkout by run_embedded.py, using the same optimized compiler.
use nazo_state::ByteStore;
use std::{
    env, fs,
    hint::black_box,
    time::{Duration, Instant},
};

struct Account {
    revision: u64,
    label: String,
    body: Vec<u8>,
}

#[cfg(not(baseline))]
struct AccountView<'a> {
    revision: u64,
    label: &'a [u8],
    body: &'a [u8],
}

#[cfg(not(baseline))]
impl nazo_state::Codec for Account {
    type Encoded<'a> = Vec<u8>;
    type View<'a> = AccountView<'a>;
    fn encode(&self) -> std::io::Result<Vec<u8>> {
        let label_len = u32::try_from(self.label.len()).map_err(std::io::Error::other)?;
        let mut bytes = Vec::with_capacity(12 + self.label.len() + self.body.len());
        bytes.extend_from_slice(&self.revision.to_le_bytes());
        bytes.extend_from_slice(&label_len.to_le_bytes());
        bytes.extend_from_slice(self.label.as_bytes());
        bytes.extend_from_slice(&self.body);
        Ok(bytes)
    }
    fn decode(bytes: &[u8]) -> std::io::Result<AccountView<'_>> {
        let invalid =
            || std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid account record");
        let (header, rest) = bytes.split_at_checked(12).ok_or_else(invalid)?;
        let revision = u64::from_le_bytes(header[..8].try_into().unwrap());
        let label_len = u32::from_le_bytes(header[8..].try_into().unwrap()) as usize;
        let (label, body) = rest.split_at_checked(label_len).ok_or_else(invalid)?;
        Ok(AccountView {
            revision,
            label,
            body,
        })
    }
}

fn cpu_ns() -> u64 {
    fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn pss() -> u64 {
    fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find_map(|s| s.strip_prefix("Pss:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn measured<R>(phase: &str, count: usize, mut op: impl FnMut(usize) -> R) {
    let mut sampled = Vec::with_capacity(count.div_ceil(256));
    let cpu_start = cpu_ns();
    let start = Instant::now();
    for i in 0..count {
        if i % 256 == 0 {
            let before = Instant::now();
            black_box(op(i));
            sampled.push(before.elapsed().as_nanos());
        } else {
            black_box(op(i));
        }
    }
    let wall = start.elapsed().as_nanos();
    let cpu = cpu_ns() - cpu_start;
    sampled.sort_unstable();
    let quantile = |rank: usize| {
        if sampled.len() < 1000 / (1000 - rank) {
            String::new()
        } else {
            sampled[(sampled.len() * rank).div_ceil(1000) - 1].to_string()
        }
    };
    println!(
        "{phase},{count},{wall},{},{},{},{},{},{}",
        pss(),
        quantile(950),
        quantile(990),
        quantile(999),
        cpu,
        sampled.len()
    );
}
fn main() {
    let mode = env::args().nth(1).unwrap();
    let n: usize = env::args().nth(2).unwrap().parse().unwrap();
    assert!(n.is_power_of_two());
    let route = |i: usize| (i.wrapping_mul(2654435761) & (n - 1)) as u64;
    if mode == "tx2" {
        #[cfg(baseline)]
        let store = nazo_state::Store::<u64, u64>::with_shards(0, 256);
        #[cfg(not(baseline))]
        let store = nazo_state::TypedStore::<u64, u64>::from_bytes(std::sync::Arc::new(
            ByteStore::new(256),
        ));
        measured("increment_pair", n, |i| {
            let a = route(i) % 64;
            let b = a + 64;
            #[cfg(baseline)]
            let sum = store
                .transaction([a, b], |r| {
                    let [x, y] = r.map(|r| r.map_or(0, |v| *v.value));
                    (
                        [
                            nazo_state::Change::set(x + 1),
                            nazo_state::Change::set(y + 1),
                        ],
                        (x, y),
                    )
                })
                .unwrap();
            #[cfg(not(baseline))]
            let sum = store
                .transaction([&a, &b], |r| {
                    let [x, y] = r.map(|r| r.map_or(0, |v| v.value));
                    Ok((
                        [
                            nazo_state::Change::set(x + 1),
                            nazo_state::Change::set(y + 1),
                        ],
                        (x, y),
                    ))
                })
                .unwrap();
            assert_eq!(sum.0, sum.1);
        });
        return;
    }
    if mode == "record" {
        #[cfg(baseline)]
        let store = nazo_state::Store::<u64, Account>::with_shards(0, 256);
        #[cfg(not(baseline))]
        let store = nazo_state::TypedStore::<u64, Account>::from_bytes(std::sync::Arc::new(
            ByteStore::new(256),
        ));
        measured("put", n, |i| {
            let key = route(i);
            let item = Account {
                revision: key,
                label: "account".to_owned(),
                body: vec![i as u8; 512],
            };
            #[cfg(baseline)]
            {
                black_box(store.insert(key, item));
            }
            #[cfg(not(baseline))]
            {
                store.set_owned(&key, item).unwrap();
            }
        });
        measured("field", n * 8, |i| {
            let key = route(i);
            #[cfg(baseline)]
            let got = store.read(&key, |a| a.map(|a| a.revision));
            #[cfg(not(baseline))]
            let got = store.read(&key, |a| a.map(|a| a.revision)).unwrap();
            assert_eq!(got, Some(key));
        });
        #[cfg(projection_bench)]
        measured("project", n * 8, |i| {
            let key = route(i);
            #[cfg(baseline)]
            let got = store.read(&key, |a| a.map(|a| a.revision));
            #[cfg(not(baseline))]
            let got = store
                .read_projected(&key, |bytes| {
                    let header = bytes.first_chunk::<8>().ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "missing revision")
                    })?;
                    Ok(u64::from_le_bytes(*header))
                })
                .unwrap();
            assert_eq!(got, Some(key));
        });
        measured("copy", n, |i| {
            let key = route(i);
            #[cfg(baseline)]
            let got = store.read(&key, |a| a.map(|a| (a.label.clone(), a.body.clone())));
            #[cfg(not(baseline))]
            let got = store
                .read(&key, |a| {
                    a.map(|a| {
                        (
                            std::str::from_utf8(a.label).unwrap().to_owned(),
                            a.body.to_vec(),
                        )
                    })
                })
                .unwrap();
            let (label, body) = got.unwrap();
            assert_eq!(label, "account");
            assert_eq!(body.len(), 512);
            black_box(body);
        });
        return;
    }
    if mode == "typed" {
        #[cfg(baseline)]
        let store = nazo_state::Store::<u64, u64>::with_shards(0, 256);
        #[cfg(not(baseline))]
        let store = nazo_state::TypedStore::<u64, u64>::from_bytes(std::sync::Arc::new(
            ByteStore::new(256),
        ));
        measured("put", n, |i| {
            let key = route(i);
            #[cfg(baseline)]
            {
                black_box(store.insert(key, key));
            }
            #[cfg(not(baseline))]
            {
                store.set(&key, &key).unwrap();
            }
        });
        measured("hit", n * 8, |i| {
            let key = route(i);
            #[cfg(baseline)]
            let got = store.read(&key, |v| v.copied());
            #[cfg(not(baseline))]
            let got = store.read(&key, |v| v).unwrap();
            assert_eq!(got, Some(key));
        });
        return;
    }
    let store = ByteStore::new(256);
    let payload = vec![17; 512 * 1024];
    let size = |i: usize| match mode.as_str() {
        "raw8" => 8,
        "raw64" | "ttl" => 64,
        "mixed" => [8, 48, 64, 128, 4096][i % 5],
        "large" => 512 * 1024,
        _ => panic!(),
    };
    let future = Instant::now() + Duration::from_secs(36000);
    measured("set", n, |i| {
        store
            .put(
                &route(i).to_le_bytes(),
                &payload[..size(i)],
                (mode == "ttl").then_some(future),
            )
            .unwrap()
    });
    measured("hit", n * 4, |i| {
        store.read(&route(i).to_le_bytes(), |v| {
            let v = v.unwrap();
            assert_eq!(v.len(), size(i & (n - 1)));
            black_box((v[0], v[v.len() - 1]))
        })
    });
    if mode == "ttl" {
        measured("cancel", n, |i| {
            if i % 64 != 0 {
                assert!(store.expire(&route(i).to_le_bytes(), None).unwrap());
            }
        });
        for _ in 0..512 {
            store.sweep().unwrap();
        }
        measured("refill", n, |i| {
            assert!(store.expire(&route(i).to_le_bytes(), Some(future)).unwrap());
        });
    }
    measured("take", n, |i| {
        let v = store.take(&route(i).to_le_bytes()).unwrap();
        assert_eq!(v.len(), size(i));
        black_box(v);
    });
}

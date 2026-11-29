//! Exploratory harness. Timings are not hardware-counter or engine results.
use arc_swap::ArcSwap;
use hardware_local_seal::{group, native as native_bridge, tree};
use residual_publication_research::seal;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Barrier, Mutex, RwLock};
use std::time::{Duration, Instant};

fn pin(cpu: usize) -> bool {
    let Ok(path) = std::fs::read_link("/proc/thread-self") else {
        return false;
    };
    let Some(tid) = path.file_name() else {
        return false;
    };
    std::process::Command::new("taskset")
        .args(["-pc", &cpu.to_string(), &tid.to_string_lossy()])
        .output()
        .is_ok_and(|out| out.status.success())
}

#[derive(Default)]
struct Stats {
    ops: usize,
    ns: u128,
    retries: usize,
    checksum: u64,
    samples: Vec<u64>,
    pin_ok: bool,
}

impl Stats {
    fn print(&mut self, name: &str, track: &str, size: usize, readers: usize) {
        self.samples.sort_unstable();
        let q = |p: f64| {
            self.samples
                .get(((self.samples.len().saturating_sub(1)) as f64 * p) as usize)
                .copied()
                .unwrap_or(0)
        };
        println!(
            "{{\"name\":\"{name}\",\"track\":\"{track}\",\"size\":{size},\"readers\":{readers},\"ops\":{},\"elapsed_ns\":{},\"ns_per_op\":{:.5},\"ops_per_s\":{:.3},\"retries_per_op\":{:.6},\"samples\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"checksum\":{},\"pin_ok\":{}}}",
            self.ops,
            self.ns,
            self.ns as f64 / self.ops as f64,
            self.ops as f64 * 1e9 / self.ns as f64,
            self.retries as f64 / self.ops as f64,
            self.samples.len(),
            q(0.5),
            q(0.95),
            q(0.99),
            q(0.999),
            self.checksum,
            self.pin_ok
        );
    }
}

/// Independent unsampled throughput pass, then 1/16 sampled latency pass.
fn bench(
    name: &str,
    track: &str,
    size: usize,
    iters: usize,
    mut op: impl FnMut(usize) -> (u64, usize),
) {
    for i in 0..4096 {
        black_box(op(i));
    }
    let mut stats = Stats {
        ops: iters,
        pin_ok: true,
        ..Stats::default()
    };
    let t = Instant::now();
    for i in 0..iters {
        let (v, retries) = op(black_box(i + 4096));
        stats.checksum = stats.checksum.wrapping_add(v);
        stats.retries += retries;
    }
    stats.ns = t.elapsed().as_nanos();
    black_box(stats.checksum);
    for i in 0..(iters / 4) {
        if i % 16 == 0 {
            let t = Instant::now();
            black_box(op(black_box(i + iters + 4096)));
            stats.samples.push(t.elapsed().as_nanos() as u64);
        } else {
            black_box(op(black_box(i + iters + 4096)));
        }
    }
    stats.print(name, track, size, 0);
}

fn index(i: usize, n: usize, hot: bool) -> usize {
    if hot {
        n - 1
    } else {
        // 104729 is coprime to each tested n; full-cycle deterministic stride.
        i.wrapping_mul(104729) % n
    }
}
fn value(i: usize) -> u16 {
    (i as u16).wrapping_mul(17).wrapping_add(1)
}

fn scalar(iters: usize) {
    bench("loop", "overhead", 0, iters, |i| (black_box(i as u64), 0));
    for n in [127, 4095, 65535] {
        for hot in [false, true] {
            let read = if hot {
                "point_read_hot"
            } else {
                "point_read_uniform"
            };
            let write = if hot {
                "point_write_hot"
            } else {
                "point_write_uniform"
            };
            let init = vec![1; n];
            let (mut w, r) = seal::new_balanced(&init);
            bench("parent_sc", read, n, iters, |i| {
                let (v, c) = black_box(&r).read(index(i, n, hot));
                (v as u64, c.retries)
            });
            bench("parent_sc", write, n, iters, |i| {
                let c = black_box(&mut w)
                    .replace(index(i, n, hot), value(i))
                    .unwrap();
                ((c.data_stores + c.commit_stores) as u64, 0)
            });
            scalar_tree::<false>(n, hot, iters, &init, read, write);
            scalar_tree::<true>(n, hot, iters, &init, read, write);
            for (name, load, store) in [
                ("atomic64_sc", Ordering::SeqCst, Ordering::SeqCst),
                ("atomic64_ra", Ordering::Acquire, Ordering::Release),
            ] {
                let cells: Vec<_> = init.iter().map(|&v| AtomicU64::new(v as u64)).collect();
                bench(name, read, n, iters, |i| {
                    (black_box(&cells)[index(i, n, hot)].load(load), 0)
                });
                bench(name, write, n, iters, |i| {
                    black_box(&cells)[index(i, n, hot)].store(value(i) as u64, store);
                    (1, 0)
                });
            }
            let small: Vec<_> = init.iter().map(|&v| AtomicU16::new(v)).collect();
            bench("atomic16_ra", read, n, iters, |i| {
                (
                    black_box(&small)[index(i, n, hot)].load(Ordering::Acquire) as u64,
                    0,
                )
            });
            bench("atomic16_ra", write, n, iters, |i| {
                black_box(&small)[index(i, n, hot)].store(value(i), Ordering::Release);
                (1, 0)
            });
            let locks: Vec<_> = init.iter().map(|&v| Mutex::new(v)).collect();
            bench("mutex_point", read, n, iters, |i| {
                (
                    *black_box(&locks)[index(i, n, hot)].lock().unwrap() as u64,
                    0,
                )
            });
            bench("mutex_point", write, n, iters, |i| {
                *black_box(&locks)[index(i, n, hot)].lock().unwrap() = value(i);
                (1, 0)
            });
        }
    }
}

fn scalar_tree<const RA: bool>(
    n: usize,
    hot: bool,
    iters: usize,
    init: &[u16],
    read: &str,
    write: &str,
) {
    let (mut w, r) = tree::new::<RA>(init);
    let name = if RA { "tree_ra" } else { "tree_sc" };
    bench(name, read, n, iters, |i| {
        let (v, c) = black_box(&r).read(index(i, n, hot));
        (v as u64, c)
    });
    bench(name, write, n, iters, |i| {
        (
            black_box(&mut w)
                .replace(index(i, n, hot), value(i))
                .unwrap() as u64,
            0,
        )
    });
}

fn assigned<const K: usize>(i: usize, uniform: bool) -> [u16; K] {
    // Uniform mode means every logical delta is equal, including across wrap.
    if uniform {
        [value(i); K]
    } else {
        std::array::from_fn(|k| {
            // Deterministic per-member mixed request; generation work is paid
            // identically by all backends, not an entropy/independence claim.
            let mut z = (i as u64).wrapping_add((k as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15));
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            (z ^ (z >> 31)) as u16
        })
    }
}

/// Safe all-atomic sequence baseline. Sole writer supplies a fresh even seq.
/// Every payload store is Release; every payload read is Acquire. See review.
struct Sequence<const K: usize> {
    seq: AtomicU64,
    data: [AtomicU16; K],
}
impl<const K: usize> Sequence<K> {
    fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            data: std::array::from_fn(|_| AtomicU16::new(0)),
        }
    }
    fn write(&self, seq: u64, values: [u16; K]) {
        self.seq.store(seq - 1, Ordering::Relaxed);
        for (cell, value) in self.data.iter().zip(values) {
            cell.store(value, Ordering::Release);
        }
        self.seq.store(seq, Ordering::Release);
    }
    fn read(&self) -> ([u16; K], usize) {
        let mut retries = 0;
        loop {
            let a = self.seq.load(Ordering::Acquire);
            if a & 1 != 0 {
                retries += 1;
                std::hint::spin_loop();
                continue;
            }
            let values = std::array::from_fn(|i| self.data[i].load(Ordering::Acquire));
            if self.seq.load(Ordering::Relaxed) == a {
                return (values, retries);
            }
            retries += 1;
        }
    }
}

fn sum<const K: usize>(v: [u16; K]) -> u64 {
    v.into_iter().map(u64::from).sum()
}
fn group_single<const K: usize>(iters: usize) {
    group_seal_single::<K, false>(iters);
    group_seal_single::<K, true>(iters);
    let seq = Sequence::<K>::new();
    bench("sequence_ra", "group_read", K, iters, |_| {
        let (v, r) = black_box(&seq).read();
        (sum(v), r)
    });
    let mut generation = 0;
    for uniform in [true, false] {
        let track = if uniform {
            "group_write_uniform_delta"
        } else {
            "group_write_mixed"
        };
        bench("sequence_ra", track, K, iters, |i| {
            generation += 2;
            black_box(&seq).write(generation, assigned(i, uniform));
            (K as u64 + 2, 0)
        });
        let lock = Mutex::new([0; K]);
        bench("mutex_group", track, K, iters, |i| {
            *black_box(&lock).lock().unwrap() = assigned(i, uniform);
            (1, 0)
        });
    }
    let lock = Mutex::new([0; K]);
    bench("mutex_group", "group_read", K, iters, |_| {
        (sum(*black_box(&lock).lock().unwrap()), 0)
    });
}

fn group_seal_single<const K: usize, const RA: bool>(iters: usize) {
    let (mut w, r) = group::new::<K, RA>([0; K]);
    let name = if RA { "group_seal_ra" } else { "group_seal_sc" };
    bench(name, "group_read", K, iters, |_| {
        let (v, c) = black_box(&r).read_all_with_retries();
        (sum(v), c)
    });
    bench(name, "group_point_read", K, iters, |i| {
        let (v, c) = black_box(&r).read(i % K);
        (v as u64, c)
    });
    for uniform in [true, false] {
        let track = if uniform {
            "group_write_uniform_delta"
        } else {
            "group_write_mixed"
        };
        bench(name, track, K, iters, |i| {
            (
                black_box(&mut w)
                    .replace_group(assigned(i, uniform))
                    .unwrap()
                    .stores as u64,
                0,
            )
        });
    }
}

fn groups(iters: usize) {
    group_single::<4>(iters);
    group_single::<7>(iters);
    group_single::<24>(iters);
    let packed = AtomicU64::new(0);
    bench("packed64_ra", "group_read", 4, iters, |_| {
        let word = black_box(&packed).load(Ordering::Acquire);
        (
            sum(std::array::from_fn::<_, 4, _>(|i| {
                (word >> (16 * i)) as u16
            })),
            0,
        )
    });
    for uniform in [true, false] {
        bench(
            "packed64_ra",
            if uniform {
                "group_write_uniform_delta"
            } else {
                "group_write_mixed"
            },
            4,
            iters,
            |i| {
                let vals = assigned::<4>(i, uniform);
                let word = vals
                    .into_iter()
                    .enumerate()
                    .fold(0u64, |w, (i, v)| w | ((v as u64) << (16 * i)));
                black_box(&packed).store(word, Ordering::Release);
                (1, 0)
            },
        );
    }
}

fn concurrent<W, R>(
    name: &str,
    track: &str,
    size: usize,
    readers: usize,
    millis: u64,
    mut write: W,
    read: R,
) where
    W: FnMut(usize) -> u64 + Send,
    R: Fn(usize) -> (u64, usize) + Sync,
{
    let barrier = Barrier::new(readers + 1);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let wh = scope.spawn(|| {
            let mut s = Stats {
                pin_ok: pin(0),
                ..Stats::default()
            };
            barrier.wait();
            let start = Instant::now();
            loop {
                s.checksum = s.checksum.wrapping_add(write(black_box(s.ops)));
                s.ops += 1;
                if s.ops.is_multiple_of(256) && start.elapsed() >= Duration::from_millis(millis) {
                    break;
                }
            }
            s.ns = start.elapsed().as_nanos();
            done.store(true, Ordering::Release);
            s
        });
        let mut rhs = Vec::new();
        for tid in 0..readers {
            let read = &read;
            let barrier = &barrier;
            let done = &done;
            rhs.push(scope.spawn(move || {
                let mut s = Stats {
                    pin_ok: pin(tid + 1),
                    samples: Vec::with_capacity(8192),
                    ..Stats::default()
                };
                barrier.wait();
                let start = Instant::now();
                while !done.load(Ordering::Acquire) {
                    for _ in 0..64 {
                        let (v, r) = if s.ops.is_multiple_of(1024) {
                            let t = Instant::now();
                            let result = read(black_box(s.ops + tid * 127));
                            s.samples.push(t.elapsed().as_nanos() as u64);
                            result
                        } else {
                            read(black_box(s.ops + tid * 127))
                        };
                        s.ops += 1;
                        s.checksum = s.checksum.wrapping_add(v);
                        s.retries += r;
                    }
                }
                s.ns = start.elapsed().as_nanos();
                s
            }));
        }
        let mut w = wh.join().unwrap();
        w.print(name, &format!("{track}_writer"), size, readers);
        let mut all = Stats {
            pin_ok: true,
            ..Stats::default()
        };
        for h in rhs {
            let s = h.join().unwrap();
            all.ops += s.ops;
            all.ns = all.ns.max(s.ns);
            all.retries += s.retries;
            all.checksum = all.checksum.wrapping_add(s.checksum);
            all.pin_ok &= s.pin_ok;
            all.samples.extend(s.samples);
        }
        all.print(name, &format!("{track}_readers"), size, readers);
    });
}

fn threaded(millis: u64) {
    for readers in [1, 3] {
        let n = 4095;
        for hot in [false, true] {
            let track = if hot {
                "concurrent_point_hot"
            } else {
                "concurrent_point_uniform"
            };
            let (mut w, r) = seal::new_balanced(&vec![0; n]);
            concurrent(
                "parent_sc",
                track,
                n,
                readers,
                millis,
                |i| {
                    black_box(&mut w)
                        .replace(index(i, n, hot), value(i))
                        .unwrap();
                    1
                },
                |i| {
                    let (v, c) = black_box(&r).read(index(i, n, hot));
                    (v as u64, c.retries)
                },
            );
            threaded_tree::<false>(n, hot, readers, millis, track);
            threaded_tree::<true>(n, hot, readers, millis, track);
            let cells: Vec<_> = (0..n).map(|_| AtomicU64::new(0)).collect();
            concurrent(
                "atomic64_ra",
                track,
                n,
                readers,
                millis,
                |i| {
                    black_box(&cells)[index(i, n, hot)].store(value(i) as u64, Ordering::Release);
                    1
                },
                |i| {
                    (
                        black_box(&cells)[index(i, n, hot)].load(Ordering::Acquire),
                        0,
                    )
                },
            );
            let locks: Vec<_> = (0..n).map(|_| Mutex::new(0u16)).collect();
            concurrent(
                "mutex_point",
                track,
                n,
                readers,
                millis,
                |i| {
                    *black_box(&locks)[index(i, n, hot)].lock().unwrap() = value(i);
                    1
                },
                |i| {
                    (
                        *black_box(&locks)[index(i, n, hot)].lock().unwrap() as u64,
                        0,
                    )
                },
            );
        }
        for uniform in [false, true] {
            let track = if uniform {
                "concurrent_group_uniform_delta"
            } else {
                "concurrent_group_mixed"
            };
            threaded_group::<false>(readers, millis, uniform, track);
            threaded_group::<true>(readers, millis, uniform, track);
            let seq = Sequence::<7>::new();
            concurrent(
                "sequence_ra",
                track,
                7,
                readers,
                millis,
                |i| {
                    black_box(&seq).write(2 * (i as u64 + 1), assigned(i, uniform));
                    1
                },
                |_| {
                    let (v, r) = black_box(&seq).read();
                    (sum(v), r)
                },
            );
            let lock = Mutex::new([0; 7]);
            concurrent(
                "mutex_group",
                track,
                7,
                readers,
                millis,
                |i| {
                    *black_box(&lock).lock().unwrap() = assigned(i, uniform);
                    1
                },
                |_| (sum(*black_box(&lock).lock().unwrap()), 0),
            );
            let snap = ArcSwap::from_pointee([0u16; 7]);
            concurrent(
                "arc_swap_1_9_5",
                track,
                7,
                readers,
                millis,
                |i| {
                    black_box(&snap).store(Arc::new(assigned::<7>(i, uniform)));
                    1
                },
                |_| (sum(**black_box(&snap).load()), 0),
            );
        }
    }
}
fn threaded_tree<const RA: bool>(n: usize, hot: bool, readers: usize, millis: u64, track: &str) {
    let (mut w, r) = tree::new::<RA>(&vec![0; n]);
    concurrent(
        if RA { "tree_ra" } else { "tree_sc" },
        track,
        n,
        readers,
        millis,
        |i| {
            black_box(&mut w)
                .replace(index(i, n, hot), value(i))
                .unwrap();
            1
        },
        |i| {
            let (v, r) = black_box(&r).read(index(i, n, hot));
            (v as u64, r)
        },
    );
}
fn threaded_group<const RA: bool>(readers: usize, millis: u64, uniform: bool, track: &str) {
    let (mut w, r) = group::new::<7, RA>([0; 7]);
    concurrent(
        if RA { "group_seal_ra" } else { "group_seal_sc" },
        track,
        7,
        readers,
        millis,
        |i| {
            black_box(&mut w)
                .replace_group(assigned(i, uniform))
                .unwrap();
            1
        },
        |_| {
            let (v, c) = black_box(&r).read_all_with_retries();
            (sum(v), c)
        },
    );
}

fn primitives(iters: usize) {
    let cell = AtomicU64::new(0);
    let x = black_box(&cell);
    for (name, order) in [
        ("load_relaxed", Ordering::Relaxed),
        ("load_acquire", Ordering::Acquire),
        ("load_sc", Ordering::SeqCst),
    ] {
        bench(name, "primitive", 8, iters, |_| {
            (black_box(x).load(order), 0)
        });
    }
    for (name, order) in [
        ("store_relaxed", Ordering::Relaxed),
        ("store_release", Ordering::Release),
        ("store_sc", Ordering::SeqCst),
    ] {
        bench(name, "primitive", 8, iters, |i| {
            black_box(x).store(i as u64, order);
            (1, 0)
        });
    }
    bench("swap_acqrel", "primitive", 8, iters, |i| {
        (black_box(x).swap(i as u64, Ordering::AcqRel), 0)
    });
    for n in [64, 4096, 262144] {
        let next: Vec<_> = (0..n)
            .map(|i| AtomicU64::new(((i + 1009) % n) as u64))
            .collect();
        let mut p = 0usize;
        bench("dependent_atomic_load", "primitive", n, iters, |_| {
            p = black_box(&next)[p].load(Ordering::Acquire) as usize;
            (p as u64, 0)
        });
        bench("independent_matched_stride", "primitive", n, iters, |i| {
            (
                black_box(&next)[(i.wrapping_mul(1009)) % n].load(Ordering::Acquire),
                0,
            )
        });
    }
}

fn native(iters: usize) {
    // Same immutable native object / retained ownership interface. Allocation
    // and old-root destruction are charged on write, not on scalar workloads.
    for bytes in [64, 4096] {
        let snap = ArcSwap::from_pointee(vec![7u8; bytes]);
        bench("arc_swap_borrow", "native_acquire", bytes, iters, |i| {
            let g = black_box(&snap).load();
            (g[i % bytes] as u64, 0)
        });
        bench("arc_swap_owned", "native_acquire", bytes, iters, |i| {
            let g = black_box(&snap).load_full();
            (g[i % bytes] as u64, 0)
        });
        let lock = RwLock::new(Arc::new(vec![7u8; bytes]));
        bench("rwlock_arc_owned", "native_acquire", bytes, iters, |i| {
            let g = Arc::clone(&black_box(&lock).read().unwrap());
            (g[i % bytes] as u64, 0)
        });
        bench("rwlock_borrow", "native_acquire", bytes, iters, |i| {
            let g = black_box(&lock).read().unwrap();
            (g[i % bytes] as u64, 0)
        });
        bench("arc_swap_owned", "native_publish", bytes, iters / 4, |i| {
            black_box(&snap).store(Arc::new(vec![i as u8; bytes]));
            (1, 0)
        });
        bench(
            "rwlock_arc_owned",
            "native_publish",
            bytes,
            iters / 4,
            |i| {
                let next = Arc::new(vec![i as u8; bytes]);
                let old = std::mem::replace(&mut *black_box(&lock).write().unwrap(), next);
                drop(old);
                (1, 0)
            },
        );
        let (mut writer, reader) =
            native_bridge::new::<_, 7>(std::array::from_fn(|_| vec![7u8; bytes]));
        bench(
            "seal_registry_bridge",
            "native_group_acquire_owned",
            bytes,
            iters,
            |i| {
                let guards = black_box(&reader).read_all();
                (guards.iter().map(|g| u64::from(g[i % bytes])).sum(), 0)
            },
        );
        bench(
            "seal_registry_bridge",
            "native_group_publish",
            bytes,
            iters / 4,
            |i| {
                black_box(&mut writer)
                    .replace(std::array::from_fn(|_| vec![i as u8; bytes]))
                    .unwrap();
                (1, 0)
            },
        );
        let plain = RwLock::new(std::array::from_fn::<_, 7, _>(|_| {
            Arc::new(vec![7u8; bytes])
        }));
        bench(
            "plain_registry",
            "native_group_acquire_owned",
            bytes,
            iters,
            |i| {
                let guards = {
                    let root = black_box(&plain).read().unwrap();
                    std::array::from_fn::<_, 7, _>(|k| Arc::clone(&root[k]))
                };
                (guards.iter().map(|g| u64::from(g[i % bytes])).sum(), 0)
            },
        );
        bench(
            "plain_registry",
            "native_group_publish",
            bytes,
            iters / 4,
            |i| {
                let next = std::array::from_fn(|_| Arc::new(vec![i as u8; bytes]));
                let old = std::mem::replace(&mut *black_box(&plain).write().unwrap(), next);
                drop(old);
                (1, 0)
            },
        );
    }
}

fn line_support(millis: u64) {
    // Identical 24-member layout and logical request stream for both epsilon
    // choices. Known parameter is charged as input; no free online optimizer.
    let pattern: [u16; 24] =
        std::array::from_fn(|i| if i < 8 || i == 15 || i == 23 { 1 } else { 2 });
    for epsilon in [1, 2] {
        for whole_group in [false, true] {
            for offered_rate in [0u64, 200_000] {
                let (mut w, r) = group::new::<24, true>([0; 24]);
                let mut start = None;
                let name = if epsilon == 1 {
                    "line_choice_epsilon1"
                } else {
                    "word_choice_epsilon2"
                };
                let track = format!(
                    "line_{}_{}",
                    if whole_group { "snapshot" } else { "hot_row" },
                    if offered_rate == 0 {
                        "saturated"
                    } else {
                        "rate200k"
                    }
                );
                concurrent(
                    name,
                    &track,
                    24,
                    3,
                    millis,
                    |i| {
                        if offered_rate != 0 {
                            let clock = start.get_or_insert_with(Instant::now);
                            let deadline_ns = (i as u128 * 1_000_000_000) / offered_rate as u128;
                            while clock.elapsed().as_nanos() < deadline_ns {
                                std::hint::spin_loop();
                            }
                        }
                        let next = if i.is_multiple_of(2) {
                            pattern
                        } else {
                            [0; 24]
                        };
                        black_box(&mut w)
                            .replace_group_with_parameter(black_box(next), epsilon)
                            .unwrap()
                            .stores as u64
                    },
                    |i| {
                        if whole_group {
                            let (v, c) = black_box(&r).read_all_with_retries();
                            (sum(v), c)
                        } else {
                            let (v, c) = black_box(&r).read(i % 8);
                            (v as u64, c)
                        }
                    },
                );
            }
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("scalar");
    let amount = args
        .get(2)
        .map(|s| s.parse::<usize>().expect("integer amount"))
        .unwrap_or(200_000);
    let pinned = pin(0);
    eprintln!(
        "exploratory; mode={mode}; amount={amount}; cpu0_pin={pinned}; sampling throughput=none sequential latency=1/16 separate pass concurrent latency=1/1024"
    );
    assert!(
        pinned,
        "CPU affinity setup failed; do not silently label unpinned results"
    );
    match mode {
        "scalar" => scalar(amount),
        "groups" => groups(amount),
        "threads" => threaded(amount as u64),
        "primitives" => primitives(amount),
        "native" => native(amount),
        "lines" => line_support(amount as u64),
        _ => panic!("unknown mode"),
    }
}

#[cfg(feature = "persistence")]
use super::arm_next_apply_fault;
use crate::ByteStore;
use crate::native::{Native, Quantization, VectorAdd, VectorFilter, VectorQuery, VectorSearch};
#[cfg(feature = "persistence")]
use crate::{MemoryIntrospection, WriteStore};
#[cfg(feature = "persistence")]
use std::sync::{Arc, Barrier};
#[cfg(feature = "persistence")]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(feature = "persistence")]
fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("nazo-diskann-{tag}-{}-{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn make_vec(seed: usize, dim: usize) -> Vec<f32> {
    (0..dim)
        .map(|i| {
            let x = ((seed.wrapping_mul(31).wrapping_add(i * 17)) % 97) as f32 - 48.0;
            if x == 0.0 { 1.0 } else { x }
        })
        .collect()
}

#[cfg(feature = "persistence")]
#[test]
fn true_compressed_quantization_memory_and_roundtrip() {
    let dim = 128;
    let count = 256;
    let mut mem_by_enc = [0usize; 3];
    for enc in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
        let dir = temp_dir(&format!("quant-{}", enc as u8));
        let store = WriteStore::open_with_shards(&dir, 4).unwrap();
        let db = Native::new(&store);
        let opt = VectorAdd {
            quantization: enc,
            m: 16,
            ef: 64,
            ..Default::default()
        };
        for i in 0..count {
            let v = make_vec(i + 1, dim);
            let m = format!("m{i:04}");
            let attr = format!(r#"{{"i":{i}}}"#);
            assert!(
                db.vadd_with(
                    b"vkey",
                    m.as_bytes(),
                    &v,
                    VectorAdd {
                        attr: Some(attr.as_bytes()),
                        ..opt
                    }
                )
                .unwrap()
            );
        }
        mem_by_enc[enc as usize] = store.memory_usage().unwrap().allocated_bytes;
        assert_eq!(db.vcard(b"vkey").unwrap(), count);
        let raw0 = db.vemb_raw(b"vkey", b"m0000").unwrap().unwrap();
        assert_eq!(raw0.encoding, enc);
        match enc {
            Quantization::Float => assert_eq!(raw0.data.len(), dim * 4),
            Quantization::Q8 => assert_eq!(raw0.data.len(), dim),
            Quantization::Binary => assert_eq!(raw0.data.len(), dim.div_ceil(64) * 8),
        }
        let emb0 = db.vemb(b"vkey", b"m0000").unwrap().unwrap();
        assert_eq!(emb0.len(), dim);

        // Online Checkpoint + `.nzgr` sidecar + reopen
        for i in 0..count {
            assert!(
                db.vlinks(b"vkey", format!("m{i:04}").as_bytes())
                    .unwrap()
                    .is_some()
            );
        }
        store.checkpoint().unwrap();
        drop(store);

        let store2 = WriteStore::open_with_shards(&dir, 4).unwrap();
        assert!(store2.last_vector_restore_used_graph());
        let db2 = Native::new(&store2);
        assert_eq!(db2.vcard(b"vkey").unwrap(), count);
        assert_eq!(db2.vinfo(b"vkey").unwrap().unwrap().encoding, enc);
        let raw_after = db2.vemb_raw(b"vkey", b"m0000").unwrap().unwrap();
        assert_eq!(raw_after.data, raw0.data);
        assert_eq!(
            db2.vgetattr(b"vkey", b"m0000").unwrap().as_deref(),
            Some(br#"{"i":0}"#.as_slice())
        );
        // Continue writing after restart with a unique all-positive vector
        let unique_vec = vec![1.0f32; dim];
        assert!(
            db2.vadd_with(b"vkey", b"post_restart", &unique_vec, opt)
                .unwrap()
        );
        assert_eq!(db2.vcard(b"vkey").unwrap(), count + 1);
        let hits = db2
            .vsearch(
                b"vkey",
                VectorQuery::Values(&unique_vec),
                &VectorSearch {
                    count: 5,
                    ef: 64,
                    truth: true,
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(hits[0].member, b"post_restart");
        drop(store2);
        let _ = std::fs::remove_dir_all(&dir);
    }
    // Verify real compression: Binary < Q8 < Float (no FP32 shadow copies!)
    assert!(
        mem_by_enc[2] < mem_by_enc[1] && mem_by_enc[1] < mem_by_enc[0],
        "expected Binary < Q8 < Float memory, got {:?}",
        mem_by_enc
    );
}

#[cfg(feature = "persistence")]
#[test]
fn nzgr_bitflip_falls_back_to_logical_rebuild() {
    let dir = temp_dir("nzgr-bitflip");
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    let opt = VectorAdd {
        quantization: Quantization::Q8,
        m: 16,
        ef: 64,
        ..Default::default()
    };
    for i in 0..40 {
        db.vadd_with(b"vk", format!("e{i}").as_bytes(), &make_vec(i + 1, 32), opt)
            .unwrap();
    }
    for i in 0..40 {
        assert!(
            db.vlinks(b"vk", format!("e{i}").as_bytes())
                .unwrap()
                .is_some()
        );
    }
    store.checkpoint().unwrap();
    drop(store);

    // Flip 1 bit inside `.nzgr` sidecar
    let fixed = dir.join(".nazo-fixed");
    let p = std::fs::read_dir(&fixed)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "nzgr"))
        .unwrap();
    let mut bytes = std::fs::read(&p).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 1;
    std::fs::write(&p, &bytes).unwrap();

    let store2 = WriteStore::open_with_shards(&dir, 2).unwrap();
    assert!(!store2.last_vector_restore_used_graph());
    let db2 = Native::new(&store2);
    assert_eq!(db2.vcard(b"vk").unwrap(), 40);
    assert!(db2.vismember(b"vk", b"e39").unwrap());
    drop(store2);

    // Keep the checksum valid so only the sparse slot guard causes fallback.
    bytes[mid] ^= 1;
    let degree = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    let slot = 28 + 4 * degree;
    bytes[slot..slot + 4].copy_from_slice(&32768u32.to_le_bytes());
    let end = bytes.len() - 4;
    let crc = crc32fast::hash(&bytes[..end]);
    bytes[end..].copy_from_slice(&crc.to_le_bytes());
    std::fs::write(&p, bytes).unwrap();
    let store2 = WriteStore::open_with_shards(&dir, 2).unwrap();
    assert!(!store2.last_vector_restore_used_graph());
    assert_eq!(Native::new(&store2).vcard(b"vk").unwrap(), 40);
    drop(store2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "persistence")]
#[test]
fn post_wal_fault_fences_standalone_and_transaction() {
    let dir = temp_dir("post-wal-fence");
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    let opt = VectorAdd {
        quantization: Quantization::Float,
        m: 16,
        ef: 64,
        ..Default::default()
    };
    db.vadd_with(b"vk", b"a", &make_vec(1, 16), opt).unwrap();

    // Neither non-finite input nor overflow from finite components may
    // poison the WAL or fence subsequent valid writes.
    for x in [f32::MAX, f32::INFINITY, f32::NAN] {
        assert_eq!(
            db.vadd_with(b"vk", b"bad", &[x; 16], opt)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert_eq!(db.vcard(b"vk").unwrap(), 1);
    }

    // 1. Standalone VADD post-WAL fault -> store must fence!
    arm_next_apply_fault(1);
    assert!(db.vadd_with(b"vk", b"b", &make_vec(2, 16), opt).is_err());
    // Subsequent write must be rejected because WAL is fenced
    assert!(db.vadd_with(b"vk", b"c", &make_vec(3, 16), opt).is_err());
    drop(store);

    // Reopen recovers WAL-committed `a` and `b` (never `c`)
    let store2 = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db2 = Native::new(&store2);
    assert_eq!(db2.vcard(b"vk").unwrap(), 2);
    assert!(db2.vismember(b"vk", b"b").unwrap());
    assert!(!db2.vismember(b"vk", b"c").unwrap());

    // 2. Transactional ContainerDelta post-WAL fault -> store must fence!
    arm_next_apply_fault(1);
    let tx_err = store2.transaction_scope(|read| {
        let mut sets = crate::byte_memory::ScopedSets::new(|_| {});
        let entry = read.scope_entry(b"vk");
        assert!(sets.bind(b"vk", entry, 0, 1));
        let backend = sets.backend().unwrap().vector_backend().unwrap();
        assert!(
            backend
                .vec_vadd(b"vk", b"overflow", &[f32::MAX; 16], opt)
                .is_err()
        );
        assert_eq!(
            backend.vec_vadd(b"vk", b"tx_fail", &make_vec(4, 16), opt)?,
            Some(true)
        );
        let mut edits = Vec::new();
        sets.finish(|_, edit| edits.push((b"vk".to_vec(), edit)))?;
        Ok((edits, ()))
    });
    assert!(tx_err.is_err(), "expected post-WAL tx apply error");
    // Store MUST be fenced now — subsequent writes must fail!
    assert!(
        db2.vadd_with(b"vk", b"after_tx_fence", &make_vec(5, 16), opt)
            .is_err()
    );
    drop(store2);

    // Reopen recovers WAL-committed `tx_fail` (never `after_tx_fence`)
    let store3 = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db3 = Native::new(&store3);
    assert_eq!(db3.vcard(b"vk").unwrap(), 3);
    assert!(db3.vismember(b"vk", b"tx_fail").unwrap());
    assert!(!db3.vismember(b"vk", b"after_tx_fence").unwrap());
    drop(store3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "persistence")]
#[test]
fn concurrent_last_vrem_leaves_zero_zombies() {
    let dir = temp_dir("conc-vrem");
    let store = Arc::new(WriteStore::open_with_shards(&dir, 2).unwrap());
    let opt = VectorAdd {
        quantization: Quantization::Q8,
        m: 8,
        ef: 32,
        ..Default::default()
    };
    for r in 0..80 {
        let key = format!("k{r}");
        let db = Native::new(store.as_ref());
        db.vadd_with(key.as_bytes(), b"m1", &make_vec(1, 16), opt)
            .unwrap();
        db.vadd_with(key.as_bytes(), b"m2", &make_vec(2, 16), opt)
            .unwrap();
        let bar = Arc::new(Barrier::new(2));
        let s1 = store.clone();
        let b1 = bar.clone();
        let k1 = key.clone();
        let t1 = std::thread::spawn(move || {
            b1.wait();
            Native::new(s1.as_ref()).vrem(k1.as_bytes(), b"m1").unwrap()
        });
        let s2 = store.clone();
        let b2 = bar.clone();
        let k2 = key.clone();
        let t2 = std::thread::spawn(move || {
            b2.wait();
            Native::new(s2.as_ref()).vrem(k2.as_bytes(), b"m2").unwrap()
        });
        assert!(t1.join().unwrap());
        assert!(t2.join().unwrap());
        assert!(!db.exists(key.as_bytes()).unwrap());
    }
    drop(store);
    let store2 = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db2 = Native::new(&store2);
    for r in 0..80 {
        assert!(!db2.exists(format!("k{r}").as_bytes()).unwrap());
    }
    drop(store2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_vector_growth_accounts_for_all_members_with_access_tracking() {
    let store = ByteStore::new(1);
    store
        .configure_access(crate::AccessConfig {
            mode: crate::AccessMode::Lru,
            ..Default::default()
        })
        .unwrap();
    let opt = VectorAdd {
        quantization: Quantization::Float,
        ..Default::default()
    };
    let limit = super::flat_limit(opt.quantization, 33) as u32;
    let add = |id: u32| {
        assert!(
            Native::new(&store)
                .vadd_with(b"v", &id.to_le_bytes(), &make_vec(id as usize, 33), opt)
                .unwrap()
        );
    };
    for id in 0..limit {
        add(id);
    }
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for writer in 0..4 {
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for i in 0..128 {
                    add(limit + writer * 128 + i);
                }
            });
        }
    });
    store
        .with_vector(b"v", None, |nv| {
            assert_eq!(nv.len(), limit as usize + 512);
            // Check both owners across the transition, including the original flat rows.
            for id in 0..limit + 512 {
                let raw = nv.vemb_raw(&id.to_le_bytes()).unwrap().unwrap();
                let expected: Vec<u8> = make_vec(id as usize, 33)
                    .iter()
                    .flat_map(|x| (x / raw.norm).to_le_bytes())
                    .collect();
                assert_eq!(raw.data, expected, "member {id}");
            }
            assert_eq!(
                nv.accounted.load(std::sync::atomic::Ordering::Acquire),
                nv.memory_bytes()
            );
            assert!(!nv.image_was_materialized());
            Ok(())
        })
        .unwrap()
        .unwrap();
}

#[test]
fn zero_materialization_metadata_and_memory_lifecycle() {
    let store = ByteStore::new(4);
    let base_mem = store.memory_usage().allocated_bytes;
    let db = Native::new(&store);
    let opt = VectorAdd {
        quantization: Quantization::Q8,
        m: 16,
        ef: 64,
        ..Default::default()
    };
    for i in 0..50 {
        db.vadd_with(
            b"zv",
            format!("e{i:02}").as_bytes(),
            &make_vec(i + 1, 64),
            opt,
        )
        .unwrap();
    }
    let after_add = store.memory_usage().allocated_bytes;
    assert!(after_add > base_mem);

    // TYPE, EXISTS, WATCH, MEMORY USAGE must NOT materialize canonical image
    assert_eq!(db.key_type(b"zv").unwrap(), "vectorset");
    assert!(db.exists(b"zv").unwrap());
    assert!(store.contains_key(b"zv"));
    assert_eq!(
        store.count_existing(&[b"zv", b"missing", b"zv"]).unwrap(),
        2
    );
    #[cfg(feature = "key-watch")]
    let watches = store.watch_keys(&[b"zv"]).unwrap();
    let km = store.key_memory(b"zv").unwrap();
    assert_eq!(km.value_type, "vectorset");
    assert_eq!(km.encoding, "native-vector");
    assert!(km.allocated_bytes > 0);

    // Confirm image_was_materialized == false!
    store
        .with_vector(b"zv", None, |nv| {
            assert!(!nv.image_was_materialized());
            Ok(())
        })
        .unwrap()
        .unwrap();

    // Mutating must invalidate WATCH
    db.vsetattr(b"zv", b"e00", br#"{"tag":"hot"}"#).unwrap();
    #[cfg(feature = "key-watch")]
    assert!(!watches[0].unchanged_at(std::time::Instant::now()));

    // Transactional VRANDMEMBER (negative with replacement & positive without replacement)
    type TxReads = (
        Vec<Vec<u8>>,
        Vec<Vec<u8>>,
        Vec<Vec<u8>>,
        Vec<crate::native::VectorHit>,
    );
    let (pos_sample, neg_sample, range_res, filter_hits): TxReads = store
        .transaction_scope(|read| {
            let mut sets = crate::byte_memory::ScopedSets::new(|_| {});
            assert!(sets.bind(b"zv", read.scope_entry(b"zv"), 0, 1));
            let vb = sets.backend().unwrap().vector_backend().unwrap();
            let pos = vb.vec_vrandmember(b"zv", 5)?.unwrap();
            let neg = vb.vec_vrandmember(b"zv", -80)?.unwrap();
            let rng = vb.vec_vrange(b"zv", b"[e10", b"[e14", -1)?.unwrap();
            let flt = VectorFilter::parse(b".tag == \"hot\"").unwrap();
            let hits = vb
                .vec_vsearch(
                    b"zv",
                    VectorQuery::Values(&make_vec(1, 64)),
                    &VectorSearch {
                        count: 5,
                        ef: 32,
                        filter: Some(&flt),
                        filter_ef: Some(64),
                        ..Default::default()
                    },
                )?
                .unwrap()
                .unwrap();
            Ok((Vec::new(), (pos, neg, rng, hits)))
        })
        .unwrap();
    assert_eq!(pos_sample.len(), 5);
    assert_eq!(
        pos_sample
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        5
    );
    assert_eq!(neg_sample.len(), 80);
    assert_eq!(
        rng_to_strs(&range_res),
        vec!["e10", "e11", "e12", "e13", "e14"]
    );
    assert_eq!(filter_hits.len(), 1);
    assert_eq!(filter_hits[0].member, b"e00");

    // Deleting key releases Totals.resident cleanly back near baseline
    assert!(store.remove(b"zv").is_some());
    let after_del = store.memory_usage().allocated_bytes;
    assert!(
        after_del <= base_mem + 8192,
        "expected memory reclaimed after DEL: base={base_mem} after_del={after_del}"
    );
}

fn rng_to_strs(v: &[Vec<u8>]) -> Vec<String> {
    v.iter()
        .map(|b| String::from_utf8(b.clone()).unwrap())
        .collect()
}

#[test]
fn exact_top_k_matches_full_scan_for_each_encoding() {
    for quantization in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
        let store = ByteStore::new(1);
        let db = Native::new(&store);
        let opt = VectorAdd {
            quantization,
            ..Default::default()
        };
        for i in 0..48u8 {
            db.vadd_with(b"v", &[i], &make_vec(i.into(), 65), opt)
                .unwrap();
        }
        let query = make_vec(51, 65);
        let scores = |count| {
            db.vsearch(
                b"v",
                VectorQuery::Values(&query),
                &VectorSearch {
                    count,
                    truth: true,
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap()
            .into_iter()
            .map(|hit| hit.score)
            .collect::<Vec<_>>()
        };
        let all = scores(48);
        assert_eq!(all.len(), 48);
        assert_eq!(scores(7), all[..7]);
    }
}

#[test]
fn epsilon_and_projection_match_exact_and_indexed_search() {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    let opt = VectorAdd {
        quantization: Quantization::Float,
        ..Default::default()
    };
    db.vadd_with(b"v", b"x", &[1., 0.], opt).unwrap();
    db.vadd_with(b"v", b"y", &[0., 1.], opt).unwrap();
    for truth in [false, true] {
        let search = |epsilon| {
            db.vsearch(
                b"v",
                VectorQuery::Values(&[1., 0.]),
                &VectorSearch {
                    epsilon,
                    truth,
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap()
        };
        assert_eq!(search(0.5).len(), 2);
        assert_eq!(search(0.49).len(), 1);
    }
    let reduced = VectorAdd {
        reduce: Some(2),
        ..opt
    };
    db.vadd_with(b"p", b"x", &[1., 2., 3., 4.], reduced)
        .unwrap();
    let projected = db.vemb(b"p", b"x").unwrap().unwrap();
    assert_eq!(projected.len(), 2);
    assert_eq!(
        db.vsearch(
            b"p",
            VectorQuery::Values(&projected),
            &VectorSearch::default()
        )
        .unwrap()
        .unwrap()[0]
            .member,
        b"x"
    );
    assert!(db.vadd_with(b"p", b"y", &[1., 2., 3., 4.], opt).is_err());
}

#[cfg(feature = "persistence")]
#[test]
fn staged_reduce_reuses_only_the_matching_add_and_replays_original_inputs() -> std::io::Result<()> {
    use crate::native::{RowUse, SetBackend, SetPlan};
    let dir = temp_dir("staged-reduce");
    let opt = VectorAdd {
        quantization: Quantization::Float,
        reduce: Some(3),
        ..Default::default()
    };
    let first = [1., 2., -3., 4., 5.];
    let last = [4., -3., 2., 1., 5.];
    let store = WriteStore::open_with_shards(&dir, 2)?;
    let db = Native::new(&store);
    db.vadd_with(b"old", b"seed", &first, opt)?;
    db.vadd_with(b"old", b"other", &last, opt)?;
    let expected = db.vemb_raw(b"old", b"seed")?.unwrap();
    let replaced = db.vemb_raw(b"old", b"other")?.unwrap();
    assert_ne!(expected.data, replaced.data);
    let keys = [b"old", b"new"];
    for key in keys {
        store
            .stage_set(
                SetPlan {
                    physical: &[key],
                    logical: &[key],
                    member_keys: &[RowUse::Vectors],
                    millis: &|| 0,
                    resident_only: false,
                    bound: 1,
                    changed: |_| {},
                    published: || {},
                },
                &mut |batch, _| {
                    let v = batch.vector_backend().unwrap();
                    assert_eq!(v.vec_vadd(key, b"a", &first, opt)?, Some(true));
                    v.vec_vsetattr(key, b"a", b"one")?;
                    v.vec_vsetattr(key, b"a", b"two")?;
                    for _ in 0..2 {
                        let raw = v.vec_vemb_raw(key, b"a")?.unwrap().unwrap();
                        assert_eq!(raw.data, expected.data);
                        assert_eq!(raw.norm.to_bits(), expected.norm.to_bits());
                    }
                    assert!(v.vec_vadd(key, b"a", &first[..4], opt).is_err());
                    assert_eq!(v.vec_vadd(key, b"a", &last, opt)?, Some(false));
                    assert_eq!(
                        v.vec_vemb_raw(key, b"a")?.unwrap().unwrap().data,
                        replaced.data
                    );
                    assert_eq!(v.vec_vgetattr(key, b"a")?.unwrap().unwrap(), b"two");
                    v.vec_vadd(
                        key,
                        b"b",
                        &first,
                        VectorAdd {
                            attr: Some(b"one"),
                            ..opt
                        },
                    )?;
                    v.vec_vadd(
                        key,
                        b"b",
                        &last,
                        VectorAdd {
                            attr: Some(b""),
                            ..opt
                        },
                    )?;
                    assert_eq!(v.vec_vinfo(key)?.unwrap().attrs, 1);
                    Ok(vec![crate::Change::Keep.into()])
                },
            )
            .expect("staged vector transaction")?;
    }
    drop(store);
    let store = WriteStore::open_with_shards(&dir, 2)?;
    let db = Native::new(&store);
    for key in keys {
        let info = db.vinfo(key)?.unwrap();
        assert_eq!((info.dim, info.input, info.attrs), (3, 5, 1));
        assert_eq!(db.vgetattr(key, b"a")?.unwrap(), b"two");
        assert_eq!(db.vgetattr(key, b"b")?, None);
        for member in [b"a", b"b"] {
            let raw = db.vemb_raw(key, member)?.unwrap();
            assert_eq!(raw.data, replaced.data);
            assert_eq!(raw.norm.to_bits(), replaced.norm.to_bits());
        }
    }
    drop(store);
    std::fs::remove_dir_all(dir)
}

#[cfg(feature = "persistence")]
#[test]
fn reduced_wal_preserves_dimensions_and_concurrent_overwrites() {
    let dir = temp_dir("reduced-wal");
    let opt = VectorAdd {
        quantization: Quantization::Float,
        reduce: Some(8),
        ..Default::default()
    };
    let expected = {
        let store = WriteStore::open_with_shards(&dir, 2).unwrap();
        store
            .configure_access(crate::AccessConfig {
                mode: crate::AccessMode::Lru,
                ..Default::default()
            })
            .unwrap();
        let db = Native::new(&store);
        db.vadd_with(b"v", b"same", &make_vec(1, 32), opt).unwrap();
        let barrier = Barrier::new(4);
        std::thread::scope(|scope| {
            for t in 0..4 {
                let start = &barrier;
                let store = &store;
                scope.spawn(move || {
                    start.wait();
                    for i in 1..=40 {
                        let tag = [t, i];
                        assert!(
                            !Native::new(store)
                                .vadd_with(
                                    b"v",
                                    b"same",
                                    &make_vec((t as usize) * 100 + i as usize, 32),
                                    VectorAdd {
                                        attr: Some(&tag),
                                        ..opt
                                    }
                                )
                                .unwrap()
                        );
                    }
                });
            }
        });
        (
            db.vemb_raw(b"v", b"same").unwrap().unwrap().data,
            db.vgetattr(b"v", b"same").unwrap(),
        )
    };
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    let info = db.vinfo(b"v").unwrap().unwrap();
    assert_eq!((info.dim, info.input, info.count), (8, 32, 1));
    assert_eq!(
        db.vemb_raw(b"v", b"same").unwrap().unwrap().data,
        expected.0
    );
    assert_eq!(db.vgetattr(b"v", b"same").unwrap(), expected.1);
    assert!(db.vadd_with(b"v", b"next", &make_vec(9, 32), opt).unwrap());
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "persistence")]
#[test]
fn swapped_valid_graph_cannot_replace_logical_vectors() {
    let dir = temp_dir("swapped-graphs");
    let opt = VectorAdd {
        quantization: Quantization::Float,
        ..Default::default()
    };
    let keys = [b"left".as_slice(), b"right".as_slice()];
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    for (i, key) in keys.iter().enumerate() {
        db.vadd_with(key, b"m", &make_vec(i + 3, 64), opt).unwrap();
        db.vadd_with(key, b"n", &make_vec(i + 7, 64), opt).unwrap();
    }
    let expected = keys.map(|key| db.vemb_raw(key, b"m").unwrap().unwrap().data);
    for key in keys {
        assert!(db.vlinks(key, b"m").unwrap().is_some());
    }
    store.checkpoint().unwrap();
    drop(store);
    let files: Vec<_> = std::fs::read_dir(dir.join(".nazo-fixed"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "nzgr"))
        .collect();
    assert_eq!(files.len(), 2);
    let first = std::fs::read(&files[0]).unwrap();
    std::fs::copy(&files[1], &files[0]).unwrap();
    std::fs::write(&files[1], first).unwrap();
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    assert!(!store.last_vector_restore_used_graph());
    let db = Native::new(&store);
    assert_eq!(
        keys.map(|key| db.vemb_raw(key, b"m").unwrap().unwrap().data),
        expected
    );
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "persistence")]
#[test]
fn graph_files_follow_the_published_generation() {
    let dir = temp_dir("graph-cleanup");
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    db.vadd(b"v", b"a", &[1., 2.]).unwrap();
    db.vadd(b"v", b"c", &[3., 4.]).unwrap();
    assert!(db.vlinks(b"v", b"a").unwrap().is_some());
    store.checkpoint().unwrap();
    let area = dir.join(".nazo-fixed");
    let old_graph = std::fs::read_dir(&area)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "nzgr"))
        .unwrap();
    let keep = area.join("vector-graph-0-unrelated.nzgr");
    std::fs::write(&keep, b"keep").unwrap();
    db.vadd(b"v", b"b", &[2., 3.]).unwrap();
    store.checkpoint().unwrap();
    assert!(
        !old_graph.exists(),
        "retire old graphs without waiting for reopen"
    );
    assert!(keep.exists());
    drop(store);
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    assert_eq!(Native::new(&store).vcard(b"v").unwrap(), 3);
    assert!(store.last_vector_restore_used_graph());
    assert!(keep.exists());
    assert_eq!(
        std::fs::read_dir(area)
            .unwrap()
            .filter(|e| e
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "nzgr"))
            .count(),
        2
    );
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn flat_q8_selects_by_cosine_but_reports_and_filters_by_stored_score() {
    // Rounding produces [127, 61] for both the query and a, [127, 62] for b.
    // The stored scale makes b score higher even though a has the same direction.
    for dim in [2, 128] {
        let mut q = vec![0.0; dim];
        q[..2].copy_from_slice(&[1.0, 0.48]);
        let (nv, _) = super::NativeVector::from_first(&q, dim, 8, 32, Quantization::Q8).unwrap();
        for (name, y) in [(b"b", 0.485), (b"a", 0.484), (b"c", -1.0)] {
            let mut row = q.clone();
            row[1] = y;
            nv.vadd(name, &row, None).unwrap();
        }
        let search = |count, truth, epsilon| {
            nv.vsearch(
                VectorQuery::Values(&q),
                &VectorSearch {
                    count,
                    truth,
                    epsilon,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let exact = search(3, true, 2.0);
        assert_eq!(exact[0].member, b"b");
        assert_eq!(exact[0].score, 1.0);
        assert_eq!(exact[1].member, b"a");
        assert!(exact[1].score < 0.9995);
        assert_eq!(search(1, true, 2.0)[0].member, b"b");
        let nearest = search(1, false, 2.0);
        assert_eq!(nearest[0].member, b"a");
        assert_eq!(nearest[0].score, exact[1].score);
        let both = search(2, false, 2.0);
        assert_eq!(both[0].member, b"b");
        assert_eq!(both[1].member, b"a");
        assert_eq!(search(1, false, 0.0005)[0].member, b"b");
    }
}

#[test]
fn packed_scan_keeps_scores_after_cross_block_removal() {
    for enc in [Quantization::Q8, Quantization::Binary] {
        for dim in [17, 64, 100, 127, 128, 130, 385] {
            let q = enc.encode(&make_vec(17, dim)).unwrap();
            let mut rows = Vec::new();
            let mut flat = super::Flat::default();
            for i in 0..530 {
                let e = enc.encode(&make_vec(i, dim)).unwrap();
                flat.push(
                    i as u64,
                    &e.data,
                    (enc == Quantization::Q8).then_some(e.range),
                );
                rows.push(e);
            }
            flat.remove(0, enc.bytes(dim));
            let mut count = 0;
            flat.scan_quantized(enc, dim, &q, |id, rank, dist, raw| {
                let row = &rows[id as usize];
                assert_eq!(raw, &row.data[..]);
                assert_eq!(dist.to_bits(), enc.distance(dim, &q, row).to_bits());
                if enc == Quantization::Q8 {
                    let dot = |a: &[u8], b: &[u8]| {
                        a.iter()
                            .zip(b)
                            .map(|(&x, &y)| i32::from(x as i8) * i32::from(y as i8))
                            .sum::<i32>() as f32
                    };
                    let norm = dot(raw, raw).sqrt();
                    assert_eq!(rank, -dot(&q.data, raw) * norm.recip());
                }
                count += 1;
            });
            assert_eq!(count, 529);
        }
    }
}

#[test]
fn flat_scan_matches_individual_scores() {
    let enc = Quantization::Float;
    for dim in [1, 15, 16, 17, 63, 128, 384] {
        let query = enc.encode(&make_vec(0, dim)).unwrap();
        let rows: Vec<_> = (1..34)
            .map(|i| enc.encode(&make_vec(i, dim)).unwrap())
            .collect();
        let blocks: Vec<Vec<u8>> = rows
            .chunks(8)
            .map(|part| part.iter().flat_map(|r| r.data.iter().copied()).collect())
            .collect();
        let mut scores = Vec::new();
        super::super::encoding::scan_float(&query.data, &blocks, |d| scores.push(d.to_bits()));
        assert_eq!(
            scores,
            rows.iter()
                .map(|r| enc.distance(dim, &query, r).to_bits())
                .collect::<Vec<_>>()
        );
    }
}

#[cfg(feature = "persistence")]
#[test]
fn direct_vector_rows_preserve_protection_and_expiry_after_restore() {
    let dir = temp_dir("resident-key");
    let keys: [&[u8]; 2] = [b"short", b"a long vector key with a packed suffix"];
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    for key in keys {
        assert!(db.vadd(key, b"member", &[1., 2.]).unwrap());
        assert!(db.pexpire(key, 600_000).unwrap());
        assert_eq!(db.set_no_evict(key, true).unwrap(), Some(true));
    }
    store.checkpoint().unwrap();
    drop(store);
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    for key in keys {
        assert_eq!(db.vcard(key).unwrap(), 1);
        assert!(db.ttl(key).unwrap() > 0);
        assert_eq!(db.no_evict(key).unwrap(), Some(true));
        assert!(db.vrem(key, b"member").unwrap());
        assert!(!db.exists(key).unwrap());
    }
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "persistence")]
#[test]
fn checkpoint_keeps_flat_and_partially_linked_rows_logical() {
    let dir = temp_dir("flat-restart");
    let opt = VectorAdd {
        quantization: Quantization::Float,
        ..Default::default()
    };
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    for i in 0usize..1500 {
        db.vadd_with(b"v", &i.to_le_bytes(), &make_vec(i, 17), opt)
            .unwrap();
    }
    db.vrem(b"v", &7usize.to_le_bytes()).unwrap();
    db.vsetattr(b"v", &1499usize.to_le_bytes(), b"ok").unwrap();
    let before = db
        .vemb_raw(b"v", &1499usize.to_le_bytes())
        .unwrap()
        .unwrap();
    let has_graph = || {
        std::fs::read_dir(dir.join(".nazo-fixed"))
            .unwrap()
            .any(|e| e.unwrap().path().extension().is_some_and(|s| s == "nzgr"))
    };
    store.checkpoint().unwrap();
    assert!(!has_graph());
    db.vadd_with(b"v", b"tail", &make_vec(1500, 17), opt)
        .unwrap();
    drop(store);
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    assert_eq!(db.vcard(b"v").unwrap(), 1500);
    assert!(db.vismember(b"v", b"tail").unwrap());
    assert!(!db.vismember(b"v", &7usize.to_le_bytes()).unwrap());
    assert_eq!(
        db.vemb_raw(b"v", &1499usize.to_le_bytes())
            .unwrap()
            .unwrap()
            .data,
        before.data
    );
    assert_eq!(
        db.vgetattr(b"v", &1499usize.to_le_bytes())
            .unwrap()
            .as_deref(),
        Some(b"ok".as_slice())
    );
    store.checkpoint().unwrap();
    assert!(!has_graph());
    assert!(db.vlinks(b"v", b"tail").unwrap().is_some());
    db.vsetattr(b"v", b"tail", b"changed").unwrap();
    store.checkpoint().unwrap();
    assert!(!has_graph());
    drop(store);
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    let db = Native::new(&store);
    assert_eq!(db.vcard(b"v").unwrap(), 1500);
    assert_eq!(db.vgetattr(b"v", b"tail").unwrap().unwrap(), b"changed");
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cold_links_bound_large_m_without_starting_writer_helpers() {
    std::thread::spawn(|| {
        crate::native::vector::Linkers::new(|| panic!("a single VLINKS started the writer pool"))
            .install();
        let (nv, _) =
            super::NativeVector::from_first(&make_vec(0, 17), 17, 4096, 64, Quantization::Float)
                .unwrap();
        for i in 0..256usize {
            nv.vadd(&i.to_le_bytes(), &make_vec(i, 17), None).unwrap();
        }
        nv.vlinks(&0usize.to_le_bytes()).unwrap().unwrap();
        assert_eq!(
            nv.flat.read().ids.len(),
            256 - super::VectorIndex::MAX_DEGREE - 1
        );
    })
    .join()
    .unwrap();
}

#[test]
fn partial_graph_and_flat_prefix_contribute_to_the_same_top_k() {
    let enc = Quantization::Float;
    assert_eq!(super::flat_limit(enc, 128), 4096);
    assert_eq!(super::flat_limit(enc, 1024), 512);
    let (nv, _) = super::NativeVector::from_first(&[1., 0.], 2, 8, 32, enc).unwrap();
    for i in 0..256u16 {
        let angle = f32::from(i) * 0.01;
        nv.vadd(&i.to_le_bytes(), &[angle.cos(), angle.sin()], None)
            .unwrap();
    }
    for i in 0..128u16 {
        nv.vlinks(&i.to_le_bytes()).unwrap().unwrap();
    }
    let mid = 1.275f32;
    let query = VectorQuery::Values(&[mid.cos(), mid.sin()]);
    for truth in [true, false] {
        let hits = nv
            .vsearch(
                query,
                &VectorSearch {
                    count: 2,
                    ef: 64,
                    truth,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut keys: Vec<_> = hits.into_iter().map(|h| h.member).collect();
        keys.sort();
        assert_eq!(keys, [127u16.to_le_bytes(), 128u16.to_le_bytes()]);
    }
}

#[test]
fn flat_blocks_swap_and_reuse_whole_rows() {
    for width in [19, 512, 8193] {
        let mut flat = super::Flat::default();
        let rows = (1..)
            .find(|&i| super::Flat::location(i, width).0 == 1)
            .unwrap();
        let mut charged = 0;
        let append = |flat: &mut super::Flat, id: usize| {
            let mut bytes = vec![id as u8; width];
            bytes[..8].copy_from_slice(&(id as u64).to_le_bytes());
            flat.push(id as u64, &bytes, Some(id as f32))
        };
        for i in 0..=rows * 8 {
            charged += append(&mut flat, i);
        }
        assert_eq!(charged, flat.allocated_bytes());
        flat.remove(0, width);
        flat.remove(rows, width);
        assert_eq!(append(&mut flat, rows * 9), 0);
        assert_eq!(append(&mut flat, rows * 10), 0);
        let id = (rows * 11) as u64;
        let mut replacement = vec![id as u8; width];
        replacement[..8].copy_from_slice(&id.to_le_bytes());
        flat.replace(rows, id, &replacement, id as f32);
        assert_eq!(flat.ids[rows], id);
        assert_eq!(
            flat.q8[rows].inv_norm,
            super::Q8Scale::new(&replacement, id as f32).inv_norm
        );
        for (i, id) in flat.ids.iter().enumerate() {
            let row = flat.row(i, width);
            assert_eq!(flat.q8[i].range, *id as f32);
            assert_eq!(row[..8], id.to_le_bytes());
            assert!(row[8..].iter().all(|&byte| byte == *id as u8));
        }
        assert_eq!(charged, flat.allocated_bytes());
    }
}

#[test]
fn flat_rows_migrate_once_across_overwrites_and_deletes() {
    use std::sync::atomic::Ordering;
    for enc in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
        let (nv, _) = super::NativeVector::from_first(&make_vec(0, 17), 17, 8, 32, enc).unwrap();
        let add = |i: usize| nv.vadd(&i.to_le_bytes(), &make_vec(i, 17), None).unwrap();
        let limit = super::flat_limit(enc, 17);
        assert_eq!(limit, 4096);
        assert_eq!(super::flat_limit(Quantization::Float, 512), 1024);
        for i in 0..limit {
            assert!(add(i));
        }
        assert_eq!(nv.phase.load(Ordering::Acquire), super::FLAT);
        assert_eq!(nv.flat.read().ids.len(), limit);
        assert!(nv.index.get().is_none());
        assert!(add(limit));
        assert!(nv.index.get().is_some());
        assert_eq!(nv.flat.read().ids.len(), limit - 1);
        // The newest and oldest rows now have different owners.
        for i in [0, limit] {
            assert!(
                !nv.vadd(&i.to_le_bytes(), &make_vec(51, 17), Some(b"ok"))
                    .unwrap()
            );
            assert_eq!(
                nv.vgetattr(&i.to_le_bytes()).as_deref(),
                Some(b"ok".as_slice())
            );
            assert!(nv.vrem(&i.to_le_bytes()).unwrap());
            assert!(nv.vemb_raw(&i.to_le_bytes()).unwrap().is_none());
        }
        let verify = || {
            let mut ids = std::collections::HashSet::new();
            nv.for_each_row(|id, raw| {
                assert!(ids.insert(id));
                assert_eq!(raw.len(), enc.bytes(17));
            });
            assert_eq!(ids.len(), nv.len());
            for i in 1..limit {
                let row = nv.vemb_raw(&i.to_le_bytes()).unwrap().unwrap();
                assert_eq!(
                    row.data,
                    enc.encode(&make_vec(i, 17)).unwrap().data.as_ref()
                );
            }
        };
        verify();
        let hits = nv
            .vsearch(
                VectorQuery::Values(&make_vec(3, 17)),
                &VectorSearch {
                    count: limit,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(hits.len(), nv.len());
        for i in limit + 1..=limit * 2 + 1 {
            assert!(add(i));
        }
        assert_eq!(nv.phase.load(Ordering::Acquire), super::LINKED);
        assert_eq!(nv.flat.read().allocated_bytes(), 0);
        verify();
    }
}

#[test]
fn float_scan_preserves_fused_lanes_and_scalar_tail() {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if std::is_x86_feature_detected!("fma") && std::is_x86_feature_detected!("avx2") {
        let wide =
            std::is_x86_feature_detected!("avx512f") && std::is_x86_feature_detected!("avx512bw");
        for dim in [16, 17, 31, 32, 65, 100, 128, 385] {
            let enc = Quantization::Float;
            let a = enc.encode(&make_vec(5, dim)).unwrap();
            let b = enc.encode(&make_vec(23, dim)).unwrap();
            let value = |bytes: &[u8], i: usize| {
                f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
            };
            let step = |i, acc| value(&a.data, i).mul_add(value(&b.data, i), acc);
            let mut lanes = [0.0f32; 16];
            let end = dim / 16 * 16;
            for i in 0..end {
                lanes[i % 16] = step(i, lanes[i % 16]);
            }
            for n in [8, 4] {
                for i in 0..n {
                    lanes[i] += lanes[i + n];
                }
            }
            let mut dot = if wide {
                (lanes[0] + lanes[2]) + (lanes[1] + lanes[3])
            } else {
                (lanes[0] + lanes[1]) + (lanes[2] + lanes[3])
            };
            for i in end..dim {
                dot = step(i, dot);
            }
            assert_eq!(enc.distance(dim, &a, &b).to_bits(), (1.0 - dot).to_bits());
        }
    }
}

#[test]
fn vector_input_errors_precede_wal_and_replay_checks_dimensions() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    let opt = VectorAdd {
        quantization: Quantization::Float,
        reduce: Some(2),
        ..Default::default()
    };
    Native::new(&store).vadd_with(b"k", b"a", &[1., 2., 3., 4.], opt)?;
    for (options, expected) in [
        (
            VectorAdd {
                quantization: Quantization::Q8,
                m: 4,
                ..opt
            },
            "ERR asked quantization mismatch with existing vector set",
        ),
        (
            VectorAdd { m: 4, ..opt },
            "ERR asked M value mismatch with existing vector set",
        ),
        (
            VectorAdd {
                reduce: None,
                ..opt
            },
            "ERR Vector dimension mismatch - got 3 but set has 2",
        ),
        (
            opt,
            "ERR Input dimension mismatch for projection - got 3 but projection expects 4",
        ),
    ] {
        let error = store
            .vec_vadd_with_wal(
                b"k",
                b"new",
                &[1.; 3],
                options,
                |_, _| panic!("invalid input reached WAL"),
                |_| panic!("invalid input reached apply"),
            )
            .unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
    let (nv, _) = super::NativeVector::from_first(&[1.; 4], 2, 16, 32, Quantization::Float)?;
    assert!(nv.vadd(b"new", &[1.; 3], None).is_err());
    assert_eq!(nv.len(), 0);
    Ok(())
}

#[test]
fn linked_float_and_q8_keep_the_exact_score_for_the_same_member() -> std::io::Result<()> {
    for enc in [Quantization::Float, Quantization::Q8] {
        let (nv, _) = super::NativeVector::from_first(&[3., 4., 0.], 3, 8, 32, enc)?;
        nv.vadd(b"a", &[3., 4., 0.], None)?;
        nv.vadd(b"b", &[-3., -4., 0.], None)?;
        let query = VectorQuery::Values(&[1., 1., 1.]);
        let opt = VectorSearch {
            count: 1,
            ..Default::default()
        };
        let exact = nv.vsearch(query, &VectorSearch { truth: true, ..opt })?;
        nv.vlinks(b"a")?.unwrap();
        let linked = nv.vsearch(query, &opt)?;
        assert_eq!(linked[0].member, exact[0].member);
        assert_eq!(linked[0].score, exact[0].score);
        let missing = VectorFilter::parse(b".price == 1")?;
        assert!(
            nv.vsearch(
                query,
                &VectorSearch {
                    filter: Some(&missing),
                    ..opt
                }
            )?
            .is_empty()
        );
    }
    Ok(())
}

#[test]
fn binary_graph_matches_the_exact_scan_across_word_boundaries() {
    for dim in [64, 65, 100, 128, 129] {
        let q = make_vec(0, dim);
        let (nv, _) =
            super::NativeVector::from_first(&q, dim, 8, 32, Quantization::Binary).unwrap();
        for i in 0..8 {
            nv.vadd(&[i as u8], &make_vec(i, dim), None).unwrap();
        }
        let opts = VectorSearch {
            count: 4,
            ef: 32,
            ..Default::default()
        };
        let scores = || {
            nv.vsearch(VectorQuery::Values(&q), &opts)
                .unwrap()
                .into_iter()
                .map(|h| h.score)
                .collect::<Vec<_>>()
        };
        let flat = scores();
        assert_eq!(flat.len(), opts.count);
        nv.vlinks(&[0]).unwrap().unwrap();
        assert_eq!(
            nv.phase.load(std::sync::atomic::Ordering::Acquire),
            super::LINKED
        );
        assert_eq!(scores(), flat);
    }
}

#[test]
fn binary_reranking_only_reads_the_cutoff_tie() {
    let mut scores = [(1., 5), (2., 4), (2., 3), (2., 2), (3., 1)];
    for count in [0, 1, 4, 5] {
        super::rank_boundary(&mut scores, count, |h| h.0, |_| panic!("no boundary tie"));
    }
    super::rank_boundary(
        &mut scores,
        2,
        |h| h.0,
        |h| {
            assert_eq!(h.0, 2.);
            h.1
        },
    );
    assert_eq!(scores, [(1., 5), (2., 2), (2., 3), (2., 4), (3., 1)]);
}

#[test]
fn migrating_q8_limits_graph_candidates_but_truth_and_filters_still_scan() {
    // Encoded cosine prefers a. Rounding makes b win by stored score.
    let q = [1.0, 0.48];
    let (nv, _) = super::NativeVector::from_first(&q, 2, 8, 32, Quantization::Q8).unwrap();
    nv.vadd(b"flat", &[-1.0, -1.0], None).unwrap();
    nv.vadd(b"a", &[1.0, 0.484], None).unwrap();
    nv.vadd(b"b", &[1.0, 0.485], Some(br#"{"tag":"hot"}"#))
        .unwrap();
    for i in 0..16u8 {
        nv.vadd(&[i], &[-1.0, f32::from(i) / 16.0], None).unwrap();
    }
    {
        let mut flat = nv.flat.write();
        while flat.ids.len() > 1 {
            let last = flat.ids.len() - 1;
            nv.link_row(&mut flat, last, true).unwrap();
        }
    }
    let search = |query, truth, filter| {
        nv.vsearch(
            query,
            &VectorSearch {
                count: 1,
                ef: 16,
                truth,
                filter,
                ..Default::default()
            },
        )
        .unwrap()
        .remove(0)
    };
    let values = VectorQuery::Values(&q);
    let nearest = search(values, false, None);
    assert_eq!(nearest.member, b"a");
    assert!(nearest.score < 0.9995);
    assert_eq!(search(values, true, None).member, b"b");
    let filter = VectorFilter::parse(br#".tag == "hot""#).unwrap();
    assert_eq!(search(values, false, Some(&filter)).member, b"b");
    assert_eq!(
        search(VectorQuery::Element(b"flat"), false, None).member,
        b"flat"
    );
}

#[test]
fn binary_boundary_ties_use_query_magnitude_without_changing_scores() {
    let q = [0.25, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
    let (nv, _) = super::NativeVector::from_first(&q, 8, 8, 32, Quantization::Binary).unwrap();
    for i in (0..8).rev() {
        let mut v = q;
        v[i] = -v[i];
        nv.vadd(&[i as u8], &v, None).unwrap();
    }
    for i in 0..16 {
        nv.vadd(&[i + 8], &[-1.0; 8], None).unwrap();
    }
    for phase in [super::FLAT, super::LINKING, super::LINKED] {
        if phase == super::LINKING {
            // Leave 7 and 6 flat. The reverse query must still pick them.
            let mut flat = nv.flat.write();
            while flat.ids.len() > 2 {
                let last = flat.ids.len() - 1;
                nv.link_row(&mut flat, last, true).unwrap();
            }
        } else if phase == super::LINKED {
            nv.vlinks(&[0]).unwrap().unwrap();
        }
        let search = VectorSearch {
            count: 2,
            ef: 16,
            ..Default::default()
        };
        let hits = nv.vsearch(VectorQuery::Values(&q), &search).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].member, [0]);
        assert_eq!(hits[1].member, [1]);
        assert!(hits.iter().all(|h| h.score == 0.875));
        let mut reversed = q;
        reversed.reverse();
        let hits = nv.vsearch(VectorQuery::Values(&reversed), &search).unwrap();
        assert_eq!(hits[0].member, [7]);
        assert_eq!(hits[1].member, [6]);
    }
}

#[test]
fn cold_links_keep_every_flat_member_and_release_flat_capacity() {
    for enc in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
        let (nv, _) = super::NativeVector::from_first(&make_vec(0, 33), 33, 8, 32, enc).unwrap();
        let count = super::flat_limit(enc, 33);
        for i in 0..count {
            nv.vadd(&i.to_le_bytes(), &make_vec(i, 33), None).unwrap();
        }
        assert!(nv.index.get().is_none());
        let capacity = nv.flat.read().allocated_bytes();
        let before = nv.meta_bytes.load(std::sync::atomic::Ordering::Relaxed);
        // The first vector is also the hidden start point. Depending on
        // insertion order a member can have only that (non-user) neighbor.
        // Check the entire directed graph, including reciprocal-edge races.
        let mut edges = 0;
        for i in 0..count {
            let member = i.to_le_bytes();
            let links = nv.vlinks(&member).unwrap().unwrap();
            if i == 0 {
                let left = nv.flat.read().ids.len();
                assert!(left >= count - nv.m - 1 && left < count);
                assert!(
                    nv.index
                        .get()
                        .unwrap()
                        .get_raw_bytes(nv.member_id(member.as_slice()).unwrap())
                        .is_some()
                );
                nv.vlinks(&member).unwrap().unwrap();
                assert_eq!(nv.flat.read().ids.len(), left);
            }
            let mut seen = std::collections::HashSet::new();
            for (neighbor, _) in &links[0] {
                assert!(nv.vismember(neighbor));
                assert_ne!(*neighbor, member);
                assert!(seen.insert(neighbor));
                edges += 1;
            }
        }
        assert!(edges > 0);
        assert_eq!(nv.flat.read().allocated_bytes(), 0);
        assert_eq!(
            nv.meta_bytes.load(std::sync::atomic::Ordering::Relaxed),
            before - capacity
        );
        for i in 0..count {
            let row = nv.vemb_raw(&i.to_le_bytes()).unwrap().unwrap();
            assert_eq!(
                row.data,
                enc.encode(&make_vec(i, 33)).unwrap().data.as_ref()
            );
        }
    }
}

#[cfg(feature = "persistence")]
#[test]
fn inserts_after_sparse_graph_restore_skip_holes_and_preserve_neighbor_order() {
    let enc = Quantization::Float;
    let a = make_vec(1, 129);
    let b = make_vec(2, 129);
    let index = super::VectorIndex::new(enc, 129, 8, 32, &a).unwrap();
    let raw = enc.encode(&a).unwrap().data;
    index.restore_graph_node_raw(0, None, &raw, &[97]).unwrap();
    index
        .restore_graph_node_raw(97, Some(11), &raw, &[0])
        .unwrap();
    index.finish_restore(98);
    let q = super::raw_to_encoded(enc, &enc.encode(&b).unwrap().data).unwrap();
    index.insert(12, &q).unwrap();
    let results = index.reader().unwrap().search_ann(&q, 8, 32, None).unwrap();
    assert_eq!(results.iter().map(|x| x.0).collect::<Vec<_>>(), [12, 11]);
    assert!(results[0].1.abs() < 1e-5);
    let filtered = index
        .reader()
        .unwrap()
        .search_ann(&q, 1, 32, Some(&|id| *id == 11))
        .unwrap();
    assert_eq!(filtered, [results[1]]);
}

#[cfg(feature = "persistence")]
#[test]
fn graph_search_visits_dense_and_sparse_slots_without_aliasing() {
    let index = super::VectorIndex::new(Quantization::Float, 2, 8, 32, &[1.0, 0.0]).unwrap();
    let raw = Quantization::Float.encode(&[1.0, 0.0]).unwrap().data;
    index
        .restore_graph_node_raw(0, None, &raw, &[1, 65537])
        .unwrap();
    index
        .restore_graph_node_raw(1, Some(11), &raw, &[65537, 0])
        .unwrap();
    index
        .restore_graph_node_raw(65537, Some(12), &raw, &[1, 0])
        .unwrap();
    index.finish_restore(65538);
    let query = super::raw_to_encoded(Quantization::Float, &raw).unwrap();
    let mut ids: Vec<_> = index
        .reader()
        .unwrap()
        .search_ann(&query, 2, 32, None)
        .unwrap()
        .into_iter()
        .map(|x| x.0)
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [11, 12]);
    assert_eq!(index.neighbor_ext_ids(11).unwrap(), [12]);
}

#[test]
fn queued_edges_keep_rows_visible_and_drain_before_reuse() {
    // Keep the mock host local to this worker. No sleeps or CPU affinity
    // assumptions, even when the test runner is single-threaded.
    for enc in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
        check_queued_edges(enc);
    }
}

fn check_queued_edges(enc: Quantization) {
    use crate::native::vector::Linkers;
    use std::sync::mpsc;
    std::thread::spawn(move || {
        let (tx, rx) = mpsc::sync_channel(2);
        Linkers::new(move || Ok(tx.clone())).install();
        let nv = super::NativeVector::new(17, 17, 8, 32, enc, &make_vec(0, 17), None).unwrap();
        let insert = |i: usize| {
            let key = i.to_le_bytes();
            assert!(nv.vadd(&key, &make_vec(i, 17), None).unwrap());
            assert!(nv.vemb_raw(&key).unwrap().is_some());
        };
        for i in 0..32 {
            insert(i);
        }
        let jobs: Vec<_> = rx.try_iter().collect();
        assert_eq!(jobs.len(), 2);
        assert_eq!(nv.len(), 32);
        let q = make_vec(9, 17);
        let hits = nv
            .vsearch(
                VectorQuery::Values(&q),
                &VectorSearch {
                    count: 32,
                    truth: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(hits.len(), 32);
        let (done, wait) = mpsc::channel();
        let other = nv.clone();
        let deleting = std::thread::spawn(move || {
            other.drain_links().unwrap();
            for i in 0usize..32 {
                assert!(other.vrem(&i.to_le_bytes()).unwrap());
            }
            done.send(()).unwrap();
        });
        assert!(wait.try_recv().is_err());
        for job in jobs.into_iter().rev() {
            job.run();
        }
        wait.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        deleting.join().unwrap();
        assert_eq!(nv.len(), 0);
        // A consumer between each pair of writes ends the single-writer
        // burst. Do not offload work only to block the next reader.
        for i in 0..20 {
            insert(i);
            assert!(rx.try_recv().is_err());
            nv.drain_links().unwrap();
        }
        drop(rx);
        for i in 20..40 {
            insert(i);
        }
        nv.drain_links().unwrap();
    })
    .join()
    .unwrap();
}

#[test]
fn first_links_publish_reciprocal_edges_and_leave_the_next_slot_free() {
    for enc in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
        let (nv, _) = super::NativeVector::from_first(&make_vec(0, 33), 33, 8, 32, enc).unwrap();
        for i in 0..10u8 {
            nv.vadd(&[i], &make_vec(i as usize, 33), None).unwrap();
        }
        // Make the flat positions differ from external IDs before linking.
        nv.vrem(&[2]).unwrap();
        let first = nv.vlinks(&[7]).unwrap().unwrap();
        let mut peers: Vec<_> = first[0].iter().map(|(name, _)| name[0]).collect();
        peers.sort_unstable();
        assert_eq!(peers, [0, 1, 3, 4, 5, 6, 8, 9]);
        assert!(nv.flat.read().ids.is_empty());
        for i in peers {
            let back = nv.vlinks(&[i]).unwrap().unwrap();
            assert!(back[0].iter().any(|(name, _)| name == &[7]));
        }
        nv.vadd(&[10], &make_vec(10, 33), None).unwrap();
        nv.vrem(&[7]).unwrap();
        for i in 0..=10u8 {
            let stored = nv.vemb_raw(&[i]).unwrap();
            if matches!(i, 2 | 7) {
                assert!(stored.is_none());
            } else {
                assert_eq!(
                    stored.unwrap().data,
                    enc.encode(&make_vec(i as usize, 33)).unwrap().data.as_ref()
                );
            }
        }
    }
}

#[test]
fn colliding_member_stripe_survives_growth_overwrite_and_delete() {
    let (nv, _) =
        super::NativeVector::from_first(&make_vec(0, 17), 17, 8, 32, Quantization::Q8).unwrap();
    let names: Vec<_> = (0u64..)
        .map(u64::to_le_bytes)
        .filter(|m| std::ptr::eq(nv.stripe(m), nv.stripe(b"")))
        .take(129)
        .collect();
    for (i, name) in names.iter().enumerate() {
        assert!(nv.vadd(name, &make_vec(i, 17), None).unwrap());
    }
    assert!(
        !nv.vadd(&names[0], &make_vec(250, 17), Some(b"changed"))
            .unwrap()
    );
    assert!(nv.vrem(&names[64]).unwrap());
    assert_eq!(nv.len(), 128);
    assert_eq!(nv.vrange(b"-", b"+", -1).unwrap().len(), 128);
    for count in [-8_i64, -1, 1, 8] {
        let sample = nv.vrandmember(count).unwrap();
        assert_eq!(sample.len(), count.unsigned_abs() as usize);
        assert!(sample.iter().all(|name| nv.vismember(name)));
    }
    assert!(nv.vrandmember(0).unwrap().is_empty());
    for (i, name) in names.iter().enumerate() {
        assert_eq!(nv.vismember(name), i != 64);
    }
    assert_eq!(nv.vgetattr(&names[0]).unwrap(), b"changed");
}

#[test]
fn queued_replacement_keeps_duplicate_rows_out_of_search() {
    use crate::native::vector::Linkers;
    use std::sync::mpsc;
    use std::time::Duration;

    let (tx, rx) = mpsc::sync_channel(2);
    let nv =
        super::NativeVector::new(17, 17, 8, 32, Quantization::Q8, &make_vec(0, 17), None).unwrap();
    let other = nv.clone();
    let writer = std::thread::spawn(move || {
        Linkers::new(move || Ok(tx.clone())).install();
        for i in 0usize..8 {
            assert!(
                other
                    .vadd(&i.to_le_bytes(), &make_vec(i, 17), None)
                    .unwrap()
            );
        }
        assert!(
            !other
                .vadd(&0usize.to_le_bytes(), &make_vec(20, 17), Some(b"new"))
                .unwrap()
        );
    });
    let timeout = Duration::from_secs(8);
    let job = rx.recv_timeout(timeout).unwrap();
    // The queued link holds the writer at the retirement barrier. A search
    // cannot enter while both physical rows are visible to the index.
    let blocked = nv.revisions.try_read().is_none();
    job.run();
    writer.join().unwrap();
    assert!(blocked);
    let hits = nv
        .vsearch(
            VectorQuery::Values(&make_vec(0, 17)),
            &VectorSearch {
                count: 9,
                truth: true,
                attributes: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(hits.len(), 8);
    let matches: Vec<_> = hits
        .iter()
        .filter(|hit| hit.member == 0usize.to_le_bytes())
        .collect();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].attr.as_deref(), Some(b"new".as_slice()));
}

#[test]
fn excess_readers_keep_rows_visible_and_delay_slot_reclamation() {
    let nv =
        super::NativeVector::new(17, 17, 8, 32, Quantization::Q8, &make_vec(0, 17), None).unwrap();
    for i in 0usize..8 {
        assert!(nv.vadd(&i.to_le_bytes(), &make_vec(i, 17), None).unwrap());
    }
    let graph = nv.graph().unwrap();
    let pins: Vec<_> = (0..320).map(|_| graph.reader().unwrap()).collect();
    let scan = || {
        nv.vsearch(
            VectorQuery::Values(&make_vec(0, 17)),
            &VectorSearch {
                count: 10,
                truth: true,
                ..Default::default()
            },
        )
        .unwrap()
        .len()
    };
    let key = 0usize.to_le_bytes();
    assert_eq!(scan(), 8);
    assert!(nv.vemb_raw(&key).unwrap().is_some());
    assert!(nv.vrem(&key).unwrap());
    assert!(!nv.vismember(&key));
    assert_eq!(scan(), 7);
    let spill = graph.reader().unwrap();
    drop(pins);
    let super::VectorIndex::Q8(index) = graph else {
        unreachable!()
    };
    assert_eq!(index.try_reclaim(), Some(0));
    assert_eq!(index.try_reclaim(), None);
    drop(spill);
    assert!(index.try_reclaim().is_some());
    assert_eq!(index.try_reclaim(), Some(1));
    assert_eq!(nv.len(), scan());
}

#[test]
fn binary_seed_is_charged_even_before_graph_materialization() {
    let seed = vec![1.0; 65_536];
    let nv = super::NativeVector::new(
        seed.len(),
        seed.len(),
        8,
        32,
        Quantization::Binary,
        &seed,
        None,
    )
    .unwrap();
    assert!(nv.memory_bytes() >= std::mem::size_of_val(seed.as_slice()));
}

#[cfg(feature = "persistence")]
#[test]
fn retired_slots_survive_bursts_larger_than_the_recycle_queue() {
    // Retain a live member across bursts so the container cannot reset.
    let nv = super::NativeVector::new(8, 8, 4, 8, Quantization::Q8, &make_vec(0, 8), None).unwrap();
    nv.vadd(b"anchor", &make_vec(0, 8), None).unwrap();
    const N: u32 = 1280;
    for round in 0..5 {
        for i in 0..N {
            nv.vadd(&i.to_le_bytes(), &make_vec(i as usize, 8), None)
                .unwrap();
        }
        if round < 4 {
            for i in 0..N {
                assert!(nv.vrem(&i.to_le_bytes()).unwrap());
            }
        }
    }
    let mut high = 0;
    let mut live = 0;
    nv.graph()
        .unwrap()
        .export_graph_nodes(|slot, id, _| {
            if id.is_some() {
                high = high.max(slot);
                live += 1;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(live, N + 1);
    // Each burst advances one epoch. The two preceding epochs are
    // quarantined, so the fourth and fifth bursts must reuse the first two.
    assert!(
        high <= N * 3 + 1,
        "retired slots leaked, highest slot {high}"
    );
}

#[test]
fn vectors_without_attributes_keep_the_attribute_table_lazy() {
    let v = [1.0, -2.0, 3.0, -4.0];
    let (nv, _) = super::NativeVector::from_first(&v, 4, 4, 8, Quantization::Q8).unwrap();
    nv.vadd(b"m", &v, None).unwrap();
    assert!(nv.vlinks(b"m").unwrap().unwrap()[0].is_empty());
    assert!(nv.index.get().is_none());
    assert_eq!(nv.info().attrs, 0);
    assert_eq!(nv.vgetattr(b"m"), None);
    assert!(nv.vsetattr(b"m", b"").unwrap());
    assert!(nv.vrem(b"m").unwrap());
    assert!(std::sync::LazyLock::get(&nv.attrs).is_none());

    nv.vadd(b"m", &v, Some(b"tag")).unwrap();
    assert_eq!(nv.info().attrs, 1);
    assert_eq!(nv.vgetattr(b"m").unwrap(), b"tag");
    let before = nv.memory_bytes();
    nv.vsetattr(b"m", b"x").unwrap();
    assert_eq!(nv.info().attrs, 1);
    assert_eq!(nv.memory_bytes(), before - 2);
    assert!(nv.vsetattr(b"m", b"").unwrap());
    assert_eq!(nv.info().attrs, 0);
}

#[test]
fn equal_vector_overwrites_keep_the_slot_but_not_stale_attributes_or_scale() {
    for enc in [Quantization::Q8, Quantization::Binary, Quantization::Float] {
        let v = [1.0, -2.0, 3.0, -4.0];
        let nv = super::NativeVector::new(4, 4, 4, 8, enc, &v, None).unwrap();
        assert!(nv.vadd(b"m", &v, Some(b"initial")).unwrap());
        let first = nv.member_id(b"m").unwrap();
        for attr in [None, Some(b"new".as_slice()), Some(b"".as_slice())] {
            assert!(!nv.vadd(b"m", &v, attr).unwrap());
            assert_eq!(nv.member_id(b"m"), Some(first));
            assert_eq!(
                nv.vgetattr(b"m"),
                match attr {
                    None => Some(b"initial".to_vec()),
                    Some([]) => None,
                    Some(a) => Some(a.to_vec()),
                }
            );
        }
        if enc == Quantization::Q8 {
            let mut same_bytes = enc.encode(&v).unwrap();
            same_bytes.range = same_bytes.range.next_up();
            assert!(!nv.add_encoded(b"m", same_bytes, None).unwrap());
            assert_ne!(nv.member_id(b"m"), Some(first));
        }
        let previous = nv.member_id(b"m");
        assert!(!nv.vadd(b"m", &v.map(|x| x * 2.0), None).unwrap());
        assert_ne!(nv.member_id(b"m"), previous);
        assert_eq!(nv.len(), 1);
    }
}

#[test]
fn vector_transaction_checks_id_capacity_before_committing_any_edits() -> std::io::Result<()> {
    use crate::native::{VectorSnapshotConfig, VectorSnapshotNode, encode_vector_snapshot};
    let store = ByteStore::new(1);
    let key = b"vx";
    let image = encode_vector_snapshot(
        VectorSnapshotConfig {
            encoding: Quantization::Float,
            dimensions: 2,
            input_dimensions: 0,
            m: 4,
            projection: None,
        },
        &[VectorSnapshotNode {
            id: u64::MAX - 2,
            member: b"a",
            attributes: None,
            vector: &[1f32, 0.].map(f32::to_le_bytes).concat(),
            norm: 1.,
            range: 0.,
        }],
    )?;
    store.insert(key, &image);
    let db = Native::new(&store);
    assert_eq!(db.vcard(key)?, 1);
    let opts = VectorAdd {
        quantization: Quantization::Float,
        m: 4,
        ..Default::default()
    };
    // A failed admission must leave the last ID available for the next batch.
    let rejected = store.vec_vadd_with_wal(
        key,
        b"b",
        &[0., 1.],
        opts,
        |_, _| Err(std::io::Error::other("admission rejected")),
        |_| panic!("rejected write reached apply"),
    );
    assert_eq!(rejected.unwrap_err().to_string(), "admission rejected");
    let batch = |replace: bool| {
        store.transaction_scope_after(
            |read| {
                let mut sets = crate::byte_memory::ScopedSets::new(|_| {});
                assert!(sets.bind(key, read.scope_entry(key), 0, 1));
                let backend = sets.backend().unwrap().vector_backend().unwrap();
                assert_eq!(backend.vec_vadd(key, b"b", &[0., 1.], opts)?, Some(true));
                let last = if replace { [1., 1.] } else { [0., 1.] };
                assert_eq!(backend.vec_vadd(key, b"b", &last, opts)?, Some(false));
                let mut edits = Vec::new();
                sets.finish(|_, edit| edits.push((key.to_vec(), edit)))?;
                Ok((edits, ()))
            },
            |_, _| {
                assert!(!replace, "exhausted delta reached WAL");
                Ok(())
            },
            || {},
        )
    };
    assert_eq!(
        batch(true).unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    assert_eq!(db.vcard(key)?, 1);
    batch(false)?;
    assert_eq!(db.vcard(key)?, 2);
    assert!(!db.vadd_with(key, b"b", &[0., 1.], opts)?);
    assert!(db.vadd_with(key, b"c", &[1., 1.], opts).is_err());
    Ok(())
}

#[test]
fn detached_vector_delta_requires_a_live_predecessor() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    let key = b"vk";
    Native::new(&store).vadd(key, b"a", &[1., 0.])?;
    let edits = store.transaction_scope(|read| {
        let mut sets = crate::byte_memory::ScopedSets::new(|_| {});
        assert!(sets.bind(key, read.scope_entry(key), 0, 1));
        let backend = sets.backend().unwrap().vector_backend().unwrap();
        assert_eq!(
            backend.vec_vadd(key, b"b", &[0., 1.], VectorAdd::default())?,
            Some(true)
        );
        let mut edits = Vec::new();
        sets.finish(|_, edit| edits.push((key.to_vec(), edit)))?;
        // No indexes into the drained operations survive finish.
        assert_eq!(backend.vec_vemb(key, b"b")?, Some(None));
        Ok((vec![], edits))
    })?;
    assert!(store.delete(key)?);
    let error = store.transaction_scope(|_| Ok((edits, ()))).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(Native::new(&store).vcard(key)?, 0);
    Ok(())
}

#[test]
fn replacement_sampling_uses_the_same_ranks_as_the_pinned_member_list() -> std::io::Result<()> {
    let (nv, _) = super::NativeVector::from_first(&[1., 0.], 2, 4, 8, Quantization::Q8)?;
    for i in 0..512_u16 {
        nv.vadd(&i.to_le_bytes(), &[1., 0.], None)?;
    }
    {
        let guards = nv.read_directories();
        let names = super::member_names(&guards, nv.len());
        for (mut rank, &name) in names.iter().enumerate() {
            let selected = guards
                .iter()
                .find_map(|ids| super::take_rank(ids, &mut rank));
            assert_eq!(selected, Some(name));
        }
    }
    assert!(nv.vrandmember(i64::MIN).is_err());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for i in 512..640_u16 {
                let member = i.to_le_bytes();
                nv.vadd(&member, &[1., 0.], None).unwrap();
                assert!(nv.vrem(&member).unwrap());
            }
        });
        for _ in 0..128 {
            let names = nv.vrandmember(-8).unwrap();
            assert_eq!(names.len(), 8);
            for name in names {
                assert!(u16::from_le_bytes(name.try_into().unwrap()) < 640);
            }
        }
    });
    Ok(())
}

#[test]
fn random_member_charges_actual_slots_before_drawing() {
    let count = (crate::native::vector::MAX_SET_BYTES / size_of::<Vec<u8>>() + 1) as i64;
    let too_many = super::sample_by(1, -count, |_, _| panic!("over budget before sampling"));
    assert_eq!(
        too_many.unwrap_err().to_string(),
        "ERR reply exceeds service limit"
    );
    assert_eq!(super::sample_by(1, count, |_, _| Ok(b"x")).unwrap(), [b"x"]);
    assert!(
        super::sample_by(0, -count, |_, _| unreachable!())
            .unwrap()
            .is_empty()
    );
}

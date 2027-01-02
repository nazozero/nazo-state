use super::*;
use crate::ByteStore;

#[test]
fn vector_sets_reject_retired_search_graph_formats() -> io::Result<()> {
    let store = ByteStore::new(2);
    Native::new(&store).vadd(b"key", b"member", &[1., 0.])?;
    let mut image = store.get_owned(b"key").unwrap();
    View::open(&image)?;
    for format in [0x80, 0x81, 0x82, 0x83] {
        image[15] = format;
        assert!(View::open(&image).is_err());
    }
    Ok(())
}

#[test]
fn logical_images_remain_searchable_after_byte_edits() -> io::Result<()> {
    let store = ByteStore::new(2);
    let native = Native::new(&store);
    let bytes = Native::new(crate::native::bytes_only::BytesOnly {
        raw: &store,
        fail: false.into(),
    });
    for (i, quantization) in [Quantization::Q8, Quantization::Float, Quantization::Binary]
        .into_iter()
        .enumerate()
    {
        let key = [i as u8];
        let opt = VectorAdd {
            quantization,
            ef: 73,
            ..Default::default()
        };
        for (name, v) in [(b"z", [-1., -1.]), (b"a", [1., 1.]), (b"f", [1., -1.])] {
            assert!(native.vadd_with(&key, name, &v, opt)?);
        }
        let original = store.get_owned(&key).unwrap();
        let view = View::open(&original)?;
        let id = view.node_id(view.find(b"z")?.unwrap().0)?;
        assert!(bytes.vsetattr(&key, b"z", br#"{"price":1}"#)?);
        let filter = VectorFilter::parse(b".price == 1")?;
        let hits = bytes
            .vsearch(
                &key,
                VectorQuery::Values(&[1., 1.]),
                &VectorSearch {
                    count: 1,
                    filter: Some(&filter),
                    ..Default::default()
                },
            )?
            .unwrap();
        assert_eq!(hits[0].member, b"z");
        assert!(bytes.vadd_with(&key, b"d", &[-1., 1.], opt)?);
        assert!(!bytes.vadd_with(&key, b"f", &[1., 2.], opt)?);
        assert!(bytes.vrem(&key, b"a")?);
        let edited = store.get_owned(&key).unwrap();
        let current = View::open(&edited)?;
        assert_eq!(current.ef, 73);
        assert_eq!(current.config.serial, view.config.serial + 4);
        assert_eq!(current.config.attrs, 1);
        assert_eq!(current.node_id(current.find(b"z")?.unwrap().0)?, id);
        assert_eq!(current.count, 3);
        for (i, member) in [b"d", b"f", b"z"].into_iter().enumerate() {
            assert_eq!(current.row(i)?.member, member);
        }
        assert!(!bytes.vlinks(&key, b"d")?.unwrap()[0].is_empty());
        assert_eq!(bytes.vsim(&key, &[1., 1.], 10)?.len(), 3);
        assert_eq!(native.vsim(&key, &[1., 1.], 10)?.len(), 3);
        assert!(!native.vlinks(&key, b"d")?.unwrap()[0].is_empty());
    }
    Ok(())
}

#[test]
fn vector_options_and_embedding_identity_match_on_bytes_and_resident_rows() -> io::Result<()> {
    fn check(db: Native<impl NativeBackend>, store: &ByteStore) -> io::Result<()> {
        for (m, ef, error) in [
            (3, 0, "ERR invalid M"),
            (4097, 1, "ERR invalid M"),
            (4, 0, "ERR invalid EF"),
            (4096, 1_000_001, "ERR invalid EF"),
        ] {
            let opt = VectorAdd {
                m,
                ef,
                ..Default::default()
            };
            assert_eq!(
                db.vadd_with(b"k", b"m", &[1., 2.], opt)
                    .unwrap_err()
                    .to_string(),
                error
            );
        }
        assert_eq!(db.vcard(b"k")?, 0);
        let name = b"m\0\xff";
        let opt = VectorAdd {
            quantization: Quantization::Binary,
            m: 4,
            ef: 1,
            ..Default::default()
        };
        let id = || -> io::Result<u64> {
            let image = store.get_owned(b"k").unwrap();
            let view = View::open(&image)?;
            view.node_id(view.find(name)?.unwrap().0)
        };
        assert!(db.vemb_raw(b"k", name)?.is_none());
        for member in [name.as_slice(), b"z", b"a"] {
            db.vadd_with(b"k", member, &[1., -1.], opt)?;
        }
        let first = id()?;
        db.vadd_with(
            b"k",
            name,
            &[1., -1.],
            VectorAdd {
                attr: Some(b"tag"),
                ..opt
            },
        )?;
        assert_eq!(id()?, first);
        db.vadd_with(b"k", name, &[2., -2.], opt)?;
        assert_ne!(id()?, first);
        assert_eq!(db.vgetattr(b"k", name)?.unwrap(), b"tag");
        assert_eq!(db.vemb(b"k", name)?.unwrap(), [1., -1.]);
        db.vadd_with(
            b"k",
            name,
            &[2., -2.],
            VectorAdd {
                attr: Some(b""),
                ..opt
            },
        )?;
        assert_eq!(db.vinfo(b"k")?.unwrap().attrs, 0);
        assert_eq!(db.vgetattr(b"k", name)?, None);
        assert!(db.vemb(b"k", b"missing")?.is_none());
        for member in [b"a", b"z"] {
            db.vadd_with(b"k", member, &[-2., 2.], opt)?;
            assert!(db.vrem(b"k", member)?);
        }
        assert_eq!(db.vrange(b"k", b"-", b"+", -1)?, [name]);
        Ok(())
    }
    let store = ByteStore::new(1);
    check(Native::new(&store), &store)?;
    let store = ByteStore::new(1);
    check(
        Native::new(crate::native::bytes_only::BytesOnly {
            raw: &store,
            fail: false.into(),
        }),
        &store,
    )
}

#[test]
fn quantized_embeddings_attributes_and_updates() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    assert!(db.vsim(b"k", &[1.0], 1)?.is_empty());
    for (i, encoding) in [Quantization::Float, Quantization::Q8, Quantization::Binary]
        .into_iter()
        .enumerate()
    {
        let key = [i as u8];
        let opt = VectorAdd {
            quantization: encoding,
            attr: Some(br#"{"price":10}"#),
            ..Default::default()
        };
        assert!(db.vadd_with(&key, b"a", &[3.0, -4.0], opt)?);
        assert!(db.vadd_with(&key, b"b", &[-3.0, 4.0], VectorAdd { attr: None, ..opt })?);
        assert_eq!(db.key_type(&key)?, "vectorset");
        assert!(db.get(&key).is_err());
        let raw = db.vemb_raw(&key, b"a")?.unwrap();
        assert_eq!(raw.norm, 5.0);
        assert_eq!(raw.data.len(), encoding.bytes(2));
        let coordinates = db.vemb(&key, b"a")?.unwrap();
        if encoding == Quantization::Binary {
            assert_eq!(coordinates, [1.0, -1.0]);
        } else {
            assert!((coordinates[0] - 3.0).abs() < 0.03);
        }
        let filter = VectorFilter::parse(br#".price in [10, 20] and .price ** 2 == 100"#)?;
        let hits = db
            .vsearch(
                &key,
                VectorQuery::Element(b"a"),
                &VectorSearch {
                    filter: Some(&filter),
                    attributes: true,
                    ..Default::default()
                },
            )?
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].member, b"a");
        assert!(hits[0].score > 0.99);
        assert_eq!(hits[0].attr.as_deref(), opt.attr);
        assert!(db.vadd_with(&key, b"a", &[f32::NAN, 1.0], opt).is_err());
        assert!(db.vadd_with(&key, b"a", &[0.0], opt).is_err());
        assert!(db.vsetattr(&key, b"a", b"")?);
        assert_eq!(db.vgetattr(&key, b"a")?, None);
        assert!(db.vsim(&key, &[1.0, 1.0], 0).is_err());
        assert!(!db.vrem(&key, b"missing")?);
        assert!(db.vrem(&key, b"a")?);
        assert!(db.vrem(&key, b"b")?);
        assert_eq!(db.key_type(&key)?, "none");
    }
    Ok(())
}

#[test]
fn graph_survives_deletion_replacement_and_projection() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    let opt = VectorAdd {
        m: 4,
        ef: 8,
        reduce: Some(3),
        ..Default::default()
    };
    for i in 0..128u8 {
        db.vadd_with(b"k", &[i], &[f32::from(i), 1.0, -1.0, 3.0], opt)?;
    }
    for i in (0..128u8).step_by(3) {
        assert!(db.vrem(b"k", &[i])?);
    }
    for i in (1..128u8).step_by(3) {
        assert!(!db.vadd_with(b"k", &[i], &[-1.0, f32::from(i), 2.0, -4.0], opt)?);
    }
    let query = [0.2, 0.5, -1.0, 3.0];
    let search = |truth| {
        db.vsearch(
            b"k",
            VectorQuery::Values(&query),
            &VectorSearch {
                truth,
                count: 1000,
                ..Default::default()
            },
        )
    };
    let approximate = search(false)?.unwrap();
    let exact = search(true)?.unwrap();
    assert_eq!(approximate.len(), 85);
    assert!(
        approximate
            .iter()
            .zip(exact)
            .all(|(a, b)| a.member == b.member && a.score == b.score)
    );
    assert_eq!(db.vinfo(b"k")?.unwrap().input, 4);
    for hit in approximate {
        for layer in db.vlinks(b"k", &hit.member)?.unwrap() {
            for (neighbor, _) in layer {
                assert_ne!(neighbor, hit.member);
                assert!(db.vismember(b"k", &neighbor)?);
            }
        }
    }
    Ok(())
}

#[test]
fn database_and_byte_vectors_agree_on_projection_and_cutoff() -> io::Result<()> {
    fn check<B: NativeBackend>(db: Native<B>) -> io::Result<()> {
        let opt = VectorAdd {
            quantization: Quantization::Float,
            reduce: Some(2),
            ..Default::default()
        };
        let key = b"\xffv";
        db.vadd_with(key, b"a", &[1., 0.], opt)?;
        assert_eq!(db.vemb(key, b"a")?.unwrap(), [1., 0.]);
        db.vadd_with(
            key,
            b"b",
            &[0., 1.],
            VectorAdd {
                reduce: None,
                ..opt
            },
        )?;
        let info = db.vinfo(key)?.unwrap();
        assert_eq!((info.dim, info.input, info.level), (2, 2, 1));
        let opt = VectorAdd {
            quantization: Quantization::Binary,
            ..Default::default()
        };
        for (name, values) in [(b"a", [-1., 1.]), (b"z", [1., -1.])] {
            db.vadd_with(b"bin", name, &values, opt)?;
        }
        let hits = db
            .vsearch(
                b"bin",
                VectorQuery::Values(&[10., 1.]),
                &VectorSearch {
                    count: 1,
                    truth: true,
                    ..Default::default()
                },
            )?
            .unwrap();
        assert_eq!(hits[0].member, b"z");
        db.vadd(b"q", b"a", &[1., 3., 4.])?;
        let hits = db
            .vsearch(
                b"q",
                VectorQuery::Element(b"a"),
                &VectorSearch {
                    epsilon: 0.00045,
                    truth: true,
                    ..Default::default()
                },
            )?
            .unwrap();
        // Q8 preserves the original quantized score, which lies below this cutoff.
        assert!(hits.is_empty());
        Ok(())
    }
    let store = ByteStore::new(2);
    check(crate::Keyspace::select(&store, 0))?;
    check(crate::Keyspace::select(&store, 7))?;
    check(Native::new(crate::native::bytes_only::BytesOnly {
        raw: &ByteStore::new(2),
        fail: false.into(),
    }))
}

#[test]
fn epsilon_uses_half_distance_before_score_rounding() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let bytes = Native::new(crate::native::bytes_only::BytesOnly {
        raw: &store,
        fail: false.into(),
    });
    let add = VectorAdd {
        quantization: Quantization::Binary,
        ..Default::default()
    };
    db.vadd_with(b"k", b"target", &[-1., 1., 1.], add)?;
    db.vadd_with(b"k", b"far", &[-1., -1., 1.], add)?;
    let query = VectorQuery::Values(&[1., 1., 1.]);
    // Redis compares two floats, then produces a double from the stored distance.
    let cutoff = 1.0_f32 / 3.0;
    let check =
        |search: &dyn Fn(&VectorSearch<'_>) -> io::Result<Vec<VectorHit>>| -> io::Result<()> {
            for (epsilon, accepted) in [
                (f64::from(cutoff.next_down()), false),
                (1.0 / 3.0, true),
                (f64::from(cutoff), true),
                (f64::from(cutoff.next_up()), true),
            ] {
                let hits = search(&VectorSearch {
                    count: 1,
                    epsilon,
                    ..Default::default()
                })?;
                assert_eq!(hits.len(), usize::from(accepted), "epsilon {epsilon}");
                if accepted {
                    assert_eq!(hits[0].member, b"target");
                    assert_eq!(hits[0].score, 1.0 - f64::from(cutoff));
                }
            }
            Ok(())
        };
    check(&|opt| Ok(bytes.vsearch(b"k", query, opt)?.unwrap()))?;
    check(&|opt| Ok(db.vsearch(b"k", query, opt)?.unwrap()))?;
    let links = db.vlinks(b"k", b"target")?.unwrap();
    let link_score = f64::from((1.0 - f64::from(cutoff)) as f32);
    assert_eq!(links[0], [(b"far".to_vec(), link_score)]);
    check(&|opt| Ok(db.vsearch(b"k", query, opt)?.unwrap()))?;
    check(&|opt| {
        Ok(db
            .vsearch(
                b"k",
                query,
                &VectorSearch {
                    truth: true,
                    ..*opt
                },
            )?
            .unwrap())
    })?;
    store.transaction_scope(|read| {
        let mut sets = crate::byte_memory::ScopedSets::new(|_| {});
        assert!(sets.bind(b"k", read.scope_entry(b"k"), 0, 1));
        let vectors = sets.backend().unwrap().vector_backend().unwrap();
        assert!(
            !vectors
                .vec_vadd(b"k", b"target", &[-1., 1., 1.], add)?
                .unwrap()
        );
        check(&|opt| Ok(vectors.vec_vsearch(b"k", query, opt)?.unwrap().unwrap()))?;
        Ok((Vec::new(), ()))
    })
}

#[test]
fn transaction_uses_the_stored_query_and_ranks_across_staged_rows() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    db.vadd(b"q", b"x", &[1., 3., 4.])?;
    let opts = VectorSearch {
        count: 1,
        truth: true,
        ..Default::default()
    };
    let q = VectorQuery::Element(b"x");
    let before = db.vsearch(b"q", q, &opts)?.unwrap()[0].score;
    let add = VectorAdd {
        quantization: Quantization::Binary,
        ..Default::default()
    };
    db.vadd_with(b"bin", b"a", &[-1., 1.], add)?;
    // A second expansion of COUNT 1 + 8 would admit the tenth tied row.
    for member in b'a'..=b'i' {
        db.vadd_with(b"ties", &[member], &[-1., 1.], add)?;
    }
    db.vadd_with(b"ties", b"z", &[1., -1.], add)?;
    db.vadd_with(b"ties", b"last", &[-1., -1.], add)?;
    let values = VectorQuery::Values(&[10., 1.]);
    let direct = db.vsearch(b"ties", values, &opts)?.unwrap();
    store.transaction_scope(|read| {
        let mut sets = crate::byte_memory::ScopedSets::new(|_| {});
        assert!(sets.bind(b"q", read.scope_entry(b"q"), 0, 1));
        assert!(sets.bind(b"bin", read.scope_entry(b"bin"), 0, 1));
        assert!(sets.bind(b"ties", read.scope_entry(b"ties"), 0, 1));
        let vectors = sets.backend().unwrap().vector_backend().unwrap();
        let winner = || -> io::Result<Vec<u8>> {
            let hits = vectors
                .vec_vsearch(b"ties", values, &opts)?
                .unwrap()
                .unwrap();
            Ok(hits.into_iter().next().unwrap().member)
        };
        vectors.vec_vsetattr(b"ties", b"a", b"{}")?.unwrap();
        assert_eq!(winner()?, direct[0].member);
        assert!(
            vectors
                .vec_vadd(b"ties", b"tail", &[-1., -1.], add)?
                .unwrap()
        );
        assert_eq!(winner()?, direct[0].member);
        assert!(vectors.vec_vrem(b"ties", b"last")?.unwrap());
        assert_eq!(winner()?, direct[0].member);
        // A hidden base row must still be filled from the next candidate.
        assert!(vectors.vec_vrem(b"ties", b"a")?.unwrap());
        assert_eq!(winner()?, b"z");
        assert!(!vectors.vec_vadd(b"ties", b"z", &[-1., -1.], add)?.unwrap());
        assert_ne!(winner()?, b"z");
        vectors.vec_vsetattr(b"q", b"x", b"{}")?.unwrap();
        let hits = vectors.vec_vsearch(b"q", q, &opts)?.unwrap().unwrap();
        assert_eq!(hits[0].score, before);
        assert!(vectors.vec_vadd(b"bin", b"z", &[1., -1.], add)?.unwrap());
        let narrow = VectorSearch { ef: 1, ..opts };
        let hits = vectors
            .vec_vsearch(b"bin", values, &narrow)?
            .unwrap()
            .unwrap();
        assert_eq!(hits[0].member, b"a");
        let hits = vectors
            .vec_vsearch(b"bin", VectorQuery::Values(&[10., 1.]), &opts)?
            .unwrap()
            .unwrap();
        assert_eq!(hits[0].member, b"z");
        assert_eq!(vectors.vec_vemb(b"bin", b"z")?.unwrap().unwrap(), [1., -1.]);
        let hits = vectors
            .vec_vsearch(b"bin", VectorQuery::Element(b"z"), &opts)?
            .unwrap()
            .unwrap();
        assert_eq!(hits[0].member, b"z");
        Ok((Vec::new(), ()))
    })
}

#[test]
fn staged_bin_window_keeps_base_then_member_order_before_reranking() -> io::Result<()> {
    let store = ByteStore::new(1);
    let add = VectorAdd {
        quantization: Quantization::Binary,
        ..Default::default()
    };
    Native::new(&store).vadd_with(b"k", b"base", &[-1., 1.], add)?;
    store.transaction_scope(|read| {
        let mut sets = crate::byte_memory::ScopedSets::new(|_| {});
        assert!(sets.bind(b"k", read.scope_entry(b"k"), 0, 1));
        let vectors = sets.backend().unwrap().vector_backend().unwrap();
        for m in (b'a'..=b'i').rev() {
            vectors.vec_vadd(
                b"k",
                &[m],
                &[-1., 1.],
                VectorAdd {
                    attr: Some(&[m]),
                    ..add
                },
            )?;
        }
        vectors.vec_vadd(
            b"k",
            b"z",
            &[1., -1.],
            VectorAdd {
                attr: Some(b"last"),
                ..add
            },
        )?;
        let winner = || -> io::Result<_> {
            let opt = VectorSearch {
                count: 1,
                attributes: true,
                ..Default::default()
            };
            let query = VectorQuery::Values(&[10., 1.]);
            let hits = vectors.vec_vsearch(b"k", query, &opt)?.unwrap().unwrap();
            assert_eq!(hits.len(), 1);
            Ok(hits.into_iter().next().unwrap())
        };
        assert_eq!(winner()?.member, b"base");
        vectors.vec_vrem(b"k", b"base")?;
        assert_eq!(winner()?.attr.unwrap(), b"a");
        vectors.vec_vrem(b"k", b"b")?;
        assert_eq!(winner()?.attr.unwrap(), b"last");
        assert!(vectors.vec_vrandmember(b"k", 0)?.unwrap().is_empty());
        assert!(vectors.vec_vrandmember(b"k", i64::MIN).is_err());
        Ok((Vec::new(), ()))
    })
}

#[test]
fn logical_q8_selection_and_ranges_match_resident_sets() -> io::Result<()> {
    let store = ByteStore::new(2);
    let native = Native::new(&store);
    let bytes = Native::new(crate::native::bytes_only::BytesOnly {
        raw: &store,
        fail: false.into(),
    });
    let filter = VectorFilter::parse(b".price == 1")?;
    for dim in [2, 128] {
        let key = [dim as u8];
        let mut q = vec![0.; dim];
        q[..2].copy_from_slice(&[1., 0.48]);
        for (name, y) in [(b"b", 0.485), (b"a", 0.484), (b"c", -1.)] {
            let mut row = q.clone();
            row[1] = y;
            native.vadd_with(
                &key,
                name,
                &row,
                VectorAdd {
                    quantization: Quantization::Q8,
                    attr: Some(br#"{"price":1}"#),
                    ..Default::default()
                },
            )?;
        }
        for (count, truth, epsilon, filter) in [
            (1, false, 2., None),
            (2, false, 2., None),
            (3, false, 2., None),
            (1, true, 2., None),
            (1, false, 0.0005, None),
            (1, false, 2., Some(&filter)),
        ] {
            let opt = VectorSearch {
                count,
                truth,
                epsilon,
                filter,
                ..Default::default()
            };
            let live = native
                .vsearch(&key, VectorQuery::Values(&q), &opt)?
                .unwrap();
            let flat = bytes.vsearch(&key, VectorQuery::Values(&q), &opt)?.unwrap();
            assert_eq!(live.len(), flat.len());
            for (a, b) in live.iter().zip(flat) {
                assert_eq!(a.member, b.member);
                assert_eq!(a.score, b.score);
            }
        }
        for start in [b"-".as_slice(), b"[b", b"(b", b"[ba", b"(z"] {
            for end in [b"+".as_slice(), b"[c", b"(c"] {
                for count in [1, -1] {
                    assert_eq!(
                        native.vrange(&key, start, end, count)?,
                        bytes.vrange(&key, start, end, count)?
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn logical_serial_wraps_independently_of_member_ids() -> io::Result<()> {
    let image = encode_vector_snapshot(
        VectorSnapshotConfig {
            encoding: Quantization::Q8,
            dimensions: 2,
            input_dimensions: 0,
            m: 4,
            projection: None,
        },
        &[VectorSnapshotNode {
            id: u64::MAX - 1,
            member: b"a",
            attributes: None,
            vector: &[127, 0],
            norm: 1.,
            range: 1.,
        }],
    )?;
    let store = ByteStore::new(2);
    let native = Native::new(&store);
    let bytes = Native::new(crate::native::bytes_only::BytesOnly {
        raw: &store,
        fail: false.into(),
    });
    store.insert(b"x", &image);
    store.insert(b"y", &image);
    for attr in [br#"{"a":1}"#, br#"{"a":2}"#] {
        assert!(bytes.vsetattr(b"x", b"a", attr)?);
        assert!(native.vsetattr(b"y", b"a", attr)?);
        assert_eq!(
            bytes.vinfo(b"x")?.unwrap().serial,
            native.vinfo(b"y")?.unwrap().serial
        );
    }
    assert_eq!(bytes.vinfo(b"x")?.unwrap().serial, 0);
    Ok(())
}

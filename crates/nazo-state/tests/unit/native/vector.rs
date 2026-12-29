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
        let id = view.node_id(view.find(b"z")?.unwrap())?;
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
        assert_eq!(current.node_id(current.find(b"z")?.unwrap())?, id);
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

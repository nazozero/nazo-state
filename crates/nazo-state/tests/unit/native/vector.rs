use super::*;
use crate::ByteStore;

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
                assert!(db.visim_neighbor(b"k", &neighbor, &hit.member)?);
            }
        }
    }
    Ok(())
}
impl<B: NativeBackend> Native<B> {
    fn visim_neighbor(&self, key: &[u8], neighbor: &[u8], member: &[u8]) -> io::Result<bool> {
        Ok(self
            .vlinks(key, neighbor)?
            .unwrap()
            .iter()
            .flatten()
            .any(|(n, _)| n == member))
    }
}

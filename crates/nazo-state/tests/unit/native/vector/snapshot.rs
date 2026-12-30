use super::*;
use crate::{
    ByteStore,
    native::{Native, VectorAdd},
};

#[test]
fn snapshot_info_matches_vinfo_while_config_preserves_input_sentinel() -> io::Result<()> {
    let matrix: Vec<_> = [1.0_f32, 0.0, 0.0, 1.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let bytes = Native::new(crate::native::bytes_only::BytesOnly {
        raw: &store,
        fail: false.into(),
    });
    for input in [0, 3, 2] {
        let image = encode_vector_snapshot(
            VectorSnapshotConfig {
                encoding: Quantization::Q8,
                dimensions: 2,
                input_dimensions: input,
                m: 4,
                projection: (input == 2).then_some(matrix.as_slice()),
            },
            &[VectorSnapshotNode {
                id: 7,
                member: b"a",
                attributes: Some(b"{}"),
                vector: &[127, 0],
                norm: 1.0,
                range: 1.0,
            }],
        )?;
        let snapshot = VectorSnapshot::open(&image)?;
        assert_eq!(snapshot.config().input_dimensions, input);
        store.insert(b"k", &image);
        let logical = bytes.vinfo(b"k")?.unwrap();
        assert_eq!(logical.uid, snapshot.info().uid);
        // Promoting a copied image creates a distinct resident generation.
        for info in [snapshot.info(), logical, db.vinfo(b"k")?.unwrap()] {
            assert_eq!((info.dim, info.input, info.level), (2, input.max(2), 1));
            assert_eq!((info.m, info.count, info.attrs, info.serial), (4, 1, 1, 7));
        }
    }
    Ok(())
}

#[test]
fn snapshot_validation_preserves_explicit_square_projections_and_unique_ids() -> io::Result<()> {
    let mut config = VectorSnapshotConfig {
        encoding: Quantization::Q8,
        dimensions: 2,
        input_dimensions: 2,
        m: 4,
        projection: None,
    };
    let matrix = config.implicit_projection().flatten().collect::<Vec<_>>();
    config.projection = Some(&matrix);
    let node = |id, member: &'static [u8], attributes| VectorSnapshotNode {
        id,
        member,
        attributes,
        vector: &[127, 0],
        norm: 1.,
        range: 1.,
    };
    let mut nodes = [node(3, b"z", None), node(u64::MAX - 1, b"a", Some(b""))];
    for _ in 0..2 {
        let image = encode_vector_snapshot(config, &nodes)?;
        let snapshot = VectorSnapshot::open(&image)?;
        for end in 0..image.len() {
            assert!(
                VectorSnapshot::open(&image[..end])
                    .and_then(|view| view.node(1))
                    .is_err()
            );
        }
        assert_eq!(snapshot.config().projection, Some(matrix.as_slice()));
        assert_eq!(
            (snapshot.info().serial, snapshot.info().attrs),
            (u64::MAX - 1, 1)
        );
        assert_eq!(snapshot.node(0)?.attributes, Some(b"".as_slice()));
        assert_eq!(snapshot.node(1)?.member, b"z");
        nodes.reverse();
    }
    assert!(encode_vector_snapshot(config, &[]).is_err());
    for m in [3, 4097] {
        assert!(encode_vector_snapshot(VectorSnapshotConfig { m, ..config }, &nodes).is_err());
    }
    for invalid in [
        node(0, b"a", None),
        node(u64::MAX, b"b", None),
        node(3, b"b", None),
        node(7, b"z", None),
    ] {
        assert!(encode_vector_snapshot(config, &[node(3, b"z", None), invalid]).is_err());
    }
    for matrix in [&matrix[..0], &matrix[..matrix.len() - 1]] {
        assert!(
            encode_vector_snapshot(
                VectorSnapshotConfig {
                    projection: Some(matrix),
                    ..config
                },
                &nodes
            )
            .is_err()
        );
    }
    config.dimensions = usize::MAX;
    assert_eq!(config.row_bytes(), None);
    assert_eq!(config.projection_bytes(), None);
    Ok(())
}

#[test]
fn imported_projection_and_identities_survive_edits() -> io::Result<()> {
    let matrix: Vec<_> = [1.0_f32, 0.0, 0.0, 0.0, 2.0, 0.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let a: Vec<_> = [1.0_f32, 0.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let b: Vec<_> = [0.0_f32, 1.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let config = VectorSnapshotConfig {
        encoding: Quantization::Float,
        dimensions: 2,
        input_dimensions: 3,
        m: 4,
        projection: Some(&matrix),
    };
    let image = encode_vector_snapshot(
        config,
        &[
            VectorSnapshotNode {
                id: 9,
                member: b"a",
                attributes: Some(b"{\"n\":1}"),
                vector: &a,
                norm: 1.0,
                range: 0.0,
            },
            VectorSnapshotNode {
                id: 31,
                member: b"b",
                attributes: None,
                vector: &b,
                norm: 2.0,
                range: 0.0,
            },
        ],
    )?;
    let store = ByteStore::new(1);
    store.insert(b"k", &image);
    let db = Native::new(&store);
    assert_eq!(db.vinfo(b"k")?.unwrap().serial, 31);
    assert!(db.vsetattr(b"k", b"a", b"updated")?);
    assert_eq!(db.vinfo(b"k")?.unwrap().serial, 32);
    assert!(db.vadd_with(
        b"k",
        b"c",
        &[3.0, 4.0, 5.0],
        VectorAdd {
            quantization: Quantization::Float,
            reduce: Some(2),
            m: 4,
            ..Default::default()
        }
    )?);
    let vector = db.vemb(b"k", b"c")?.unwrap();
    assert!((vector[0] - 3.0).abs() < 0.000001 && (vector[1] - 8.0).abs() < 0.000001);
    assert_eq!(db.vinfo(b"k")?.unwrap().serial, 33);
    assert!(db.vrem(b"k", b"b")?);
    store.read(b"k", |raw| {
        let snapshot = VectorSnapshot::open(raw.unwrap())?;
        assert_eq!(snapshot.config().projection, Some(matrix.as_slice()));
        let first = snapshot.node(0)?;
        assert_eq!(first.id, 9);
        assert_eq!(first.attributes, Some(b"updated".as_slice()));
        assert_eq!(snapshot.node(1)?.id, 32);
        let nodes = (0..snapshot.info().count)
            .map(|id| snapshot.node(id))
            .collect::<io::Result<Vec<_>>>()?;
        // Logical exports are valid inputs after mutations.
        encode_vector_snapshot(snapshot.config(), &nodes)?;
        Ok(())
    })
}

#[test]
fn attribute_update_preserves_quantization_and_ids() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    db.vadd(b"k", b"a", &[3.0, 4.0])?;
    db.vadd(b"k", b"b", &[4.0, 3.0])?;
    let before = db.vemb_raw(b"k", b"a")?.unwrap();
    db.vsetattr(b"k", b"a", b"yes")?;
    let after = db.vemb_raw(b"k", b"a")?.unwrap();
    assert_eq!(after.data, before.data);
    assert_eq!(after.norm.to_bits(), before.norm.to_bits());
    store.read(b"k", |raw| {
        let snapshot = VectorSnapshot::open(raw.unwrap())?;
        assert_eq!(snapshot.node(0)?.id, 1);
        assert_eq!(snapshot.node(1)?.id, 2);
        Ok(())
    })
}

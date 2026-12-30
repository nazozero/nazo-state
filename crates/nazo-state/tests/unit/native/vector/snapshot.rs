use super::*;
use crate::{
    ByteStore,
    native::{Native, VectorAdd},
};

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

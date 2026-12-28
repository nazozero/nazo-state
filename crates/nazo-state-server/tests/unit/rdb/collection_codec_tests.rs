use super::*;
#[cfg(feature = "probabilistic")]
use nazo_state::native::probabilistic::Sketch;
use nazo_state::native::{ArrayConfig, ArrayView};

// Actual Redis 8.12.0 DUMP payloads. The CMS body uses RDB LZF; the
// array includes immediate integer/float/small-string entries, a binary
// value, a sparse index beyond u32, and a distinct insertion cursor.
const ARRAY: &str = "1c06014538000107000000000000000101f7ffffffffffffff0202000000000000f83f03030568656c6c6f04030200ff81000000010000000003036661721100ab1affa91a629901";
const CMS: &str = "078108c4a4f9360f100102080203020e020405c31d4060010000800000078006e00007e01700000ee00620c03fe0030020130000001100b13ac17597355374";

fn bytes(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn actual_array_payload_preserves_logical_state() {
    let config = ArrayConfig {
        slice_size: 256,
        ..Default::default()
    };
    let payload = bytes(ARRAY);
    let (encoded, version) = verified_dump(&payload).unwrap();
    let array = restored_object(encoded, version, Default::default(), config).unwrap();
    let view = ArrayView::open(Some(&array)).unwrap();
    assert_eq!(view.slice_size, 256);
    assert_eq!(view.cursor, Some(1336));
    assert_eq!(view.len, 4294967297);
    assert_eq!(
        view.entries().collect::<io::Result<Vec<_>>>().unwrap(),
        vec![
            (0, b"7".as_slice()),
            (1, b"-9"),
            (2, b"1.5"),
            (3, b"hello"),
            (4, b"\x00\xff"),
            (4294967296, b"far"),
        ]
    );
    assert_eq!(
        restored_object(&object(&array).unwrap(), 17, Default::default(), config).unwrap(),
        array
    );
}

#[test]
fn actual_countmin_payload_follows_compiled_capability() {
    let payload = bytes(CMS);
    let (encoded, version) = verified_dump(&payload).unwrap();
    let config = ArrayConfig::default();
    #[cfg(not(feature = "probabilistic"))]
    assert!(restored_object(encoded, version, Default::default(), config).is_err());
    #[cfg(feature = "probabilistic")]
    {
        let cms = restored_object(encoded, version, Default::default(), config).unwrap();
        let Sketch::CountMin(sketch) = Sketch::open(&cms).unwrap() else {
            panic!("count-min type lost")
        };
        assert_eq!(
            (sketch.width, sketch.depth, sketch.cell_size, sketch.count),
            (8, 3, 4, 14)
        );
        assert_eq!(
            (
                sketch.query(b"alpha"),
                sketch.query(b"beta"),
                sketch.query(b"absent")
            ),
            (7, 7, 0)
        );
        assert_eq!(
            restored_object(&object(&cms).unwrap(), 17, Default::default(), config).unwrap(),
            cms
        );
    }
}

#[cfg(feature = "timeseries")]
#[test]
fn time_series_aggregation_id_must_not_wrap_to_sum() {
    // Version 0, no labels, one rule, no samples.
    let decode = |id| {
        let mut data = Vec::new();
        module::put_bytes(&mut data, b"src");
        for n in [0, 256, 0, 1] {
            module::put_unsigned(&mut data, n);
        }
        module::put_bytes(&mut data, b"dst");
        for n in [60, id, 0] {
            module::put_unsigned(&mut data, n);
        }
        module::put_double(&mut data, 0.);
        module::put_unsigned(&mut data, 0);
        data.push(0);
        timeseries::load_version(0, &mut data.as_slice(), &mut 4096)
    };
    decode(3).unwrap();
    assert!(decode((1 << 32) + 3).is_err());
}

#[test]
fn shared_hash_template_ids_are_independent_of_pointer_width() {
    let id = (1_u64 << 32) + 1;
    let mut raw = b"REDIS0017".to_vec();
    // Both IDs have the same low 32 bits.
    for (template, field) in [(1, b"x"), (id, b"f")] {
        raw.push(242);
        len(&mut raw, template);
        raw.push(1);
        string_out(&mut raw, field);
    }
    // Plain reference, then a listpack containing the same 64-bit ID and value.
    raw.extend_from_slice(b"\x20\x01a");
    len(&mut raw, id);
    raw.extend_from_slice(b"\x01v\x1e\x01b");
    string_out(&mut raw, &bytes("140000000200f4010000000100000009817602ff"));
    raw.push(255);
    raw.extend_from_slice(&crc64(&raw).to_le_bytes());
    let (image, _, _) = decode(
        &raw,
        Default::default(),
        Default::default(),
        Default::default(),
    )
    .unwrap();
    assert_eq!(image.len(), 2);
    for entry in image.values() {
        let Change::Put { value, .. } = entry else {
            panic!("expected hash")
        };
        assert_eq!(object(value).unwrap(), b"\x04\x01\x01f\x01v");
    }
}

#[test]
fn listpack_back_length_boundaries_and_compact_versions() {
    for (edge, width) in [(128, 2), (16383, 3), (2097151, 4), (268435455, 5)] {
        assert_eq!(backlen_width(edge - 1), width - 1);
        assert_eq!(backlen_width(edge), width);
    }
    let mut pack = vec![0; 6];
    pack[4] = 1;
    pack.push(0xf0);
    pack.extend_from_slice(&16378u32.to_le_bytes());
    pack.resize(6 + 16383, b'x');
    pack.extend_from_slice(&[0x7f, 0xff, 0xff]);
    let size = pack.len() as u32;
    pack[..4].copy_from_slice(&size.to_le_bytes());
    for v in [13, 14, 15, 16] {
        assert_eq!(listpack(&pack, v).is_ok(), matches!(v, 14 | 15));
    }
}

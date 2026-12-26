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

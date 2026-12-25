use nazo_state::{
    ByteStore,
    native::{
        BitAction, BitField, BitOverflow, BitRange, BitmapView, Native, bitmap_from_portable,
        bitmap_operation, value_type,
    },
};
use roaring::RoaringTreemap;
use std::io;

fn encoded(length: u64, map: &RoaringTreemap) -> Vec<u8> {
    let mut portable = Vec::new();
    map.serialize_into(&mut portable).unwrap();
    bitmap_from_portable(length, &portable).unwrap()
}

#[test]
fn borrowed_bitmap_handles_array_bitset_runs_and_64_bit_groups() -> io::Result<()> {
    let store = ByteStore::new(4);
    let native = Native::new(&store);
    let mut set = RoaringTreemap::new();
    set.extend([
        0,
        7,
        63,
        64,
        65535,
        65536,
        262143,
        262144,
        1u64 << 32,
        (1u64 << 40) + 5,
    ]);
    set.extend((65536 * 2..65536 * 3).step_by(2));
    set.insert_range(65536 * 4 + 77..65536 * 4 + 12000);
    set.insert_range(65536 * 5..65536 * 6);
    let length = (1u64 << 37) + 128;
    for optimized in [false, true] {
        if optimized {
            set.optimize();
        }
        let raw = encoded(length, &set);
        assert!(raw.len() < 100_000);
        store.put(b"b", &raw, None)?;
        assert_eq!(native.bitcount(b"b")?, set.len());
        assert_eq!(value_type(&raw)?, "bitmap");
        assert!(native.read(b"b", |_| ()).is_err());
        for offset in [
            0,
            1,
            7,
            8,
            63,
            64,
            65535,
            65536,
            262143,
            262144,
            1 << 32,
            (1 << 40) + 4,
            (1 << 40) + 5,
            length * 8,
        ] {
            assert_eq!(
                native.getbit(b"b", offset)?,
                set.contains(offset),
                "offset {offset}, optimized {optimized}"
            );
        }
        for (start, end) in [
            (0, 70),
            (65530, 65550),
            (131000, 131200),
            (262200, 262300),
            (327670, 327710),
            (1 << 32, (1 << 32) + 12),
            ((1 << 40) - 10, (1 << 40) + 10),
        ] {
            let range = BitRange {
                start,
                end,
                bit_units: true,
                ..Default::default()
            };
            let expected: Vec<_> = (start as u64..=end as u64)
                .filter(|n| set.contains(*n))
                .collect();
            assert_eq!(native.bitrangeintarray(b"b", range)?, expected);
            assert_eq!(native.bitcount_range(b"b", range)?, expected.len() as u64);
            assert_eq!(
                native.bitpos(b"b", true, range, true)?,
                expected.first().copied().map_or(-1, |n| n as i64)
            );
            let missing: Vec<_> = (start as u64..=end as u64)
                .filter(|n| !set.contains(*n))
                .collect();
            assert_eq!(
                native.bitrangeintarray(
                    b"b",
                    BitRange {
                        zeros: true,
                        ..range
                    }
                )?,
                missing
            );
            assert_eq!(
                native.bitpos(b"b", false, range, true)?,
                missing.first().copied().map_or(-1, |n| n as i64)
            );
        }
    }
    Ok(())
}

#[test]
fn bitmap_conversion_and_noop_writes_preserve_length_type_and_deadline() -> io::Result<()> {
    let store = ByteStore::new(1);
    let native = Native::new(&store);
    native.set(b"b", b"\x81\0")?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    store.expire(b"b", Some(until))?;
    store.set_bitmap_default_roaring(true);
    assert!(native.setbit(b"b", 0, true)?);
    let raw = store.get_owned(b"b").unwrap();
    assert_eq!(BitmapView::new(&raw)?.byte_len(), 2);
    assert_eq!(store.expiration(b"b"), Some(Some(until)));
    store.set_bitmap_default_roaring(false);
    assert!(!native.setbit(b"b", 127, false)?);
    let raw = store.get_owned(b"b").unwrap();
    assert_eq!(BitmapView::new(&raw)?.byte_len(), 16);
    assert_eq!(native.bitcount(b"b")?, 2);
    assert_eq!(store.expiration(b"b"), Some(Some(until)));
    assert_eq!(
        native.bitrangeintarray(
            b"b",
            BitRange {
                limit: 1,
                ..Default::default()
            }
        )?,
        vec![0, 7]
    );
    assert_eq!(
        native.bitrangeintarray(
            b"b",
            BitRange {
                limit: 1,
                bit_units: true,
                ..Default::default()
            }
        )?,
        vec![0]
    );
    Ok(())
}

#[test]
fn bitfield_failure_extends_both_encodings_and_preserves_ordered_reads() -> io::Result<()> {
    let store = ByteStore::new(1);
    let native = Native::new(&store);
    for sparse in [false, true] {
        store.remove(b"b");
        store.set_bitmap_default_roaring(sparse);
        let operations = [
            BitField {
                signed: false,
                width: 8,
                offset: 16,
                action: BitAction::Increment(256),
                overflow: BitOverflow::Fail,
            },
            BitField {
                signed: true,
                width: 5,
                offset: 7,
                action: BitAction::Set(-2),
                overflow: BitOverflow::Wrap,
            },
            BitField {
                signed: true,
                width: 5,
                offset: 7,
                action: BitAction::Get,
                overflow: BitOverflow::Wrap,
            },
        ];
        assert_eq!(
            native.bitfields(b"b", &operations, 100)?,
            vec![None, Some(0), Some(-2)]
        );
        let raw = store.get_owned(b"b").unwrap();
        let length = if sparse {
            BitmapView::new(&raw)?.byte_len()
        } else {
            nazo_state::native::decode_string(&raw)?.len() as u64
        };
        assert_eq!(length, 3);
        assert_eq!(native.bitcount(b"b")?, 4);
        assert_eq!(
            native.bitpos(
                b"b",
                false,
                BitRange {
                    start: 23,
                    end: 23,
                    bit_units: true,
                    ..Default::default()
                },
                true
            )?,
            23
        );
    }
    Ok(())
}

#[test]
fn mixed_bitmap_operations_match_dense_logical_bytes() -> io::Result<()> {
    let a = b"\x81\xaa\x00\xff";
    let b = b"\x0f\x33\x55";
    let c = b"\xaa\xf0\x01\x55\x00";
    let store = ByteStore::new(1);
    let native = Native::new(&store);
    native.set(b"a", a)?;
    native.bitmap_convert(b"a")?;
    let bitmap = store.get_owned(b"a").unwrap();
    for op in [
        b"AND".as_slice(),
        b"OR",
        b"XOR",
        b"DIFF",
        b"DIFF1",
        b"ANDOR",
        b"ONE",
        b"NOT",
    ] {
        let source: Vec<Option<&[u8]>> = if op == b"NOT" {
            vec![Some(a)]
        } else {
            vec![Some(a), Some(b), Some(c), None]
        };
        let dense = bitmap_operation(&source, op, false, 100)?.unwrap();
        let mut mixed = source.clone();
        mixed[0] = Some(&bitmap);
        let sparse = bitmap_operation(&mixed, op, false, 100)?.unwrap();
        let view = BitmapView::new(&sparse)?;
        let expected = nazo_state::native::decode_string(&dense)?;
        assert_eq!(view.byte_len(), expected.len() as u64);
        for bit in 0..expected.len() as u64 * 8 {
            assert_eq!(
                view.contains(bit)?,
                expected[(bit / 8) as usize] & (0x80 >> (bit % 8)) != 0,
                "op {op:?}, bit {bit}"
            );
        }
    }
    Ok(())
}

#[test]
fn portable_bitmap_rejects_truncation_and_bits_beyond_logical_length() {
    let map: RoaringTreemap = [1, 17, 65539, (1 << 32) + 9].into_iter().collect();
    let mut bytes = Vec::new();
    map.serialize_into(&mut bytes).unwrap();
    for end in [0, 7, 8, 13, bytes.len() - 1] {
        assert!(bitmap_from_portable(1 << 30, &bytes[..end]).is_err());
    }
    assert!(bitmap_from_portable(2, &bytes).is_err());
    assert!(bitmap_from_portable(1 << 30, &[0; 9]).is_err());
    let valid = bitmap_from_portable(1 << 30, &bytes).unwrap();
    assert_eq!(BitmapView::new(&valid).unwrap().portable(), bytes);
}

#[test]
fn bitpos_normalizes_inverted_negative_bounds_before_comparing() -> io::Result<()> {
    let store = ByteStore::new(1);
    let native = Native::new(&store);
    for sparse in [false, true] {
        native.set(b"b", &[0x81, 0])?;
        if sparse {
            native.bitmap_convert(b"b")?;
        }
        let range = BitRange {
            start: -998,
            end: -999,
            ..Default::default()
        };
        assert_eq!(native.bitpos(b"b", true, range, true)?, 0);
        assert_eq!(native.bitpos(b"b", false, range, true)?, 1);
        assert_eq!(native.bitcount_range(b"b", range)?, 0);
        assert!(native.bitrangeintarray(b"b", range)?.is_empty());
    }
    Ok(())
}

#[test]
fn bounded_bitmap_operation_reports_typed_resource_limit_to_native_callers() {
    use nazo_state::{ResourceLimitExceeded, native::bitmap_operation_bounded};
    let inputs = [Some(b"ab".as_slice()), Some(b"cd".as_slice())];
    let error = bitmap_operation_bounded(&inputs, b"OR", false, 1024, 1).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    let limit = error
        .get_ref()
        .unwrap()
        .downcast_ref::<ResourceLimitExceeded>()
        .unwrap();
    assert_eq!(limit.reason(), "bitmap operation exceeds work budget");
    assert!(!error.to_string().contains("script"));
    let error = bitmap_operation_bounded(&inputs, b"unknown", false, 1024, 1).unwrap_err();
    assert!(
        error
            .get_ref()
            .and_then(|e| e.downcast_ref::<ResourceLimitExceeded>())
            .is_none()
    );
    assert!(
        bitmap_operation_bounded(&inputs, b"OR", false, 1024, 4)
            .unwrap()
            .is_some()
    );
}

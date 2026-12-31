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

fn restore(raw: &[u8]) -> io::Result<Vec<u8>> {
    restored_object(raw, 17, Default::default(), Default::default())
}

fn short_listpack(entries: &[&[u8]]) -> Vec<u8> {
    let mut pack = vec![0; 4];
    pack.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for entry in entries {
        assert!(entry.len() < 64);
        pack.push(0x80 | entry.len() as u8);
        pack.extend_from_slice(entry);
        pack.push(1 + entry.len() as u8);
    }
    pack.push(255);
    let size = pack.len() as u32;
    pack[..4].copy_from_slice(&size.to_le_bytes());
    pack
}

#[test]
fn lists_match_a_single_rpush_across_page_promotion() -> io::Result<()> {
    for n in [1, 127, 128, 513] {
        let entries: Vec<&[u8]> = [b"".as_slice(), b"a", b"\0\xff"]
            .into_iter()
            .cycle()
            .take(n)
            .collect();
        let mut raw = vec![1];
        len(&mut raw, n as u64);
        for item in &entries {
            string_out(&mut raw, item);
        }
        let store = nazo_state::ByteStore::new(1);
        nazo_state::native::Native::new(&store).rpush(b"r", &entries)?;
        let expected = store.get_owned(b"r").unwrap();
        let image = restore(&raw)?;
        assert_eq!(image, expected);
        assert_eq!(object(&image)?, raw);
        let mut quick = vec![18, 1, 2];
        string_out(&mut quick, &short_listpack(&entries));
        assert_eq!(restore(&quick)?, expected);
    }
    assert!(restore(&[1, 0]).is_err());
    assert!(restore(&[18, 0]).is_err());
    Ok(())
}

#[test]
fn snapshot_rows_reject_truncated_collection_headers() -> io::Result<()> {
    let store = nazo_state::ByteStore::new(1);
    let db = nazo_state::native::Native::new(&store);
    db.rpush(b"l", &[b"one"])?;
    db.hset(b"h", b"field", b"value")?;
    db.sadd(b"s", &[b"member"])?;
    for key in [b"l", b"h", b"s"] {
        let raw = store.get_owned(key).unwrap();
        assert!(object(&raw[..2]).is_err());
    }
    Ok(())
}

#[cfg(feature = "search")]
#[test]
fn suggestion_snapshots_keep_declared_count_and_payloads() -> io::Result<()> {
    use nazo_state::native::{Suggestion, encode_suggestions};
    let value = encode_suggestions(&[
        Suggestion {
            text: b"red",
            score: 2.,
            payload: Some(b"a\0b"),
        },
        Suggestion {
            text: b"blue",
            score: 1.,
            payload: None,
        },
    ])?;
    let raw = object(&value)?;
    assert_eq!(object(&restore(&raw)?)?, raw);
    assert!(object(&value[..2]).is_err());
    Ok(())
}

#[test]
fn binary_and_listpack_scores_preserve_zadd_semantics() -> io::Result<()> {
    let mut entries = vec![
        (f64::NEG_INFINITY, b"min".as_slice()),
        (-0., b"zero"),
        (f64::from_bits(1), b"tiny"),
        (f64::MAX, b"large"),
        (f64::INFINITY, b"max"),
        (7., b"repeat"),
        (-1.25, b"repeat"),
    ];
    let keys: Vec<_> = (0..256u32).map(u32::to_be_bytes).collect();
    entries.extend(
        keys.iter()
            .enumerate()
            .map(|(i, k)| (i as f64, k.as_slice())),
    );
    let mut raw = vec![5];
    len(&mut raw, entries.len() as u64);
    for (score, key) in &entries {
        string_out(&mut raw, key);
        raw.extend_from_slice(&score.to_le_bytes());
    }
    let store = nazo_state::ByteStore::new(1);
    nazo_state::native::Native::new(&store).zadd_multiple(b"r", &entries)?;
    let image = restore(&raw)?;
    assert_eq!(image, store.get_owned(b"r").unwrap());
    assert_eq!(restore(&object(&image)?)?, image);
    let mut packed = vec![17];
    string_out(
        &mut packed,
        &short_listpack(&[b"z", b"-0", b"a", b"1", b"a", b"-1.25"]),
    );
    let decoded = restore(&packed)?;
    let rows = nazo_state::native::sorted_set_members(Some(&decoded), false)?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[b"z".as_slice()].to_bits(), 0);
    assert_eq!(rows[b"a".as_slice()], -1.25);
    let mut nan = vec![5, 1, 1, b'x'];
    nan.extend_from_slice(&f64::NAN.to_le_bytes());
    assert!(restore(&nan).is_err());
    assert!(restore(&[5, 0]).is_err());
    for entries in [&[b"x".as_slice(), b"NaN"][..], &[b"x".as_slice()], &[]] {
        let mut packed = vec![17];
        string_out(&mut packed, &short_listpack(entries));
        assert!(restore(&packed).is_err());
    }
    Ok(())
}

#[test]
fn sets_and_hashes_preserve_relative_deadlines_and_reject_duplicate_members() -> io::Result<()> {
    for tag in [24, 35] {
        let mut raw = vec![tag];
        raw.extend_from_slice(&((1u64 << 48) - 2).to_le_bytes());
        raw.push(4);
        for (key, relative) in [(b'a', 1), (b'b', 1), (b'c', 2), (b'd', 0)] {
            raw.extend_from_slice(&[relative, 1, key]);
            if tag == 24 {
                string_out(&mut raw, b"value");
            }
        }
        assert_eq!(object(&restore(&raw)?)?, raw);
    }
    let mut packed = vec![20];
    string_out(&mut packed, &short_listpack(&[b"a", b"a"]));
    let mut intset = vec![11];
    string_out(&mut intset, &[2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 1, 0]);
    let mut timed = vec![35];
    timed.extend_from_slice(&1u64.to_le_bytes());
    timed.extend_from_slice(&[2, 1, 1, b'a', 0, 1, b'a']);
    for bad in [
        packed.as_slice(),
        &intset,
        &timed,
        b"\x02\x02\x01a\x01a",
        &[2, 0],
    ] {
        assert!(restore(bad).is_err());
    }
    Ok(())
}

#[test]
fn snapshot_inserts_the_key_after_the_object_type_and_streams_the_same_bytes() -> io::Result<()> {
    let mut list = vec![1, 1];
    string_out(&mut list, &vec![9; 1024 * 1024 + 17]);
    let database = DatabaseId(3);
    let key = [0x80; 128];
    for body in [list.as_slice(), b"\x04\x01\x01k\x01v", b"\x00\x03abc"] {
        let image = restore(body)?;
        let db = nazo_state::ByteStore::new(1);
        database.with_key(&key, |physical| db.put(physical, &image, None))?;
        let mut expected = b"REDIS0017\xfe\x03".to_vec();
        expected.push(body[0]);
        string_out(&mut expected, &key);
        expected.extend_from_slice(&body[1..]);
        expected.push(255);
        expected.extend_from_slice(&crc64(&expected).to_le_bytes());
        let snapshot = db.transaction_scope(|read| Ok((Vec::new(), snapshot(read)?)))?;
        assert_eq!(snapshot, expected);
        let mut streamed = Vec::new();
        write_snapshot(&db, &mut streamed)?;
        assert_eq!(streamed, expected);
    }
    Ok(())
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
fn unknown_module_does_not_consume_its_body_or_budget() {
    let mut input = b"opaque".as_slice();
    let mut budget = 123;
    assert_eq!(
        load_module(0, &mut input, &mut budget).unwrap_err(),
        "Unsupported Redis module data type"
    );
    assert_eq!(input, b"opaque");
    assert_eq!(budget, 123);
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

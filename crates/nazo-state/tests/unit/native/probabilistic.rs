use super::{Bloom, BloomFilter, CountMin, Cow, Cuckoo, Digest, Sketch};

#[test]
fn count_min_increment_checks_total_and_every_row_before_writing() {
    for (count, cells, delta, expected) in [
        (i64::MAX as u64, [7, 8], 1, "CMS: INCRBY overflow"),
        (0, [7, 8], -1, "CMS: INCRBY underflow"),
        (300, [7, 255], 1, "CMS: INCRBY overflow"),
        (8, [7, 0], -1, "CMS: INCRBY underflow"),
    ] {
        let mut sketch = CountMin::from_parts(1, 2, 1, count, Cow::Borrowed(&cells)).unwrap();
        assert_eq!(
            sketch.increment(b"a", delta).unwrap_err().to_string(),
            expected
        );
        assert_eq!(sketch.count, count);
        assert_eq!(sketch.cells(), cells);
    }
}

#[test]
fn count_min_merge_preserves_target_width_and_failed_merges_leave_it_unchanged() {
    let mut first = CountMin::new(1024, 4, 4).unwrap();
    let mut second = CountMin::new(1024, 4, 1).unwrap();
    first.increment(b"a", 125).unwrap();
    second.increment(b"a", 1).unwrap();
    for width in [1, 2, 4, 8] {
        let mut dest = CountMin::new(1024, 4, width).unwrap();
        dest.merge(&[(&first, 2), (&second, -1)]).unwrap();
        assert_eq!(dest.count, 249);
        assert_eq!(dest.query(b"a"), 249);
        assert_eq!(dest.cells().len(), 4096 * width as usize);
    }

    let mut dest = CountMin::from_parts(2, 1, 1, 12, Cow::Borrowed(&[5, 7])).unwrap();
    let wide = CountMin::from_parts(2, 1, 2, 257, Cow::Borrowed(&[1, 0, 0, 1])).unwrap();
    assert_eq!(
        dest.merge(&[(&wide, 1)]).unwrap_err().to_string(),
        "CMS: overflow"
    );
    assert_eq!(
        dest.merge(&[(&wide, i64::MAX)]).unwrap_err().to_string(),
        "CMS: overflow"
    );
    // A late negative sum still precedes an earlier counter-width failure.
    let early = CountMin::from_parts(2, 1, 2, 256, Cow::Borrowed(&[0, 1, 0, 0])).unwrap();
    let last = CountMin::from_parts(2, 1, 1, 1, Cow::Borrowed(&[0, 1])).unwrap();
    assert_eq!(
        dest.merge(&[(&early, 1), (&last, -1)])
            .unwrap_err()
            .to_string(),
        "CMS: underflow"
    );
    assert_eq!(dest.count, 12);
    assert_eq!(dest.cells(), [5, 7]);
}

#[test]
fn count_min_merge_can_use_the_destination_as_a_weighted_source() {
    use crate::{ByteStore, native::Native};
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    let mut sketch = CountMin::new(8, 2, 1).unwrap();
    sketch.increment(b"item", 6).unwrap();
    db.sketch_create(b"dest", Sketch::CountMin(sketch)).unwrap();
    db.cms_merge(b"dest", &[(b"dest", 3), (b"dest", -1)])
        .unwrap();
    assert!(db.cms_merge(b"dest", &[(b"dest", 22)]).is_err());
    db.sketch_read(b"dest", b'M', |sketch| {
        let Some(Sketch::CountMin(value)) = sketch else {
            panic!()
        };
        assert_eq!(value.query(b"item"), 12);
        assert_eq!(value.count, 12);
        Ok(())
    })
    .unwrap();
}

#[test]
fn digest_capacity_distinguishes_command_and_snapshot_compression() {
    let max = (i32::MAX as u64 - 10) / 6;
    assert_eq!(Digest::new(max).unwrap().capacity(), max * 6 + 10);
    assert!(Digest::new(max + 1).is_err());
    assert!(Digest::new(0).is_err());
    let centroid = [1f64.to_le_bytes(), 1u64.to_le_bytes()].concat();
    for n in [9, 10, 11] {
        let value = Digest::from_parts(0.5, 1., 1., 0, Cow::Owned(centroid.repeat(n)));
        if n > 10 {
            assert!(value.is_err());
            continue;
        }
        let raw = Sketch::Digest(value.unwrap()).encode().unwrap();
        let Sketch::Digest(decoded) = Sketch::open(&raw).unwrap() else {
            panic!()
        };
        assert_eq!(decoded.compression_value(), 0.5);
        assert_eq!(decoded.capacity(), 10);
        assert_eq!(decoded.nodes(), n);
    }
}

#[test]
fn filter_chunks_round_trip_layers_and_keep_family_specific_errors() {
    let mut bloom = Bloom::new(2, 0.01, 2, true).unwrap();
    let mut cuckoo = Cuckoo::new(4, 2, 20, 2).unwrap();
    for n in 0u64..40 {
        bloom.add(&n.to_le_bytes()).unwrap();
        cuckoo.add(&n.to_le_bytes(), false).unwrap();
    }
    assert!(bloom.filters().len() > 1 && cuckoo.filters().len() > 1);
    let mut header = bloom.dump(0).1.into_owned();
    let mut copy = Bloom::from_dump(&header).unwrap();
    header[0] ^= 1;
    assert!(Bloom::from_dump(&header).is_err());
    let mut cursor = 1;
    loop {
        let (next, data) = bloom.dump(cursor);
        if next == 0 {
            break;
        }
        copy.load_chunk(next, &data).unwrap();
        cursor = next;
    }
    copy.load_chunk(2, &[]).unwrap();
    for (cursor, expected) in [
        (-1, "ERR received bad data"),
        (
            bloom.filters()[0].data.len() as i64 + 2,
            "ERR invalid chunk - Too big for current filter",
        ),
        (i64::MAX, "ERR invalid offset - no link found"),
    ] {
        assert_eq!(
            copy.load_chunk(cursor, &[1, 2]).unwrap_err().to_string(),
            expected
        );
    }
    assert_eq!(
        Sketch::Bloom(copy).encode().unwrap(),
        Sketch::Bloom(bloom).encode().unwrap()
    );

    let mut copy = Cuckoo::from_dump(&cuckoo.dump(0).unwrap().1.unwrap()).unwrap();
    let mut cursor = 1;
    while let (next, Some(data)) = cuckoo.dump(cursor).unwrap() {
        copy.load_chunk(next, &data).unwrap();
        cursor = next;
    }
    assert!(copy.load_chunk(2, &[]).is_err());
    for cursor in [-1, cuckoo.filters()[0].len() as i64 + 2, i64::MAX] {
        assert_eq!(
            copy.load_chunk(cursor, &[1, 2]).unwrap_err().to_string(),
            "Couldn't load chunk!"
        );
    }
    assert_eq!(
        Sketch::Cuckoo(copy).encode().unwrap(),
        Sketch::Cuckoo(cuckoo).encode().unwrap()
    );
}

#[test]
fn imported_bloom_layers_and_cuckoo_expansion_keep_their_bounds() {
    let layer = |capacity, items| BloomFilter {
        capacity,
        items,
        error: 0.5,
        hashes: 1,
        bits_per_element: 1.,
        power: 0,
        data: Cow::Borrowed(&[0; 8]),
    };
    assert!(Bloom::from_parts(1, 5, vec![layer(1, 2)]).is_err());
    assert!(Bloom::from_parts(1, 5, vec![layer(u64::MAX, 0), layer(1, 0)]).is_err());
    assert!(Bloom::from_parts(1, 5, vec![layer(u64::MAX, u64::MAX), layer(1, 1)]).is_err());
    for (given, rounded) in [(0, 0), (1, 1), (3, 4), (32767, 32768), (32768, 32768)] {
        assert_eq!(Cuckoo::new(4, 2, 20, given).unwrap().expansion, rounded);
    }
    assert!(Cuckoo::new(4, 2, 20, 32769).is_err());
}

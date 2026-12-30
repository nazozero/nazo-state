use super::*;
use nazo_state::ByteStore;

#[test]
fn forward_count_bounds_retained_samples_and_validates_the_tail() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    for t in 1..=64 {
        db.ts_add(
            b"s",
            (t, t as f64),
            &Default::default(),
            None,
            SeriesWrite::Add,
        )?;
    }
    let raw = store.get_owned(b"s").unwrap();
    let series = TimeSeries::open(&raw)?;
    let one = Selection::parse_options(&[b"COUNT", b"1"], 0, 64)?;
    let page = one.rows(&series, 0, 64, false)?;
    assert_eq!(page, [(1, 1.)]);
    assert!(page.capacity() < series.len);
    assert_eq!(one.rows(&series, 0, 64, true)?, [(64, 64.)]);
    let sparse = Selection::parse_options(&[b"COUNT", b"1", b"FILTER_BY_TS", b"50", b"43"], 0, 64)?;
    assert_eq!(sparse.rows(&series, 0, 64, false)?, [(43, 43.)]);
    let zero = Selection::parse_options(&[b"COUNT", b"0"], 0, 64)?;
    assert_eq!(zero.rows(&series, 0, 64, false)?.capacity(), 0);

    // Four bits admit the three-sample chunk header but cannot encode both deltas.
    for t in [1, 12, 29] {
        db.ts_add(
            b"d",
            (t, t as f64),
            &Default::default(),
            None,
            SeriesWrite::Add,
        )?;
    }
    let raw = store.get_owned(b"d").unwrap();
    let mut series = TimeSeries::open(&raw)?;
    series.chunks[0].header[2] = 4;
    let raw = series.encode()?;
    let series = TimeSeries::open(&raw)?;
    assert_eq!(series.samples().next().unwrap()?, (1, 1.));
    assert!(one.rows(&series, 0, 64, false).is_err());
    assert!(zero.rows(&series, 0, 64, false).is_err());
    Ok(())
}

#[test]
fn range_and_compaction_accept_the_same_aggregations() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    db.ts_configure(b"s", &Default::default(), true)?;
    for raw in [
        "AVG", "SUM", "MIN", "MAX", "RANGE", "FIRST", "LAST", "COUNT", "COUNTALL", "COUNTNAN",
        "VAR.P", "VAR.S", "STD.P", "STD.S", "TWA",
    ] {
        let name = raw.as_bytes();
        let selection = Selection::parse_options(&[b"AGGREGATION", name, b"10"], 0, 100)?;
        let (op, width) = selection.agg.unwrap();
        assert_eq!(op, name.to_ascii_lowercase());
        db.ts_configure(name, &Default::default(), true)?;
        db.ts_rule(b"s", name, Some((&op, width, 0)))?;
    }
    assert!(Selection::parse_options(&[b"AGGREGATION", b"count,unknown", b"10"], 0, 100).is_err());
    Ok(())
}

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
    let reverse = one.rows(&series, 0, 64, true)?;
    assert_eq!(reverse, [(64, 64.)]);
    assert!(reverse.capacity() < series.len);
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
    assert!(one.rows(&series, 0, 64, true).is_err());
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

#[test]
fn empty_buckets_keep_neighbors_on_both_sides_of_the_query_window() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let mut samples = Vec::new();
    for t in 1..=100 {
        let value = if (22..83).contains(&t) {
            f64::NAN
        } else {
            t as f64
        };
        samples.push((t, value));
        db.ts_add(
            b"s",
            (t, value),
            &Default::default(),
            None,
            SeriesWrite::Add,
        )?;
    }
    let raw = store.get_owned(b"s").unwrap();
    let series = TimeSeries::open(&raw)?;
    for name in [b"last".as_slice(), b"twa", b"countall", b"countnan"] {
        let (lo, hi) = (27, 63);
        let selection = Selection::parse_options(&[b"AGGREGATION", name, b"5", b"EMPTY"], lo, hi)?;
        let expected = selection.aggregate(&samples, lo, hi, name, 5, false)?;
        let actual = selection.rows(&series, lo, hi, false)?;
        assert_eq!(actual, expected);
        if name == b"last" {
            assert!(actual.iter().all(|s| s.1 == 21.));
        }
        if name == b"twa" {
            assert_eq!(actual.first().copied(), Some((25, 28.5)));
            assert_eq!(actual.last().copied(), Some((60, 61.5)));
        }
        let mut page = selection;
        page.count = Some(2);
        let backwards = page.rows(&series, lo, hi, true)?;
        assert_eq!(backwards, [actual[7], actual[6]]);
        assert_eq!(page.rows(&series, lo, hi, false)?, actual[..2]);
    }
    Ok(())
}

#[test]
fn narrow_aligned_pages_keep_the_later_duplicate_and_missing_columns() -> io::Result<()> {
    let mut columns = [vec![(3, 3.), (1, 1.), (3, 33.)], vec![(1, 10.), (2, 20.)]];
    let mut out = Vec::new();
    read::emit_aligned(
        &mut out,
        &mut columns,
        true,
        Some(1),
        false,
        RespVersion::Resp2,
    )?;
    assert_eq!(out, b"*1\r\n*3\r\n:3\r\n+33\r\n+NaN\r\n");
    out.clear();
    read::emit_aligned(
        &mut out,
        &mut columns,
        false,
        Some(1),
        true,
        RespVersion::Resp2,
    )?;
    assert_eq!(out, b"*1\r\n*2\r\n:1\r\n*2\r\n+1\r\n+10\r\n");
    Ok(())
}

#[test]
fn empty_aggregation_counts_the_page_not_the_timestamp_span() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let end = 100_000_000;
    for (ts, value) in [(0, 2.), (end, 6.)] {
        db.ts_add(
            b"s",
            (ts, value),
            &Default::default(),
            None,
            SeriesWrite::Add,
        )?;
    }
    let raw = store.get_owned(b"s").unwrap();
    let series = TimeSeries::open(&raw)?;
    let mut query = Selection::parse_options(&[b"AGGREGATION", b"last", b"1", b"EMPTY"], 0, end)?;
    assert!(query.rows(&series, 0, end, false).is_err());
    query.count = Some(0);
    assert!(query.rows(&series, 0, end, true)?.is_empty());
    query.count = Some(2);
    assert_eq!(query.rows(&series, 0, end, false)?, [(0, 2.), (1, 2.)]);
    assert_eq!(
        query.rows(&series, 0, end, true)?,
        [(end, 6.), (end - 1, 2.)]
    );
    let columns = query.columns(&series, 0, end, Some(b"sum,last"), true)?;
    assert_eq!(columns[0], [(end - 1, 0.), (end, 6.)]);
    assert_eq!(columns[1], [(end - 1, 2.), (end, 6.)]);
    Ok(())
}

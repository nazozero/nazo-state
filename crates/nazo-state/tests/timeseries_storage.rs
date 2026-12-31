#![cfg(feature = "timeseries")]

use nazo_state::{
    ByteStore,
    native::{
        Native,
        timeseries::{
            Duplicate, SeriesOptions, SeriesWrite, TimeSeries,
            aggregate::{aggregate_samples, aggregate_values, weighted_average},
        },
    },
};
use std::io;

#[test]
fn count_distinguishes_empty_buckets_from_missing_groups() {
    let rows = [(1, 1.), (2, f64::NAN), (3, 2.)];
    for (samples, count, nans) in [
        (&rows[..], 2., 1.),
        (&rows[1..2], 0., 1.),
        (&rows[..0], 0., 0.),
    ] {
        assert_eq!(aggregate_samples(b"count", samples), count);
        assert_eq!(aggregate_samples(b"countnan", samples), nans);
        assert_eq!(aggregate_samples(b"countall", samples), count + nans);
        let grouped = aggregate_values(b"count", samples.iter().map(|s| s.1));
        if count == 0. {
            assert!(grouped.is_nan());
        } else {
            assert_eq!(grouped, count);
        }
    }
}

#[test]
fn creation_preserves_policy_bytes_and_requested_chunk_geometry() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    for (byte, name) in ["block", "first", "last", "min", "max", "sum"]
        .into_iter()
        .enumerate()
    {
        let key = name.as_bytes();
        let duplicate = Duplicate::parse(&key.to_ascii_uppercase())?;
        let compressed = byte % 2 == 0;
        let options = SeriesOptions {
            chunk_size: Some(96),
            compressed: Some(compressed),
            duplicate: Some(duplicate),
            ..Default::default()
        };
        if byte < 3 {
            db.ts_configure(key, &options, true)?;
        }
        db.ts_add(key, (1, 2.), &options, None, SeriesWrite::Add)?;
        let mut raw = store.get_owned(key).unwrap();
        assert_eq!(&raw[14..16], &[0x20 | u8::from(compressed), byte as u8]);
        let series = TimeSeries::open(&raw)?;
        assert_eq!(series.meta.duplicate.name(), name);
        assert_eq!(series.chunks[0].compressed, compressed);
        assert_eq!(series.chunks[0].size(), 96);
        assert_eq!(TimeSeries::related(&raw)?.count(), 0);
        raw[15] = 6;
        assert!(TimeSeries::open(&raw).is_err());
    }
    assert!(Duplicate::parse(b"unknown").is_err());
    Ok(())
}

#[test]
fn append_reencodes_borrowed_chunks_without_growing_the_output() -> io::Result<()> {
    for compressed in [true, false] {
        let store = ByteStore::new(2);
        let db = Native::new(&store);
        let options = SeriesOptions {
            compressed: Some(compressed),
            chunk_size: Some(48),
            ..Default::default()
        };
        let mut expected = Vec::new();
        for i in 1..=48 {
            let sample = (i * i, i as f64 / 3.);
            db.ts_add(b"s", sample, &options, None, SeriesWrite::Add)?;
            expected.push(sample);
        }
        let raw = store.get_owned(b"s").unwrap();
        let series = TimeSeries::open(&raw)?;
        assert!(series.chunks.len() > 1);
        assert_eq!(series.samples().collect::<io::Result<Vec<_>>>()?, expected);
        let encoded = series.encode()?;
        assert_eq!(encoded, raw);
        // With no labels or rules only the fixed header allowance can be unused.
        assert!(encoded.capacity() - encoded.len() < 16);
    }
    Ok(())
}

#[test]
fn rule_edits_keep_dependency_flags_and_both_expirations() -> io::Result<()> {
    use std::time::{Duration, Instant};
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    for key in [b"s", b"d"] {
        db.ts_configure(key, &Default::default(), true)?;
        assert!(store.expire(key, Some(Instant::now() + Duration::from_secs(60)))?);
    }
    assert!(db.ts_rule(b"s", b"d", Some((b"unknown", 10, 0))).is_err());
    db.ts_rule(b"s", b"d", Some((b"count", 10, 0)))?;
    let src = store.get_owned(b"s").unwrap();
    let dst = store.get_owned(b"d").unwrap();
    assert_eq!(src[14] & 0xc0, 0x80);
    assert_eq!(dst[14] & 0xc0, 0x40);
    assert!(TimeSeries::destinations(&src)?.eq([b"d".as_slice()]));
    assert_eq!(TimeSeries::destinations(&dst)?.count(), 0);
    assert!(TimeSeries::related(&dst)?.eq([b"s".as_slice()]));
    assert_eq!(TimeSeries::related(&src[..14])?.count(), 0);
    assert!(TimeSeries::related(&src[..15]).is_err());
    for (ts, value) in [(1, 1.), (2, f64::NAN), (3, 2.), (10, 3.)] {
        db.ts_add(
            b"s",
            (ts, value),
            &Default::default(),
            None,
            SeriesWrite::Add,
        )?;
    }
    assert_eq!(db.ts_read_samples(b"d", |s| Ok(s.last))?, Some((0, 2.)));
    db.ts_rule(b"s", b"d", None)?;
    for key in [b"s", b"d"] {
        assert!(matches!(store.ttl(key), Some(Some(_))));
        let raw = store.get_owned(key).unwrap();
        assert_eq!(TimeSeries::related(&raw)?.count(), 0);
        assert!(TimeSeries::open(&raw)?.meta.latest.is_none());
    }
    Ok(())
}

#[test]
fn time_weighted_buckets_interpolate_between_the_same_neighbors_as_streaming_rules()
-> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    for key in [b"s", b"d"] {
        db.ts_configure(key, &Default::default(), true)?;
    }
    db.ts_rule(b"s", b"d", Some((b"twa", 10, 0)))?;
    let rows = [(5, 5.), (12, 12.), (16, f64::NAN), (17, 17.), (25, 25.)];
    for row in rows {
        db.ts_add(b"s", row, &Default::default(), None, SeriesWrite::Add)?;
    }
    let expected = [(0, 7.5), (10, 15.)];
    db.ts_read_samples(b"d", |s| {
        assert_eq!(s.samples().collect::<io::Result<Vec<_>>>()?, expected);
        Ok(())
    })?;
    assert_eq!(weighted_average(&rows, 0, 1, 0, 10), expected[0].1);
    assert_eq!(weighted_average(&rows, 1, 4, 10, 20), expected[1].1);
    assert_eq!(weighted_average(&rows, 2, 3, 14, 14), 14.);
    assert_eq!(weighted_average(&rows[..1], 0, 1, 5, 9), 5.);
    Ok(())
}

#[test]
fn deletion_checks_retention_only_for_live_compaction_rules() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    let options = SeriesOptions {
        retention: Some(10),
        ..Default::default()
    };
    db.ts_configure(b"source", &options, true)?;
    for (dest, width) in [(b"wide".as_slice(), 64), (b"narrow", 10)] {
        db.ts_configure(dest, &Default::default(), true)?;
        db.ts_rule(b"source", dest, Some((b"sum", width, 0)))?;
    }
    for ts in [101, 105] {
        db.ts_add(b"source", (ts, 1.), &options, None, SeriesWrite::Add)?;
    }

    // Only the wide bucket starts before the retention floor of 95.
    assert!(db.ts_del(b"source", 100, 101).is_err());
    assert!(store.delete(b"wide")?);
    db.ts_configure(b"wide", &Default::default(), true)?;
    let replacement = store.get_owned(b"wide").unwrap();
    assert_eq!(db.ts_del(b"source", 100, 101)?, 1);
    assert!(db.ts_del(b"source", 0, 105).is_err());

    assert!(store.expire(b"narrow", Some(std::time::Instant::now()))?);
    assert!(db.ts_read(b"source", |s| Ok(s.meta.rules.is_empty()))?);
    assert_eq!(db.ts_del(b"source", 0, 105)?, 1);
    assert_eq!(store.get_owned(b"wide").unwrap(), replacement);
    Ok(())
}

#[test]
fn open_compaction_retains_observations_after_source_retention() -> io::Result<()> {
    for compressed in [false, true] {
        let store = ByteStore::new(4);
        let db = Native::new(&store);
        let options = SeriesOptions {
            retention: Some(6),
            chunk_size: Some(48),
            compressed: Some(compressed),
            duplicate: Some(Duplicate::Last),
            ..Default::default()
        };
        db.ts_configure(b"source", &options, true)?;
        for operation in [
            b"min".as_slice(),
            b"max",
            b"sum",
            b"avg",
            b"count",
            b"first",
            b"last",
            b"range",
            b"countnan",
            b"countall",
        ] {
            db.ts_configure(operation, &SeriesOptions::default(), true)?;
            db.ts_rule(b"source", operation, Some((operation, 100, 0)))?;
        }
        for timestamp in 1..=80 {
            db.ts_add(
                b"source",
                (
                    timestamp,
                    if timestamp % 9 == 0 {
                        f64::NAN
                    } else {
                        timestamp as f64
                    },
                ),
                &options,
                None,
                SeriesWrite::Add,
            )?;
        }
        for (op, expected) in [
            (b"min".as_slice(), 1.),
            (b"max", 80.),
            (b"sum", 2916.),
            (b"count", 72.),
            (b"first", 1.),
            (b"last", 80.),
            (b"range", 79.),
            (b"countnan", 8.),
            (b"countall", 80.),
        ] {
            db.ts_read(op, |series| {
                assert_eq!(
                    series.meta.latest,
                    Some((0, expected)),
                    "{}",
                    String::from_utf8_lossy(op)
                );
                Ok(())
            })?;
        }
        let source = store.get_owned(b"source").unwrap();
        let decoded = TimeSeries::open(&source)?;
        assert!(decoded.samples().next().transpose()?.unwrap().0 > 1);
        assert_eq!(
            decoded
                .meta
                .rules
                .iter()
                .find(|r| r.aggregation == b"sum")
                .unwrap()
                .latest(),
            Some((0, 2916.))
        );
        // Byte persistence and foreign RDB import use the same native context.
        store.put(b"source", &decoded.encode()?, None)?;
        db.ts_add(b"source", (101, 101.), &options, None, SeriesWrite::Add)?;
        db.ts_read(b"sum", |series| {
            assert_eq!(
                series.samples().collect::<io::Result<Vec<_>>>()?,
                vec![(0, 2916.)]
            );
            assert_eq!(series.meta.latest, Some((100, 101.)));
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn chunks_survive_backfills_deletion_and_future_configuration() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    db.ts_configure(
        b"s",
        &SeriesOptions {
            chunk_size: Some(48),
            compressed: Some(false),
            duplicate: Some(Duplicate::Last),
            ..Default::default()
        },
        true,
    )?;
    for ts in (0..12).map(|n| n * 10) {
        db.ts_add(
            b"s",
            (ts, ts as f64),
            &Default::default(),
            None,
            SeriesWrite::Add,
        )?;
    }
    db.ts_read_samples(b"s", |series| {
        assert_eq!(series.chunks.len(), 4);
        assert_eq!(
            series.chunks.iter().map(|c| c.count()).collect::<Vec<_>>(),
            vec![3, 3, 3, 3]
        );
        Ok(())
    })?;
    for ts in [5, 6, 7, 8, 9] {
        db.ts_add(
            b"s",
            (ts, ts as f64),
            &Default::default(),
            None,
            SeriesWrite::Add,
        )?;
    }
    assert_eq!(db.ts_del(b"s", 30, 59)?, 3);
    let before = db.ts_read_samples(b"s", |s| {
        Ok(s.chunks.iter().map(|c| c.size()).collect::<Vec<_>>())
    })?;
    db.ts_configure(
        b"s",
        &SeriesOptions {
            chunk_size: Some(128),
            compressed: Some(true),
            ..Default::default()
        },
        false,
    )?;
    db.ts_read_samples(b"s", |series| {
        assert!(!series.meta.compressed);
        assert_eq!(
            series.chunks.iter().map(|c| c.size()).collect::<Vec<_>>(),
            before
        );
        Ok(())
    })?;
    db.ts_add(
        b"s",
        (120, 120.),
        &Default::default(),
        None,
        SeriesWrite::Add,
    )?;
    db.ts_read_samples(b"s", |series| {
        assert_eq!(series.chunks.last().unwrap().size(), 128);
        let rows = series.samples().collect::<io::Result<Vec<_>>>()?;
        assert_eq!(rows.len(), 15);
        assert!(rows.windows(2).all(|w| w[0].0 < w[1].0));
        Ok(())
    })?;
    Ok(())
}

#[test]
fn corrected_open_bucket_survives_rollover_and_reopening_after_delete() -> io::Result<()> {
    for compressed in [true, false] {
        let store = ByteStore::new(1);
        let db = Native::new(&store);
        let options = SeriesOptions {
            compressed: Some(compressed),
            duplicate: Some(Duplicate::Last),
            ..Default::default()
        };
        db.ts_configure(b"s", &options, true)?;
        db.ts_configure(b"d", &Default::default(), true)?;
        db.ts_rule(b"s", b"d", Some((b"avg", 10, 0)))?;
        let add = |t, v| db.ts_add(b"s", (t, v), &options, None, SeriesWrite::Add);
        add(5, f64::NAN)?;
        add(5, 7.)?;
        db.ts_read(b"d", |series| {
            assert_eq!(series.meta.latest, Some((0, 7.)));
            Ok(())
        })?;
        for _ in 0..2 {
            add(10, f64::NAN)?;
            db.ts_read(b"d", |series| {
                assert_eq!(series.samples().collect::<io::Result<Vec<_>>>()?, [(0, 7.)]);
                Ok(())
            })?;
            db.ts_del(b"s", 10, 10)?;
        }
    }
    Ok(())
}

#[test]
fn correcting_one_of_several_nans_reuses_each_open_rules_sample_filter() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let opts = SeriesOptions {
        duplicate: Some(Duplicate::Last),
        ..Default::default()
    };
    db.ts_configure(b"s", &opts, true)?;
    let rules = [
        (b"avg".as_slice(), 7.),
        (b"count", 1.),
        (b"countnan", 1.),
        (b"countall", 2.),
    ];
    for (op, _) in rules {
        db.ts_configure(op, &Default::default(), true)?;
        db.ts_rule(b"s", op, Some((op, 10, 0)))?;
    }
    for sample in [(4, f64::NAN), (5, f64::NAN), (5, 7.), (10, 1.)] {
        db.ts_add(b"s", sample, &opts, None, SeriesWrite::Add)?;
    }
    for (op, expected) in rules {
        db.ts_read(op, |series| {
            assert_eq!(
                series.samples().collect::<io::Result<Vec<_>>>()?,
                [(0, expected)]
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn backfill_and_deletion_preserve_reference_compaction_contexts() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    let options = SeriesOptions {
        duplicate: Some(Duplicate::Last),
        chunk_size: Some(48),
        ..Default::default()
    };
    db.ts_configure(b"source", &options, true)?;
    for op in [b"countnan".as_slice(), b"twa", b"avg"] {
        db.ts_configure(op, &Default::default(), true)?;
        db.ts_rule(b"source", op, Some((op, 10, 0)))?;
    }
    let add = |timestamp, value| {
        db.ts_add(
            b"source",
            (timestamp, value),
            &options,
            None,
            SeriesWrite::Add,
        )
    };
    for ts in [6, 8, 9] {
        add(ts, f64::NAN)?;
    }
    // Redis's empty AVG finalize leaves its output uninitialized. Native
    // observation is deliberately stable and never exposes allocation bytes.
    db.ts_read(b"avg", |s| {
        assert!(s.meta.latest.unwrap().1.is_nan());
        Ok(())
    })?;
    for (ts, value) in [
        (11, 3.),
        (15, 7.),
        (19, 2.),
        (21, 9.),
        (25, 14.),
        (29, 18.),
        (31, 22.),
        (28, 5.),
        (29, f64::NAN),
        (30, 8.),
        (31, 40.),
    ] {
        add(ts, value)?;
    }
    db.ts_del(b"source", 30, 31)?;
    add(32, 12.)?;
    db.ts_del(b"source", 27, 32)?;
    // Range recomputation bypasses the stream's NaN predicate in Redis; the
    // newly reconstructed boundary bucket is then promoted to the open one.
    db.ts_read(b"countnan", |s| {
        assert_eq!(s.meta.latest, Some((20, 2.)));
        Ok(())
    })?;
    db.ts_del(b"source", 0, 20)?;
    // The inclusive UINT64_MAX range endpoint wraps its successor to zero.
    // Reproduce the defined reference arithmetic without unsafe memory access.
    db.ts_read(b"twa", |s| {
        assert_eq!(s.meta.latest.unwrap().1, 10_101_788_421_317_136_000.);
        Ok(())
    })?;
    Ok(())
}

#[test]
fn historical_duplicate_resolution_preserves_errors_and_nan_rules() -> io::Result<()> {
    use Duplicate::*;
    for compressed in [true, false] {
        for (policy, previous, incoming, expected) in [
            (Block, 4., 5., None),
            (First, 4., 5., Some(4.)),
            (First, f64::NAN, 5., Some(5.)),
            (Last, 4., f64::NAN, Some(4.)),
            (Last, f64::NAN, 5., Some(5.)),
            (Min, 4., 5., Some(4.)),
            (Max, 4., 5., Some(5.)),
            (Sum, 4., 5., Some(9.)),
            (Min, 4., f64::NAN, None),
            (Max, f64::NAN, 5., None),
            (Sum, f64::NAN, f64::NAN, None),
        ] {
            let store = ByteStore::new(1);
            let db = Native::new(&store);
            let options = SeriesOptions {
                compressed: Some(compressed),
                ..Default::default()
            };
            let add =
                |t, value| db.ts_add(b"s", (t, value), &options, Some(policy), SeriesWrite::Add);
            add(1, previous)?;
            add(3, 7.)?;
            add(2, 6.)?;
            let before = store.get_owned(b"s").unwrap();
            let result = add(1, incoming);
            let after = store.get_owned(b"s").unwrap();
            if let Some(value) = expected {
                assert_eq!(result?, 1);
                let rows = TimeSeries::open(&after)?
                    .samples()
                    .collect::<io::Result<Vec<_>>>()?;
                assert_eq!(rows, [(1, value), (2, 6.), (3, 7.)]);
            } else {
                assert!(result.unwrap_err().to_string().contains("DUPLICATE_POLICY"));
                assert_eq!(before, after);
            }
        }
    }
    Ok(())
}
#[test]
fn historical_keep_validates_compressed_tail_before_returning() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let options = SeriesOptions {
        compressed: Some(true),
        ..Default::default()
    };
    for ts in [1, 12, 29] {
        db.ts_add(b"s", (ts, ts as f64), &options, None, SeriesWrite::Add)?;
    }
    let original = store.get_owned(b"s").unwrap();
    let keep = || {
        db.ts_add(
            b"s",
            (1, 9.),
            &options,
            Some(Duplicate::First),
            SeriesWrite::Add,
        )
    };
    assert_eq!(keep()?, 1);
    assert_eq!(store.get_owned(b"s").unwrap(), original);
    let mut series = TimeSeries::open(&original)?;
    let tail = series.chunks.last_mut().unwrap();
    // The header admits three samples but four bits cannot encode the two deltas.
    assert_eq!(tail.count(), 3);
    tail.header[2] = 4;
    let damaged = series.encode()?;
    let reopened = TimeSeries::open(&damaged)?;
    assert_eq!(reopened.samples().next().unwrap()?, (1, 1.));
    assert!(reopened.samples().any(|row| row.is_err()));
    store.put(b"s", &damaged, None)?;
    assert!(keep().is_err());
    assert_eq!(store.get_owned(b"s").unwrap(), damaged);
    Ok(())
}

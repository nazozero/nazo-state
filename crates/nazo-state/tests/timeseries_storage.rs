#![cfg(feature = "timeseries")]

use nazo_state::{
    ByteStore,
    native::{
        Native,
        timeseries::{Duplicate, SeriesOptions, SeriesWrite, TimeSeries},
    },
};
use std::io;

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

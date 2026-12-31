use super::*;
use crate::ByteStore;
use std::time::{Duration, Instant};

#[test]
fn snapshots_preserve_payloads_folding_and_mutation_order() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    assert_eq!(
        db.suggestion_add(b"q", b"Hello", 2., false, Some(b"first"))?,
        1
    );
    assert_eq!(
        db.suggestion_add(b"q", b"help", 3., false, Some(b"p\0q"))?,
        2
    );
    assert_eq!(db.suggestion_add(b"q", b"Hello", 1., true, None)?, 2);
    assert_eq!(db.key_type(b"q")?, "trietype0");
    let query = SuggestionQuery {
        limit: 20,
        ..Default::default()
    };
    db.suggestion_query(b"q", b"HEL", query, |hits| {
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].text, b"help");
        assert_eq!(hits[0].payload, Some(b"p\0q".as_slice()));
        assert_eq!(hits[1].text, b"Hello");
        assert_eq!(hits[1].payload, Some(b"first".as_slice()));
        Ok(())
    })?;
    db.backend()
        .native_expire(b"q", Some(Instant::now() + Duration::from_secs(60)))?;
    assert!(
        db.suggestion_add(b"q", b"bad", f64::NAN, false, None)
            .is_err()
    );
    assert_eq!(db.suggestion_len(b"q")?, 2);
    assert!(db.pttl(b"q")? > 50_000);
    assert!(!db.suggestion_delete(b"q", b"not-present")?);
    let raw = db
        .backend()
        .native_read(b"q", |raw| raw.unwrap().to_vec())?;
    let mut restored = Vec::new();
    visit_suggestions(&raw, |hit| {
        restored.push((
            hit.text.to_vec(),
            hit.payload.map(<[u8]>::to_vec),
            hit.score,
        ));
        Ok(())
    })?;
    let raw = encode_suggestions(
        &restored
            .iter()
            .map(|(text, payload, score)| Suggestion {
                text,
                payload: payload.as_deref(),
                score: *score,
            })
            .collect::<Vec<_>>(),
    )?;
    db.backend().native_put(b"restored", &raw)?;
    for prefix in [b"".as_slice(), b"he", b"hep"] {
        let query = SuggestionQuery {
            fuzzy: true,
            ..query
        };
        let collect = |hits: &[Suggestion<'_>]| {
            Ok(hits
                .iter()
                .map(|h| (h.text.to_vec(), h.payload.map(<[u8]>::to_vec), h.score))
                .collect::<Vec<_>>())
        };
        assert_eq!(
            db.suggestion_query(b"q", prefix, query, collect)?,
            db.suggestion_query(b"restored", prefix, query, collect)?
        );
    }
    assert!(db.suggestion_delete(b"q", b"Hello")?);
    assert!(db.suggestion_delete(b"q", b"help")?);
    assert!(!db.exists(b"q")?);
    Ok(())
}

#[test]
fn unicode_fold_and_bounded_prefix_preserve_reference_behavior() -> io::Result<()> {
    let db = Native::new(ByteStore::new(1));
    for text in ["Straße", "STRASSE", "Σ", "σ", "ς", "İ", "𐐀"] {
        db.suggestion_add(b"q", text.as_bytes(), 1., false, None)?;
    }
    db.suggestion_query(b"q", "σ".as_bytes(), SuggestionQuery::default(), |hits| {
        assert_eq!(hits.len(), 3);
        Ok(())
    })?;
    db.suggestion_query(b"q", b"stras", SuggestionQuery::default(), |hits| {
        assert_eq!(hits.len(), 2);
        Ok(())
    })?;
    assert!(
        db.suggestion_query(b"q", &[b'x'; 101], SuggestionQuery::default(), |_| Ok(()))
            .is_err()
    );
    assert_eq!(db.suggestion_add(b"empty", b"", 1., false, None)?, 0);
    assert!(db.exists(b"empty")?);
    assert!(!db.suggestion_delete(b"empty", b"no")?);
    assert!(!db.exists(b"empty")?);
    db.set(b"string", b"original")?;
    assert!(
        db.suggestion_add(b"string", b"word", f64::NAN, false, None)
            .unwrap_err()
            .to_string()
            .starts_with("WRONGTYPE")
    );
    assert_eq!(db.get(b"string")?.as_deref(), Some(b"original".as_slice()));
    Ok(())
}

#[test]
fn deleting_branching_words_retains_payload_until_branch_collapse() -> io::Result<()> {
    let db = Native::new(ByteStore::new(1));
    let payload = |key: &[u8]| {
        db.suggestion_query(key, b"he", SuggestionQuery::default(), |hits| {
            Ok(hits
                .iter()
                .find(|hit| hit.text == b"he")
                .and_then(|hit| hit.payload.map(<[u8]>::to_vec)))
        })
    };
    for (key, collapse) in [(b"retained".as_slice(), false), (b"collapsed", true)] {
        db.suggestion_add(key, b"he", 20., false, Some(b"original"))?;
        db.suggestion_add(key, b"help", 1., false, None)?;
        db.suggestion_add(key, b"hero", 2., false, None)?;
        assert!(db.suggestion_delete(key, b"he")?);
        assert_eq!(db.suggestion_len(key)?, 2);
        assert_eq!(payload(key)?, None);
        assert!(!db.suggestion_delete(key, b"he")?);
        if collapse {
            assert!(db.suggestion_delete(key, b"hero")?);
        }
        db.suggestion_add(key, b"he", 3., true, None)?;
        assert_eq!(payload(key)?, (!collapse).then(|| b"original".to_vec()));
        // Query scoring boosts exact matches; snapshots expose the stored
        // score, which must start at zero when resurrecting a tombstone.
        db.backend().native_read(key, |raw| {
            visit_suggestions(raw.unwrap(), |hit| {
                if hit.text == b"he" {
                    assert_eq!(hit.score, 3.);
                }
                Ok(())
            })
        })??;
    }
    Ok(())
}

#[test]
fn absent_delete_recomputes_the_compressed_edge_endpoint() -> io::Result<()> {
    let db = Native::new(ByteStore::new(1));
    db.suggestion_add(b"q", b"HELLO", 8., false, None)?;
    db.suggestion_add(b"q", b"HELLO", 2., false, None)?;
    db.suggestion_add(b"q", b"he", -1., false, None)?;
    db.suggestion_add(b"q", b"ac", 2., false, None)?;
    assert!(!db.suggestion_delete(b"q", b"Hello")?);
    db.suggestion_add(b"q", b"HELLO", 2., true, None)?;
    db.suggestion_add(b"q", b"hero", 8., false, None)?;
    db.suggestion_query(
        b"q",
        "Í".as_bytes(),
        SuggestionQuery {
            limit: 20,
            fuzzy: true,
            trim: false,
        },
        |hits| {
            assert_eq!(
                hits.iter().map(|hit| hit.text).collect::<Vec<_>>(),
                [b"hero".as_slice(), b"HELLO", b"ac", b"he"]
            );
            Ok(())
        },
    )
}

#[test]
fn supplementary_runes_round_trip_their_sixteen_bit_encoding() -> io::Result<()> {
    let db = Native::new(ByteStore::new(1));
    db.suggestion_add(
        b"surrogate",
        "\u{1d800}".as_bytes(),
        3.,
        false,
        Some(b"data"),
    )?;
    db.suggestion_query(b"surrogate", b"", SuggestionQuery::default(), |hits| {
        assert_eq!(hits[0].text, &[0xed, 0xa0, 0x80]);
        let restored = encode_suggestions(hits)?;
        visit_suggestions(&restored, |hit| {
            assert_eq!(hit.text, hits[0].text);
            assert_eq!(hit.payload, hits[0].payload);
            Ok(())
        })?;
        Ok(())
    })?;
    db.suggestion_add(b"zero", "\u{10000}".as_bytes(), 3., false, None)?;
    db.suggestion_query(b"zero", b"", SuggestionQuery::default(), |hits| {
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, b"");
        Ok(())
    })
}

#[test]
#[cfg(feature = "key-watch")]
fn suggestion_write_open_notifies_once_per_command() -> io::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let db = Native::new(ByteStore::new(2));
    let notifications = Arc::new(AtomicUsize::new(0));
    let count = notifications.clone();
    let observer: Arc<crate::KeyObserver> = Arc::new(move |key, _| {
        assert_eq!(key, b"q");
        count.fetch_add(1, Ordering::Relaxed);
    });
    db.backend().native_observe_keys(&observer)?;
    assert_eq!(db.suggestion_add(b"q", b"hi", 1., false, None)?, 1);
    assert_eq!(notifications.load(Ordering::Relaxed), 1);
    assert!(
        db.suggestion_add(b"q", b"hi", f64::NAN, false, None)
            .is_err()
    );
    assert_eq!(notifications.load(Ordering::Relaxed), 2);
    assert!(!db.suggestion_delete(b"q", b"bye")?);
    assert_eq!(notifications.load(Ordering::Relaxed), 3);
    assert!(db.suggestion_delete(b"q", b"hi")?);
    assert_eq!(notifications.load(Ordering::Relaxed), 4);
    assert!(!db.suggestion_delete(b"q", b"hi")?);
    assert_eq!(notifications.load(Ordering::Relaxed), 5);
    Ok(())
}

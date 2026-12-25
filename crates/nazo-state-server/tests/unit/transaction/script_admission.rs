use super::script_rows;
use crate::session::Waiters;
use nazo_state::ByteStore;
use std::io;

#[test]
fn script_admission_does_not_translate_storage_errors() {
    let db = ByteStore::new(4);
    let waiters = Waiters::default();
    let message = "-ERR script key exceeds the configured value limit";
    let error = script_rows(&db, 0, &waiters, &[b"key"], false, |_, _query| {
        Err(io::Error::other(message))
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(error.to_string(), message);
    let error = script_rows(&db, 0, &waiters, &[b"key"], false, |_, _query| {
        Err(io::Error::from_raw_os_error(5))
    })
    .unwrap_err();
    assert_eq!(error.raw_os_error(), Some(5));
}

#[cfg(feature = "search")]
#[test]
fn script_admission_preserves_fixed_rows_for_an_empty_search_catalog() {
    use crate::{resp::Args, resp_codec::RespVersion};
    use nazo_state::DatabaseId;
    let db = ByteStore::new(4);
    let waiters = Waiters::default();
    let reply = script_rows(&db, 0, &waiters, &[b"key"], false, |_, query| {
        assert!(
            query.is_none(),
            "empty catalog must not take whole-store scope"
        );
        Ok(b"+OK\r\n".to_vec())
    })
    .unwrap();
    assert_eq!(reply, b"+OK\r\n");
    let catalog = waiters.search.scope(false);
    let mut out = Vec::new();
    catalog
        .run(
            &db,
            DatabaseId(0),
            Args::Borrowed(&[
                b"FT.CREATE",
                b"idx",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"tag",
                b"TAG",
            ]),
            RespVersion::Resp2,
            &mut out,
        )
        .unwrap();
    catalog.finish(&db).unwrap();
    drop(catalog);
    assert_eq!(out, b"+OK\r\n");
    // The queried index need not overlap the declared key's prefix.
    let reply = script_rows(&db, 0, &waiters, &[b"key"], false, |_, query| {
        assert!(
            query.is_some(),
            "a live catalog requires shared search scope"
        );
        Ok(b"+OK\r\n".to_vec())
    })
    .unwrap();
    assert_eq!(reply, b"+OK\r\n");
}

#[cfg(feature = "search")]
#[test]
fn script_public_rows_are_checked_before_index_expansion_and_commit() {
    use crate::{engine::Engine, resp::Args, resp_codec::RespVersion};
    use nazo_state::{Change, DatabaseId, TransactionEdit};
    let db = ByteStore::new(4);
    let waiters = Waiters::default();
    db.put(b"doc:declared", b"old", None).unwrap();
    db.put(b"doc:hidden", b"secret", None).unwrap();
    let scope = waiters.search.scope(false);
    let mut out = Vec::new();
    scope
        .run(
            &db,
            DatabaseId(0),
            Args::Borrowed(&[
                b"FT.CREATE",
                b"idx",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"tag",
                b"TAG",
            ]),
            RespVersion::Resp2,
            &mut out,
        )
        .unwrap();
    scope.finish(&db).unwrap();
    drop(scope);
    assert_eq!(out, b"+OK\r\n");

    let reply = script_rows(
        &db,
        0,
        &waiters,
        &[b"doc:declared"],
        false,
        |staged, query| {
            assert!(query.is_some());
            let unauthorized = |error: io::Error| {
                assert!(
                    error.to_string().contains("undeclared transaction key"),
                    "{error}"
                )
            };
            unauthorized(staged.get(b"doc:hidden", |_| ()).unwrap_err());
            unauthorized(staged.entry(b"doc:hidden", |_| ()).unwrap_err());
            unauthorized(
                staged
                    .update(b"doc:hidden", |_| (Change::set(b"new".to_vec()), ()))
                    .unwrap_err(),
            );
            unauthorized(
                staged
                    .commit_commands(
                        &[b"doc:declared", b"doc:hidden"],
                        |_| -> io::Result<(Vec<TransactionEdit>, ())> {
                            panic!("undeclared command must not execute")
                        },
                    )
                    .unwrap_err(),
            );
            unauthorized(
                staged
                    .indexed_commit(
                        &[b"doc:hidden"],
                        |_| -> io::Result<(Vec<TransactionEdit>, ())> {
                            panic!("undeclared indexed command must not execute")
                        },
                    )
                    .unwrap_err(),
            );
            assert!(
                staged
                    .command_scope(|_| -> io::Result<crate::engine::ScopeEdits<()>> {
                        panic!("public global scope must not execute")
                    })
                    .unwrap_err()
                    .to_string()
                    .contains("declared-row transaction")
            );
            let huge = vec![b'x'; crate::script_budget::SCRIPT_VALUE_BYTES + 1];
            let error = staged
                .update(b"doc:declared", |_| (Change::set(huge), ()))
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            assert!(error.to_string().contains("value exceeds budget"));
            let error = staged
                .commit_commands(&[b"doc:declared"], |_| {
                    Ok((
                        vec![TransactionEdit::Value(Change::set(vec![
                            b'x';
                            crate::script_budget::SCRIPT_VALUE_BYTES
                                + 1
                        ]))],
                        (),
                    ))
                })
                .unwrap_err();
            assert!(error.to_string().contains("value exceeds budget"));
            assert_eq!(
                staged.get(b"doc:declared", |row| row.map(<[u8]>::to_vec))?,
                Some(b"old".to_vec())
            );
            // Previously admitted valid public effects still share the index plan.
            staged.put(b"doc:declared", b"valid", None)?;
            Ok(b"+OK\r\n".to_vec())
        },
    )
    .unwrap();
    assert_eq!(reply, b"+OK\r\n");
    assert_eq!(
        db.get(b"doc:declared", |row| row.map(<[u8]>::to_vec))
            .unwrap(),
        Some(b"valid".to_vec())
    );
    assert_eq!(
        db.get(b"doc:hidden", |row| row.map(<[u8]>::to_vec))
            .unwrap(),
        Some(b"secret".to_vec())
    );
}

#[cfg(feature = "search")]
#[test]
fn script_admission_search_language_commands_use_shared_catalog_scope() {
    use crate::resp::Args;

    for words in [
        &[b"FT.DICTADD".as_slice(), b"d", b"term"][..],
        &[b"FT.DICTDEL".as_slice(), b"d", b"term"][..],
        &[b"FT.DICTDUMP".as_slice(), b"d"][..],
        &[b"FT.SPELLCHECK".as_slice(), b"idx", b"term"][..],
    ] {
        let args = Args::Borrowed(words);
        assert!(super::script_scope_supports(args, words[0]));
        assert!(super::script_requires_scope(args));
    }
}

#[test]
fn fixed_row_admission_and_concrete_limits_have_independent_authorities() -> io::Result<()> {
    use super::AtomicRows;
    use crate::{
        engine::Engine,
        pipeline::{DeclaredKeys, ScopePolicy, Staged},
        resp::Args,
    };
    let keys = [b"a".as_slice(), b"b"];
    let mut rows = AtomicRows::new(&[None, None], std::time::Instant::now());
    // Ordinary native transaction: both locked rows are available and there
    // is no scoped value limit.
    {
        let staged = Staged::new(&keys, &mut rows);
        staged.put(b"b", b"0123456789", None)?;
    }
    // Fixed, caller-neutral scope gets admission from the existing row map.
    // A small numeric limit, independent of Lua constants, rejects reads
    // and edits before publication without adding another declared key list.
    {
        let policy = ScopePolicy {
            declared: None,
            value_bytes: 4,
            scan_work: 2,
            database: 0,
        };
        let staged = Staged::new(&keys, &mut rows).with_scope_policy(&policy);
        assert!(staged.get(b"a", |value| value.is_none())?);
        assert!(
            staged
                .get(b"b", |_| ())
                .unwrap_err()
                .to_string()
                .contains("value limit")
        );
        assert!(staged.put(b"a", b"12345", None).is_err());
        assert!(staged.get_projected(b"outside", |_| ()).is_err());
        staged.put(b"a", b"1234", None)?;
    }
    // A queued command must further restrict the larger native lock set;
    // its resource cap does not by itself authorize all locked keys.
    {
        let args = Args::Borrowed(&[b"EVAL", b"ignored", b"1", b"a"]);
        let policy = ScopePolicy {
            declared: Some(DeclaredKeys::Queued {
                args,
                count: 1,
                database: None,
            }),
            value_bytes: 32,
            scan_work: 8,
            database: 0,
        };
        let staged = Staged::new(&keys, &mut rows).with_scope_policy(&policy);
        assert_eq!(
            staged.get(b"a", |value| value.map(<[u8]>::to_vec))?,
            Some(b"1234".to_vec())
        );
        assert!(
            staged
                .get_projected(b"b", |_| ())
                .unwrap_err()
                .to_string()
                .contains("undeclared")
        );
        assert!(staged.put(b"b", b"forbidden", None).is_err());
    }
    let staged = Staged::new(&keys, &mut rows);
    assert_eq!(
        staged.get(b"b", |value| value.map(<[u8]>::to_vec))?,
        Some(b"0123456789".to_vec())
    );
    Ok(())
}

#[cfg(feature = "search")]
#[test]
fn projected_public_edits_share_scope_authority_before_publication() -> io::Result<()> {
    use super::AtomicRows;
    use crate::{
        engine::Engine,
        pipeline::{DeclaredKeys, ScopePolicy, Staged},
        resp::Args,
    };
    use nazo_state::Change;
    let keys = [b"a".as_slice(), b"b"];
    let mut rows = AtomicRows::new(&[None, None], std::time::Instant::now());
    let args = Args::Borrowed(&[b"EVAL", b"ignored", b"1", b"a"]);
    let policy = ScopePolicy {
        declared: Some(DeclaredKeys::Queued {
            args,
            count: 1,
            database: None,
        }),
        value_bytes: 4,
        scan_work: 2,
        database: 0,
    };
    {
        let staged = Staged::new(&keys, &mut rows).with_scope_policy(&policy);
        let edit = |key: &[u8], value: &[u8]| (key.to_vec(), Change::set(value.to_vec()).into());
        assert!(
            staged
                .index_projection_scope(|_| {
                    Ok((vec![edit(b"a", b"good"), edit(b"b", b"bad")], ()))
                })
                .is_err()
        );
        assert!(staged.get(b"a", |value| value.is_none())?);
        assert!(
            staged
                .index_projection_scope(|_| { Ok((vec![edit(b"a", b"12345")], ())) })
                .is_err()
        );
        assert!(staged.get(b"a", |value| value.is_none())?);
        staged.index_projection_scope(|_| Ok((vec![edit(b"a", b"1234")], ())))?;
    }
    let staged = Staged::new(&keys, &mut rows);
    assert!(staged.get(b"b", |value| value.is_none())?);
    assert_eq!(
        staged.get(b"a", |value| value.map(<[u8]>::to_vec))?,
        Some(b"1234".to_vec())
    );
    Ok(())
}

#[test]
fn ordinary_exec_does_not_initialize_lua_cache() -> io::Result<()> {
    use super::test_support::{command, session};
    use std::sync::LazyLock;
    let db = ByteStore::new(4);
    let waiters = Waiters::default();
    let mut session = session(&waiters);
    let mut out = Vec::new();
    for args in [
        &[b"MULTI".as_slice()][..],
        &[b"SET".as_slice(), b"a", b"7"][..],
        &[b"GET".as_slice(), b"a"][..],
        &[b"EXEC".as_slice()][..],
    ] {
        command(&db, &mut session, &waiters, args, &mut out)?;
    }
    assert_eq!(
        out,
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n+OK\r\n$1\r\n7\r\n"
    );
    assert!(LazyLock::get(&waiters.scripts).is_none());
    out.clear();
    for args in [
        &[b"MULTI".as_slice()][..],
        &[b"EVAL".as_slice(), b"return 7", b"0"][..],
        &[b"EXEC".as_slice()][..],
    ] {
        command(&db, &mut session, &waiters, args, &mut out)?;
    }
    assert_eq!(out, b"+OK\r\n+QUEUED\r\n*1\r\n:7\r\n");
    assert!(LazyLock::get(&waiters.scripts).is_some());
    Ok(())
}

#[test]
fn staged_random_removal_validates_work_and_reply_before_edit() -> io::Result<()> {
    use super::AtomicRows;
    use crate::{
        commands::Adapter,
        engine::Engine,
        pipeline::{ScopePolicy, Staged},
    };
    use nazo_state::native::{Native, SetPopBudget, encode_set_expirations};
    use std::collections::BTreeMap;

    let keys = [b"plain".as_slice(), b"timed"];
    let mut rows = AtomicRows::new(&[None, None], std::time::Instant::now());
    let policy = ScopePolicy {
        declared: None,
        value_bytes: 4096,
        scan_work: 8,
        database: 0,
    };
    let staged = Staged::new(&keys, &mut rows).with_scope_policy(&policy);
    assert!(staged.set_backend().is_none());
    let db = Native::new(Adapter::new(&staged));
    db.sadd(b"plain", &[b"a", b"b", b"c"])?;
    let members = BTreeMap::from([
        (b"a".as_slice(), 1),
        (b"b".as_slice(), 1),
        (b"c".as_slice(), 0),
    ]);
    let nazo_state::Change::Put { value, .. } = encode_set_expirations(&members)? else {
        panic!("nonempty timed set")
    };
    staged.put(b"timed", &value, None)?;
    let limit = || SetPopBudget {
        max_items: 8,
        max_input_bytes: 4096,
        max_work: 2,
        remaining_bytes: 4096,
    };
    for key in keys {
        let before = staged.get(key, |v| v.map(<[u8]>::to_vec))?;
        assert!(
            db.spop_count_bounded(key, 0, |_| panic!("zero selection"), &mut limit())?
                .is_empty()
        );
        for count in [1, 2] {
            let err = db
                .spop_count_bounded(key, count, |_| panic!("must preflight"), &mut limit())
                .unwrap_err();
            assert!(err.to_string().contains("work budget"));
            assert_eq!(staged.get(key, |v| v.map(<[u8]>::to_vec))?, before);
        }
        let mut reply = SetPopBudget {
            max_work: 8,
            remaining_bytes: 0,
            ..limit()
        };
        assert!(
            db.spop_count_bounded(key, 1, |_| 0, &mut reply)
                .unwrap_err()
                .to_string()
                .contains("reply exceeds budget")
        );
        assert_eq!(staged.get(key, |v| v.map(<[u8]>::to_vec))?, before);
        let mut accepted = SetPopBudget {
            max_work: 8,
            ..limit()
        };
        assert_eq!(
            db.spop_count_bounded(key, 1, |_| 0, &mut accepted)?.len(),
            1
        );
        assert_ne!(staged.get(key, |v| v.map(<[u8]>::to_vec))?, before);
    }
    Ok(())
}

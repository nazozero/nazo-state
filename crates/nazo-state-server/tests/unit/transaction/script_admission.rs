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
            assert!(error.to_string().contains("script value exceeds budget"));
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
            assert!(error.to_string().contains("script value exceeds budget"));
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

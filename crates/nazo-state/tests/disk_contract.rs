//! Independent disk ownership, visibility and recovery through the public APIs.
#![cfg(all(feature = "disk", any(unix, windows)))]

#[cfg(feature = "search")]
use nazo_state::native::search::Indexes;
use nazo_state::{
    Change, DecimalI64, DiskStore, TransactionEdit, TypedStore,
    native::{Native, NativeBackend},
};
use std::{
    env, fs,
    io::{self, Seek, SeekFrom, Write},
    path::Path,
    process::{self, Command},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

fn with_dir(name: &str, run: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = env::temp_dir().join(format!("nazo-disk-{name}-{}-{nonce}", process::id()));
    fs::create_dir(&dir)?;
    run(&dir)?;
    fs::remove_dir_all(dir)
}

#[test]
fn native_and_typed_views_reopen_the_same_rows() -> io::Result<()> {
    with_dir("views", |dir| {
        {
            let store = Arc::new(DiskStore::open(dir)?);
            let db = Native::new(store.as_ref());
            let typed = TypedStore::<str, DecimalI64, _>::from_bytes(store.clone());
            typed.set("a", &DecimalI64(40))?;
            assert_eq!(db.incr(b"a", 2)?, 42);
            assert!(!db.persist(b"a")?);
            assert!(db.expire(b"a", 3600)?);
            typed.transaction(["a", "b"], |[a, b]| {
                let a = a.unwrap();
                assert_eq!(a.value, 42);
                assert!(b.is_none());
                Ok((
                    [
                        Change::until(DecimalI64(41), a.expires_at.unwrap()),
                        Change::set(DecimalI64(1)),
                    ],
                    (),
                ))
            })?;
            assert_eq!(db.hset(b"h", b"field", b"before")?, 1);
            assert_eq!(db.hset(b"h", b"field", b"after")?, 0);
            assert!(db.hset(b"a", b"field", b"x").is_err());
            db.mset(&[
                (b"", b""),
                (b"\xff", b"first"),
                (b"\xff", b"\xff\0"),
                (b"old", b"value"),
            ])?;
            assert!(db.expire(b"old", 0)?);
            typed.read_many(&["b", "old", "b"], |rows| {
                assert_eq!(rows.get(0)?, Some(1));
                assert_eq!(rows.get(1)?, None);
                assert_eq!(rows.get(2)?, Some(1));
                Ok(())
            })?;
        }
        let db = Native::new(DiskStore::open(dir)?);
        assert_eq!(
            db.mget(&[b"a", b"b", b"old"])?,
            [Some(b"41".to_vec()), Some(b"1".to_vec()), None]
        );
        assert!(db.pttl(b"a")? > 0);
        assert_eq!(db.get(b"")?, Some(vec![]));
        assert_eq!(db.get(b"\xff")?, Some(vec![255, 0]));
        assert_eq!(db.hget(b"h", b"field")?, Some(b"after".to_vec()));
        Ok(())
    })
}

#[test]
fn rejected_edits_never_reach_the_log() -> io::Result<()> {
    with_dir("rollback", |dir| {
        let typed = TypedStore::<str, DecimalI64, _>::from_bytes(Arc::new(DiskStore::open(dir)?));
        typed.set("n", &DecimalI64(41))?;
        let file = dir.join("state.wal");
        let before = fs::metadata(&file)?.len();
        assert!(
            typed
                .transaction::<2, ()>(["n", "n"], |_| panic!("duplicate"))
                .is_err()
        );
        let error = typed
            .update_field::<1>("n", 0, |field| {
                field[0] = b'9';
                Err(io::ErrorKind::InvalidData.into())
            })
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(
            typed
                .raw()
                .native_transaction(&[b"n", b"missing"], |_| {
                    Ok((
                        vec![Change::Delete.into(), TransactionEdit::Expiration(None)],
                        (),
                    ))
                })
                .is_err()
        );
        assert_eq!(typed.read("n", |v| v)?, Some(41));
        assert_eq!(fs::metadata(file)?.len(), before);
        Ok(())
    })
}

#[test]
fn representation_requires_a_live_row_and_preserves_its_deadline() -> io::Result<()> {
    with_dir("representation", |dir| {
        let store = DiskStore::open_tiered(dir, 4096)?;
        store.put(
            b"k",
            b"old",
            Some(Instant::now() + Duration::from_secs(600)),
        )?;
        let file = dir.join("state.wal");
        let before = fs::metadata(&file)?.len();
        let rewrite = |expires_at| TransactionEdit::Representation {
            value: b"new".to_vec(),
            expires_at,
        };
        for key in [b"k".as_slice(), b"missing"] {
            let error = store.transaction_scope_with_publish(
                |_| Ok((vec![(key.to_vec(), rewrite(None))], ())),
                || panic!("invalid representation published"),
            );
            assert_eq!(error.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
        assert_eq!(fs::metadata(file)?.len(), before);
        let deadline = store.native_transaction(&[b"k"], |rows| {
            let row = rows[0].unwrap();
            assert_eq!(row.value, b"old");
            Ok((vec![rewrite(row.expires_at)], row.expires_at))
        })?;
        assert_eq!(store.expiration(b"k")?, Some(deadline));
        store.native_read(b"k", |v| assert_eq!(v.unwrap(), b"new"))?;
        drop(store);
        DiskStore::open(dir)?.native_entry(b"k", |row| {
            let row = row.unwrap();
            assert_eq!(row.value, b"new");
            assert!(row.expires_at.is_some());
        })
    })
}

#[test]
fn compaction_retains_live_rows_deadlines_and_writer_lock() -> io::Result<()> {
    with_dir("compact", |dir| {
        let file = dir.join("state.wal");
        {
            let store = DiskStore::open(dir)?;
            let db = Native::new(&store);
            let large = vec![1; 65536];
            db.mset(&[(b"key", &large), (b"expired", &large), (b"deleted", &large)])?;
            assert!(db.del(b"deleted")?);
            store.native_transaction(&[b"key", b"expired"], |_| {
                Ok((
                    vec![
                        Change::until(b"live".to_vec(), Instant::now() + Duration::from_secs(3600))
                            .into(),
                        TransactionEdit::Expiration(Some(Instant::now())),
                    ],
                    (),
                ))
            })?;
            store.compact()?;
            assert!(fs::metadata(file)?.len() < large.len() as u64);
            assert!(
                matches!(DiskStore::open(dir), Err(e) if e.kind() == io::ErrorKind::WouldBlock)
            );
            assert_eq!(db.get(b"key")?, Some(b"live".to_vec()));
            db.set(b"tail", b"after")?;
        }
        let db = Native::new(DiskStore::open(dir)?);
        assert_eq!(
            db.mget(&[b"key", b"expired", b"deleted", b"tail"])?,
            [Some(b"live".to_vec()), None, None, Some(b"after".to_vec())]
        );
        assert!(db.pttl(b"key")? > 0);
        Ok(())
    })
}

#[test]
fn torn_last_batch_is_discarded_as_one_unit() -> io::Result<()> {
    with_dir("torn", |dir| {
        let file = dir.join("state.wal");
        let db = Native::new(DiskStore::open(dir)?);
        db.set(b"a", b"one")?;
        let prefix = fs::metadata(&file)?.len();
        db.mset(&[(b"a", b"two"), (b"b", b"three")])?;
        drop(db);
        let bytes = fs::read(&file)?;
        for end in [prefix as usize + 1, bytes.len() - 1] {
            fs::write(&file, &bytes[..end])?;
            let db = Native::new(DiskStore::open(dir)?);
            assert_eq!(db.mget(&[b"a", b"b"])?, [Some(b"one".to_vec()), None]);
            assert_eq!(fs::metadata(&file)?.len(), prefix);
        }
        Ok(())
    })
}

#[test]
fn selected_payload_and_recovery_both_detect_corruption() -> io::Result<()> {
    with_dir("crc", |dir| {
        let file = dir.join("state.wal");
        let store = DiskStore::open(dir)?;
        let db = Native::new(&store);
        db.set(b"a", b"one")?;
        let payload = b"selected-payload";
        db.set(b"b", payload)?;
        let bytes = fs::read(&file)?;
        let pos = bytes
            .windows(payload.len())
            .position(|v| v == payload)
            .unwrap();
        let mut data = fs::File::options().write(true).open(&file)?;
        data.seek(SeekFrom::Start(pos as u64))?;
        data.write_all(&[payload[0] ^ 1])?;
        drop(data);
        assert_eq!(db.get(b"a")?, Some(b"one".to_vec()));
        // Key-only commands stay on the index, even if a value is unreadable.
        let mut live = Vec::new();
        store.visit_live_keys(|key| {
            live.push(key.to_vec());
            Ok(())
        })?;
        live.sort_unstable();
        assert_eq!(live, [b"a", b"b"]);
        let mut scanned = Vec::new();
        let mut cursor = 0;
        loop {
            cursor = store.scan_key_types(cursor, 64, |key, header| {
                assert_eq!(nazo_state::native::value_type(header)?, "string");
                scanned.push(key.to_vec());
                Ok(true)
            })?;
            if cursor == 0 {
                break;
            }
        }
        scanned.sort_unstable();
        assert_eq!(scanned, live);
        assert_eq!(db.get(b"b").unwrap_err().kind(), io::ErrorKind::InvalidData);
        let error = store
            .transaction_scope_with_publish(
                |view| {
                    assert!(view.entry(b"b").is_none());
                    Ok((vec![(b"a".to_vec(), Change::Delete.into())], ()))
                },
                || panic!("corrupt input published"),
            )
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        for (key, expected) in [
            (b"b".as_slice(), io::ErrorKind::InvalidData),
            (b"missing", io::ErrorKind::NotFound),
        ] {
            let error = store
                .transaction_scope_with_publish(
                    |view| {
                        view.entry(key).ok_or(io::ErrorKind::NotFound)?;
                        Ok((vec![], ()))
                    },
                    || panic!("failed lookup published"),
                )
                .unwrap_err();
            assert_eq!(error.kind(), expected);
        }
        assert_eq!(db.get(b"a")?, Some(b"one".to_vec()));
        drop(store);
        assert!(matches!(DiskStore::open(dir), Err(e) if e.kind() == io::ErrorKind::InvalidData));
        assert_eq!(fs::metadata(file)?.len(), bytes.len() as u64);
        Ok(())
    })
}

#[test]
fn acknowledged_batch_survives_process_exit() -> io::Result<()> {
    const CHILD: &str = "NAZO_DISK_EXIT_DIR";
    if let Some(dir) = env::var_os(CHILD) {
        let db = Native::new(DiskStore::open(Path::new(&dir))?);
        db.mset(&[(b"a", b"one"), (b"b", b"two")])?;
        process::exit(75);
    }
    with_dir("exit", |dir| {
        let status = Command::new(env::current_exe()?)
            .args(["--exact", "acknowledged_batch_survives_process_exit"])
            .env(CHILD, dir)
            .status()?;
        assert_eq!(status.code(), Some(75));
        let db = Native::new(DiskStore::open(dir)?);
        assert_eq!(
            db.mget(&[b"a", b"b"])?,
            [Some(b"one".to_vec()), Some(b"two".to_vec())]
        );
        Ok(())
    })
}

#[test]
fn concurrent_transactions_and_reads_observe_complete_pairs() -> io::Result<()> {
    with_dir("threads", |dir| {
        let typed = TypedStore::<str, u64, _>::from_bytes(Arc::new(DiskStore::open(dir)?));
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    for _ in 0..16 {
                        typed
                            .transaction(["a", "b"], |[a, b]| {
                                let n = a.map_or(0, |v| v.value);
                                assert_eq!(n, b.map_or(0, |v| v.value));
                                Ok(([Change::set(n + 1), Change::set(n + 1)], ()))
                            })
                            .unwrap();
                        typed
                            .read_many(&["a", "b"], |rows| {
                                assert_eq!(rows.get(0)?, rows.get(1)?);
                                Ok(())
                            })
                            .unwrap();
                    }
                });
            }
        });
        assert_eq!(typed.read("a", |v| v)?, Some(32));
        Ok(())
    })
}

#[test]
fn store_formats_reject_each_other_without_changing_the_root() -> io::Result<()> {
    use nazo_state::DurableStore;
    for disk in [true, false] {
        with_dir("format", |dir| {
            if disk {
                drop(DiskStore::open(dir)?)
            } else {
                drop(DurableStore::open(dir)?)
            }
            let root = dir.join("state.wal");
            let before = fs::read(&root)?;
            if disk {
                assert!(DurableStore::open(dir).is_err())
            } else {
                assert!(DiskStore::open(dir).is_err())
            }
            assert_eq!(fs::read(root)?, before);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn renewing_a_large_value_only_appends_metadata() -> io::Result<()> {
    with_dir("renew", |dir| {
        let root = dir.join("state.wal");
        let value = vec![7; 128 * 1024];
        {
            let db = Native::new(DiskStore::open(dir)?);
            db.set(b"k", &value)?;
            let size = fs::metadata(&root)?.len();
            assert!(db.expire(b"k", 600)?);
            assert!(db.persist(b"k")?);
            assert!(!db.persist(b"k")?);
            assert!(fs::metadata(root)?.len() - size < 128);
        }
        let db = Native::new(DiskStore::open(dir)?);
        assert_eq!(db.ttl(b"k")?, -1);
        assert_eq!(db.get(b"k")?, Some(value));
        Ok(())
    })
}

#[test]
fn incomplete_compaction_never_supersedes_the_live_file() -> io::Result<()> {
    with_dir("compact-fail", |dir| {
        let store = DiskStore::open(dir)?;
        let db = Native::new(&store);
        db.set(b"a", b"first")?;
        let tmp = dir.join("disk.tmp");
        fs::create_dir(&tmp)?;
        assert!(store.compact().is_err());
        db.set(b"b", b"second")?;
        drop(store);
        fs::remove_dir(&tmp)?;
        fs::write(&tmp, b"unfinished")?;
        let store = DiskStore::open(dir)?;
        store.compact()?;
        let db = Native::new(store);
        assert_eq!(
            db.mget(&[b"a", b"b"])?,
            [Some(b"first".to_vec()), Some(b"second".to_vec())]
        );
        Ok(())
    })
}

#[cfg(feature = "search")]
fn book_count(indexes: &mut Indexes, store: &DiskStore, query: &[u8]) -> io::Result<usize> {
    let (total, _) = indexes.search(store, b"books", query, 0, 10, |previous, visit| {
        store.index_snapshot(previous, visit)
    })?;
    Ok(total)
}

#[cfg(feature = "search")]
#[test]
fn typed_edits_commit_search_projections_with_their_sources() -> io::Result<()> {
    with_dir("typed-search", |dir| {
        {
            let store = Arc::new(DiskStore::open_tiered(dir, 4096)?);
            let db = Native::new(store.as_ref());
            let typed = TypedStore::<str, Vec<u8>, _>::from_bytes(store.clone());
            let mut indexes = Indexes::default();
            indexes.create(
                store.as_ref(),
                b"books",
                b"hash",
                b"book:",
                &[b"title", b"title", b"text"],
            )?;
            db.hset(b"template", b"title", b"green")?;
            let green = store.native_read(b"template", |row| row.unwrap().to_vec())?;
            let offset = green.windows(5).position(|s| s == b"green").unwrap();
            typed.set_owned("book:a", green.clone())?;
            assert_eq!(book_count(&mut indexes, &store, b"green")?, 1);

            let deadline = Instant::now() + Duration::from_secs(60);
            typed.update("book:a", |row| {
                let mut bytes = row.unwrap().value.to_vec();
                bytes[offset..offset + 5].copy_from_slice(b"amber");
                Ok((Change::until(bytes, deadline), ()))
            })?;
            assert_eq!(book_count(&mut indexes, &store, b"green")?, 0);
            assert_eq!(book_count(&mut indexes, &store, b"amber")?, 1);

            let log = dir.join("state.wal");
            let before = fs::metadata(&log)?.len();
            let error = typed
                .update_field::<5>("book:a", offset, |field| {
                    *field = *b"black";
                    Err(io::ErrorKind::WouldBlock.into())
                })
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
            assert_eq!(fs::metadata(&log)?.len(), before);
            assert!(typed.update_field::<5>("book:a", offset, |field| {
                assert_eq!(field, b"amber");
                *field = *b"white";
                Ok(())
            })?);
            assert_eq!(store.expiration(b"book:a")?, Some(Some(deadline)));
            assert_eq!(book_count(&mut indexes, &store, b"amber")?, 0);
            assert_eq!(book_count(&mut indexes, &store, b"white")?, 1);

            typed.transaction(["book:b", "book:a"], |[dest, source]| {
                assert!(dest.is_none());
                assert_eq!(source.unwrap().expires_at, Some(deadline));
                Ok(([Change::set(green), Change::Delete], ()))
            })?;
            assert_eq!(book_count(&mut indexes, &store, b"white")?, 0);
            assert_eq!(book_count(&mut indexes, &store, b"green")?, 1);
        }
        let store = DiskStore::open(dir)?;
        let mut indexes = Indexes::default();
        assert_eq!(book_count(&mut indexes, &store, b"green")?, 1);
        assert_eq!(book_count(&mut indexes, &store, b"white")?, 0);
        assert_eq!(
            Native::new(&store).hget(b"book:b", b"title")?,
            Some(b"green".to_vec())
        );
        Ok(())
    })
}

#[cfg(feature = "search")]
#[test]
fn indexed_edits_survive_compaction_and_mode_changes() -> io::Result<()> {
    use nazo_state::{TypedBackend, native::search::order};

    with_dir("search", |dir| {
        {
            let mut indexes = Indexes::default();
            let store = DiskStore::open_tiered(dir, 4096)?;
            let db = Native::new(&store);
            db.hset(b"book:a", b"title", b"green")?;
            db.hset(b"outside", b"title", b"green")?;
            indexes.create(
                &store,
                b"books",
                b"hash",
                b"book:",
                &[b"title", b"title", b"text"],
            )?;
            db.hset(b"book:b", b"title", b"green")?;
            assert_eq!(book_count(&mut indexes, &store, b"green")?, 2);
            assert_eq!(store.cached_bytes(), 0);
            let deadline = store.native_time_millis() + 60_000;
            db.hfield_expire(b"book:b", &[b"title"], Some(deadline), Default::default())?;
            let mut observed = None;
            indexes.search(&store, b"books", b"green", 0, 10, |previous, visit| {
                store.index_snapshot(previous, &mut |id, row| {
                    if let Some(row) = &row
                        && row.key == b"book:b"
                    {
                        observed = row.field_deadline;
                    }
                    visit(id, row)
                })
            })?;
            assert_eq!(observed, Some(deadline));
            store.compact()?;
            indexes.search(&store, b"books", b"green", 0, 10, |previous, _| {
                store.index_snapshot(previous, &mut |_, _| panic!("unchanged index"))
            })?;
            db.mset(&[(b"book:a", b"text"), (b"book:a", b"last")])?;
            assert_eq!(book_count(&mut indexes, &store, b"green")?, 1);
        }
        let store = DiskStore::open(dir)?;
        assert!(store.native_opaque_search_catalog());
        let db = Native::new(&store);
        db.hset(b"book:b", b"title", b"red")?;
        let mut indexes = Indexes::default();
        assert_eq!(book_count(&mut indexes, &store, b"green")?, 0);
        assert_eq!(book_count(&mut indexes, &store, b"red")?, 1);
        let green = store.native_read(b"outside", |row| row.unwrap().to_vec())?;
        let at = Some(Instant::now() + Duration::from_secs(60));
        store.put(b"book:b", &green, at)?;
        store.put(b"book:c", &green, at)?;
        assert_eq!(book_count(&mut indexes, &store, b"red")?, 0);
        assert_eq!(book_count(&mut indexes, &store, b"green")?, 2);
        assert_eq!(store.expiration(b"book:b")?, Some(at));
        assert_eq!(store.remove_many_borrowed(vec![b"book:b", b"book:b"])?, 1);
        assert!(store.delete_bytes(b"book:c")?);
        // Check before the next query has a chance to reclaim stale postings.
        let removed = [b"book:b".to_vec(), b"book:c".to_vec()];
        store.native_search_scope(|read| {
            assert!(order::collect_garbage(read, &removed, store.native_time_millis())?.is_empty());
            Ok((vec![], ()))
        })?;
        assert_eq!(book_count(&mut indexes, &store, b"green")?, 0);
        Ok(())
    })
}

#[cfg(not(feature = "search"))]
#[test]
fn opening_without_search_preserves_existing_index_ownership() -> io::Result<()> {
    use nazo_state::native::catalog;
    with_dir("search-disabled", |dir| {
        let store = DiskStore::open(dir)?;
        store.put(catalog::SEARCH, b"[[],[],[],1]", None)?;
        drop(store);
        let path = dir.join("state.wal");
        let before = fs::read(&path)?;
        let error = DiskStore::open_tiered(dir, 4096).err().unwrap();
        assert!(catalog::missing_search(&error));
        assert_eq!(fs::read(path)?, before);
        Ok(())
    })
}

#[cfg(feature = "search")]
#[test]
fn scheduled_expiry_removes_the_last_field_and_its_postings() -> io::Result<()> {
    with_dir("expiry-index", |dir| {
        let store = DiskStore::open(dir)?;
        let mut indexes = Indexes::default();
        indexes.create(
            &store,
            b"books",
            b"hash",
            b"book:",
            &[b"title", b"title", b"text"],
        )?;
        let db = Native::new(&store);
        db.hset(b"book:a", b"title", b"green")?;
        assert_eq!(book_count(&mut indexes, &store, b"green")?, 1);
        db.hfield_expire(
            b"book:a",
            &[b"title"],
            Some(store.native_time_millis() + 100),
            Default::default(),
        )?;
        store.sweep()?;
        std::thread::sleep(Duration::from_millis(120));
        store.sweep()?;
        assert!(store.expiration(b"book:a")?.is_none());
        assert_eq!(book_count(&mut indexes, &store, b"green")?, 0);
        drop(store);
        let reopened = DiskStore::open(dir)?;
        assert!(reopened.expiration(b"book:a")?.is_none());
        assert_eq!(book_count(&mut Indexes::default(), &reopened, b"green")?, 0);
        Ok(())
    })
}

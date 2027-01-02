//! Disk index generations preserve WATCH registrations across file replacement.
#![cfg(all(feature = "disk", feature = "key-watch", any(unix, windows)))]

use nazo_state::{
    Change, DiskStore, KeyObserver, KeyPublication, TransactionEdit, native::NativeBackend,
};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use std::{env, fs, io, process, thread};

fn with_store(name: &str, run: impl FnOnce(&DiskStore) -> io::Result<()>) -> io::Result<()> {
    let path = env::temp_dir().join(format!("nazo-watch-{}-{name}", process::id()));
    fs::create_dir(&path)?;
    run(&DiskStore::open_tiered(&path, 4096)?)?;
    fs::remove_dir_all(path)
}

type Events = mpsc::Receiver<(Vec<u8>, KeyPublication)>;

fn listen(store: &DiskStore) -> io::Result<(Arc<KeyObserver>, Events)> {
    let (sender, events) = mpsc::channel();
    let observer: Arc<KeyObserver> = Arc::new(move |key, kind| {
        sender.send((key.to_vec(), kind)).unwrap();
    });
    store.native_observe_keys(&observer)?;
    Ok((observer, events))
}

#[test]
fn publication_and_wakes_follow_generations_across_compaction() -> io::Result<()> {
    with_store("generation", |store| {
        store.native_put(b"k", b"same")?;
        let tokens = store.watch_keys(&[b"k", b"missing", b"k"])?;
        assert_eq!(store.cached_bytes(), 0);
        let (observer, events) = listen(store)?;
        store.observe_keys(&observer)?;
        let (notify, wakes) = mpsc::channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || notify.send(()).unwrap());
        tokens[0].wake_on_change(&wake);
        tokens[2].wake_on_change(&wake);
        store.compact()?;
        store.native_transaction(&[b"k"], |_| Ok((vec![Change::Keep.into()], ())))?;
        let failed = store.native_transaction::<()>(&[b"k"], |_| Err(io::Error::other("reject")));
        assert!(failed.is_err());
        assert!(events.try_recv().is_err());
        assert!(tokens.iter().all(|t| t.unchanged_at(Instant::now())));
        store.native_put(b"k", b"same")?;
        assert_eq!(wakes.try_iter().count(), 1);
        assert!(!tokens[0].unchanged_at(Instant::now()));
        assert!(tokens[1].unchanged_at(Instant::now()));
        assert!(!tokens[2].unchanged_at(Instant::now()));
        store.native_transaction(&[b"missing"], |_| Ok((vec![TransactionEdit::Touch], ())))?;
        assert!(!tokens[1].unchanged_at(Instant::now()));
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [
                (b"k".to_vec(), KeyPublication::Write),
                (b"missing".to_vec(), KeyPublication::Invalidate)
            ]
        );
        drop(observer);
        store.native_put(b"k", b"again")?;
        assert_eq!(events.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        Ok(())
    })
}

#[test]
fn mixed_transaction_publishes_writes_but_not_representation_changes() -> io::Result<()> {
    with_store("representation", |store| {
        store.native_put(b"digest", b"raw")?;
        let keys: &[&[u8]] = &[b"digest", b"other"];
        let tokens = store.watch_keys(keys)?;
        let (_observer, events) = listen(store)?;
        store.native_transaction(keys, |_| {
            Ok((
                vec![
                    TransactionEdit::Representation {
                        value: b"merged".to_vec(),
                        expires_at: None,
                    },
                    Change::set(b"new".to_vec()).into(),
                ],
                (),
            ))
        })?;
        assert!(tokens[0].unchanged_at(Instant::now()));
        assert!(!tokens[1].unchanged_at(Instant::now()));
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [(b"other".to_vec(), KeyPublication::Write)]
        );
        store.native_read(b"digest", |v| assert_eq!(v.unwrap(), b"merged"))
    })
}

#[test]
fn deadlines_invalidate_without_a_sweep_and_renewals_notify() -> io::Result<()> {
    with_store("renewal", |store| {
        store.put(
            b"k",
            b"value",
            Some(Instant::now() + Duration::from_secs(600)),
        )?;
        let tokens = store.watch_keys(&[b"k"])?;
        let token = &tokens[0];
        assert!(token.unchanged_at(Instant::now()));
        assert!(!token.unchanged_at(token.deadline().unwrap()));
        let (_observer, events) = listen(store)?;
        assert!(store.native_expire(b"k", None)?);
        assert!(!token.unchanged_at(Instant::now()));
        assert!(!store.native_expire(b"k", None)?);
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [(b"k".to_vec(), KeyPublication::Write)]
        );
        assert_eq!(store.cached_bytes(), 0);
        Ok(())
    })
}

#[test]
fn expiry_is_published_once_for_lazy_reads_sweeps_and_rewrites() -> io::Result<()> {
    with_store("expiry", |store| {
        let keys: &[&[u8]] = &[b"lazy", b"active", b"absent"];
        let until = store.native_transaction(keys, |_| {
            let at = Instant::now() + Duration::from_millis(25);
            let edits = keys
                .iter()
                .map(|_| Change::until(vec![7], at).into())
                .collect();
            Ok((edits, at))
        })?;
        let (_observer, events) = listen(store)?;
        thread::sleep(until.saturating_duration_since(Instant::now()));
        store.native_read_many(&[b"lazy", b"lazy"], |rows| assert_eq!(rows, [None, None]))?;
        store.transaction_observed_with_publish(
            &[b"lazy", b"active"],
            |_, expired| {
                assert_eq!(expired, 0b10);
                Ok((vec![Change::Keep.into(), Change::Keep.into()], ()))
            },
            || {},
        )?;
        let tokens = store.watch_keys(&[b"lazy", b"absent"])?;
        store.sweep()?;
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [b"lazy".to_vec(), b"absent".to_vec(), b"active".to_vec()]
                .map(|key| (key, KeyPublication::Write))
        );
        let until = store.native_update(b"rewrite", |_| {
            let at = Instant::now() + Duration::from_millis(25);
            (Change::until(vec![9], at), at)
        })?;
        assert_eq!(
            events.try_recv().unwrap(),
            (b"rewrite".to_vec(), KeyPublication::Write)
        );
        thread::sleep(until.saturating_duration_since(Instant::now()));
        store.compact()?;
        store.sweep()?;
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [(b"rewrite".to_vec(), KeyPublication::Write)]
        );
        assert!(tokens.iter().all(|t| t.unchanged_at(Instant::now())));
        store.native_put(b"absent", b"recreated")?;
        assert!(tokens[0].unchanged_at(Instant::now()));
        assert!(!tokens[1].unchanged_at(Instant::now()));
        Ok(())
    })
}

#[test]
fn rejected_or_empty_observations_leave_expiry_for_the_committing_edit() -> io::Result<()> {
    with_store("staged", |store| {
        let until = store.native_update(b"k", |_| {
            let at = Instant::now() + Duration::from_millis(25);
            (Change::until(vec![9], at), at)
        })?;
        let (_observer, events) = listen(store)?;
        thread::sleep(until.saturating_duration_since(Instant::now()));
        let rejected = store.transaction_observed_with_publish::<()>(
            &[b"k"],
            |rows, expired| {
                assert!(rows[0].is_none());
                assert_eq!(expired, 1);
                Err(io::Error::other("rejected"))
            },
            || panic!("rejected callback published"),
        );
        assert!(rejected.is_err());
        store.transaction_scope_with_publish(
            |view| {
                assert!(view.entry(b"k").is_none());
                assert!(view.expired(b"k"));
                Ok((vec![], ()))
            },
            || {},
        )?;
        assert!(events.try_recv().is_err());
        store.transaction_observed_with_publish(
            &[b"k"],
            |_, expired| {
                assert_eq!(expired, 1);
                assert!(events.try_recv().is_err());
                Ok((vec![Change::Delete.into()], ()))
            },
            || {},
        )?;
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [(b"k".to_vec(), KeyPublication::Write)]
        );
        Ok(())
    })
}

//! Exercise the real ordinary-WAL overlap coordinator with an ordered mixture
//! of physical and Native callers. Scheduling does not depend on a sleep.
use super::*;
use crate::native::{
    Native, NativeBackend, admission_test_hook as hook,
    catalog::SEARCH,
    opaque_admission_tests::{CATALOG, Directory, WAIT, document, expired_set, image},
};
use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc,
    thread,
};

#[derive(Clone)]
struct Request {
    native: bool,
    encoded: bool,
    key: &'static [u8],
    value: Vec<u8>,
    reject: bool,
}

impl Request {
    fn native(key: &'static [u8], value: &[u8], reject: bool) -> Self {
        Self {
            native: true,
            encoded: false,
            key,
            value: value.to_vec(),
            reject,
        }
    }

    fn encoded(key: &'static [u8], value: &[u8]) -> Self {
        Self {
            native: true,
            encoded: true,
            key,
            value: value.to_vec(),
            reject: false,
        }
    }

    fn raw(key: &'static [u8], value: &[u8]) -> Self {
        Self {
            native: false,
            encoded: false,
            key,
            value: value.to_vec(),
            reject: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Io,
    Panic,
}

type Outcome = Result<io::Result<()>, Box<dyn Any + Send>>;

fn store(path: &Path) -> io::Result<PersistentStore<true>> {
    let mut store = PersistentStore::<true>::open_with_shards(path, 1)?;
    // Production avoids Sync overlap on memory filesystems. This correctness
    // fixture explicitly selects the existing coordinator regardless of where
    // the test directory lives; it does not replace the WAL or the byte table.
    store.put_lanes = vec![std::sync::OnceLock::new()].into_boxed_slice();
    store.replace_snapshot(image(false))?;
    Ok(store)
}

fn check_spare_slots(journal: &Committer<true>, occupied: usize) {
    let _spare: Vec<_> = (occupied..crate::MAX_WRITE_KEYS)
        .map(|_| journal.try_group_slot().unwrap())
        .collect();
    assert!(journal.try_group_slot().is_none());
}

fn group(
    store: &PersistentStore<true>,
    requests: &[Request],
    activate: bool,
    fault: Fault,
) -> Vec<Outcome> {
    let original = &store.journal;
    let (results, syncs, prefix) = thread::scope(|scope| {
        let (ready_tx, ready_rx) = mpsc::channel();
        let (queued_tx, queued_rx) = mpsc::channel();
        let spawn = |index: usize, resume: Option<mpsc::Receiver<()>>| {
            let request = requests[index].clone();
            let ready = ready_tx.clone();
            let queued = queued_tx.clone();
            scope.spawn(move || {
                let mut hooks: Vec<hook::Hook> = Vec::new();
                if let Some(resume) = resume {
                    hooks.push((
                        hook::Point::BeforePut,
                        Box::new(move || {
                            ready.send(index).unwrap();
                            resume
                                .recv_timeout(WAIT)
                                .expect("Native writer was not released");
                        }),
                    ));
                }
                hooks.push((
                    hook::Point::Queued,
                    Box::new(move || queued.send(index).unwrap()),
                ));
                if index == 0 && fault == Fault::Panic {
                    hooks.push((
                        hook::Point::BeforeAppend,
                        Box::new(|| panic!("opaque queue fixture before append")),
                    ));
                }
                catch_unwind(AssertUnwindSafe(|| {
                    hook::with(hooks, || {
                        if request.encoded {
                            store.native_put(request.key, &request.value)
                        } else if request.native {
                            Native::new(store).set(request.key, &request.value)
                        } else {
                            store.put(request.key, &request.value, None)
                        }
                    })
                }))
            })
        };
        let mut handles: Vec<_> = (0..requests.len()).map(|_| None).collect();
        let mut release: Vec<_> = (0..requests.len()).map(|_| None).collect();
        let mut native_count = 0;
        for (index, request) in requests.iter().enumerate() {
            if request.native {
                let (resume_tx, resume_rx) = mpsc::channel();
                handles[index] = Some(spawn(index, Some(resume_rx)));
                release[index] = Some(resume_tx);
                native_count += 1;
            }
        }
        let mut ready = std::collections::BTreeSet::new();
        for _ in 0..native_count {
            assert!(
                ready.insert(
                    ready_rx
                        .recv_timeout(WAIT)
                        .expect("Native precheck not reached")
                )
            );
        }
        if activate {
            store.replace_snapshot(image(true)).unwrap();
        }
        if requests.iter().any(|request| request.encoded) {
            // Only the added encoded-import oracle uses this control; the
            // original seven admission cases retain their scheduling.
            assert_eq!(
                store.native_sweep_subexpiry(crate::MAX_WRITE_KEYS).unwrap(),
                0
            );
        }
        let held = store.inner.write_table(0).write();
        let before = original.test_sync_count();
        let prefix = original.written_prefix().unwrap();
        // Each callback fires only after the real coordinator owns its frame.
        // Holding the actual shard guard keeps every request in this group.
        for index in 0..requests.len() {
            if let Some(release) = release[index].take() {
                release.send(()).unwrap();
            } else {
                handles[index] = Some(spawn(index, None));
            }
            assert_eq!(
                queued_rx
                    .recv_timeout(WAIT)
                    .expect("put did not enter overlap queue"),
                index
            );
        }
        check_spare_slots(original, requests.len());
        if fault == Fault::Io {
            original.test_fail_writes();
        }
        drop(held);
        let results: Vec<Outcome> = handles
            .into_iter()
            .map(|handle| handle.unwrap().join().unwrap())
            .collect();
        (results, original.test_sync_count() - before, prefix)
    });
    let lane = store.put_lanes[0].get().unwrap();
    let queue = lane.queue.lock();
    assert!(!queue.active);
    assert!(queue.entries.is_empty());
    assert!(!lane.slow.load(Ordering::Acquire));
    drop(queue);
    // Rejections, I/O failure and unwinding all return every admission permit.
    check_spare_slots(original, 0);
    if fault == Fault::None {
        assert!(
            !original.is_failed(),
            "Unsupported is an admission result, not uncertain durability"
        );
        let admitted = requests.iter().filter(|request| !request.reject).count();
        assert_eq!(original.written_prefix().unwrap(), prefix + admitted as u64);
        assert_eq!(
            syncs,
            usize::from(admitted != 0),
            "all admitted requests retain their one shared Sync flush"
        );
        for (request, result) in requests.iter().zip(&results) {
            let result = result.as_ref().expect("unexpected writer panic");
            if request.reject {
                assert_eq!(
                    result.as_ref().unwrap_err().kind(),
                    io::ErrorKind::Unsupported
                );
            } else {
                assert!(
                    result.is_ok(),
                    "physical or legal Native request was rejected: {result:?}"
                );
            }
        }
    } else {
        assert!(
            original.is_failed(),
            "uncertain publication must retain the durability fence"
        );
        for (index, result) in results.iter().enumerate() {
            if index == 0 && fault == Fault::Panic {
                let payload = result
                    .as_ref()
                    .expect_err("leader must unwind at the actual append boundary");
                assert_eq!(
                    payload.downcast_ref::<&str>(),
                    Some(&"opaque queue fixture before append")
                );
            } else {
                assert!(
                    result
                        .as_ref()
                        .expect("only the scheduled leader may panic")
                        .is_err()
                );
            }
        }
    }
    results
}

#[test]
fn opaque_admission_sync_queue_uses_each_accepted_predecessor_and_preserves_raw_writers()
-> io::Result<()> {
    let directory = Directory::new("mixed-overlap");
    {
        let store = store(&directory.0)?;
        let requests = [
            Request::native(b"doc", b"reject first", true),
            Request::raw(b"doc", b"raw string"),
            Request::native(b"doc", b"legal after raw string", false),
            Request::raw(b"doc", &document()),
            Request::native(b"doc", b"reject after raw hash", true),
            Request::raw(b"ordinary", b"raw ordinary"),
            Request::native(b"ordinary", b"native ordinary", false),
        ];
        group(&store, &requests, true, Fault::None);
        assert_eq!(
            store.read(b"doc", |raw| raw.map(<[u8]>::to_vec))?,
            Some(document())
        );
        assert_eq!(Native::new(&store).no_evict(b"doc")?, Some(true));
        assert_eq!(store.ttl(b"doc")?, Some(None));
        assert_eq!(
            store
                .read(b"ordinary", |raw| raw.map(<[u8]>::to_vec))?
                .as_deref(),
            Some(b"native ordinary".as_slice())
        );
    }
    {
        let reopened = PersistentStore::<true>::open_with_shards(&directory.0, 1)?;
        assert_eq!(
            reopened.read(b"doc", |raw| raw.map(<[u8]>::to_vec))?,
            Some(document())
        );
        assert_eq!(Native::new(&reopened).no_evict(b"doc")?, Some(true));
        assert_eq!(
            reopened
                .read(b"ordinary", |raw| raw.map(<[u8]>::to_vec))?
                .as_deref(),
            Some(b"native ordinary".as_slice())
        );
        assert!(reopened.opaque_search_catalog());
        reopened.checkpoint()?;
    }
    let reopened = PersistentStore::<true>::open_with_shards(&directory.0, 1)?;
    assert_eq!(
        reopened.read(b"doc", |raw| raw.map(<[u8]>::to_vec))?,
        Some(document())
    );
    assert_eq!(Native::new(&reopened).no_evict(b"doc")?, Some(true));
    Ok(())
}

#[test]
fn opaque_admission_sync_queue_catalog_put_changes_later_native_admission_in_the_same_group()
-> io::Result<()> {
    let directory = Directory::new("catalog-overlap");
    let store = store(&directory.0)?;
    let requests = [
        Request::native(b"doc", b"legal before catalog", false),
        Request::raw(b"doc", &document()),
        Request::raw(SEARCH, CATALOG),
        Request::native(b"doc", b"reject after catalog", true),
        Request::raw(b"ordinary", b"still legal"),
    ];
    group(&store, &requests, false, Fault::None);
    assert!(store.opaque_search_catalog());
    assert_eq!(
        store.read(b"doc", |raw| raw.map(<[u8]>::to_vec))?,
        Some(document())
    );
    assert_eq!(
        store
            .read(b"ordinary", |raw| raw.map(<[u8]>::to_vec))?
            .as_deref(),
        Some(b"still legal".as_slice())
    );
    Ok(())
}

#[test]
fn opaque_admission_all_rejected_sync_group_writes_nothing_and_keeps_the_lane_usable()
-> io::Result<()> {
    let directory = Directory::new("rejected-overlap");
    let store = store(&directory.0)?;
    group(
        &store,
        &[
            Request::native(b"doc", b"first rejected", true),
            Request::native(b"doc", b"second rejected", true),
        ],
        true,
        Fault::None,
    );
    assert_eq!(
        store.read(b"doc", |raw| raw.map(<[u8]>::to_vec))?,
        Some(document())
    );
    assert!(store.ttl(b"doc")?.flatten().is_some());
    assert_eq!(Native::new(&store).no_evict(b"doc")?, Some(true));
    Native::new(&store).set(b"ordinary", b"ordinary still writable")?;
    group(
        &store,
        &[
            Request::raw(b"doc", b"first"),
            Request::raw(b"doc", b"raw still writable"),
        ],
        false,
        Fault::None,
    );
    assert_eq!(
        store
            .read(b"doc", |raw| raw.map(<[u8]>::to_vec))?
            .as_deref(),
        Some(b"raw still writable".as_slice())
    );
    Ok(())
}

#[test]
fn failed_overlap_reports_the_same_os_error_to_each_writer() -> io::Result<()> {
    for second in [b"first".as_slice(), b"second"] {
        let directory = Directory::new("overlap-os-error");
        let store = store(&directory.0)?;
        let results = group(
            &store,
            &[Request::raw(b"first", b"a"), Request::raw(second, b"b")],
            false,
            Fault::Io,
        );
        let mut errors = results.into_iter().map(|r| r.unwrap().unwrap_err());
        let leader = errors.next().unwrap();
        assert!(leader.raw_os_error().is_some());
        let follower = errors.next().unwrap();
        assert_eq!(follower.kind(), leader.kind());
        assert_eq!(follower.raw_os_error(), leader.raw_os_error());
    }
    Ok(())
}

#[test]
fn failed_overlap_only_completes_pending_replies() {
    let waiters = [Some(Ok(())), None].map(|reply| Waiting {
        put: Put::default(),
        reply: Arc::new(Mutex::new(reply)),
    });
    let error = io::Error::new(io::ErrorKind::InvalidData, "index write failed");
    fail_pending(&waiters, &error);
    fail_pending(&waiters, &io::Error::other("later failure"));
    assert!(waiters[0].reply.lock().take().unwrap().is_ok());
    let failed = waiters[1].reply.lock().take().unwrap().unwrap_err();
    assert_eq!(failed.kind(), error.kind());
    assert_eq!(failed.to_string(), error.to_string());
}

#[test]
fn opaque_admission_mixed_sync_group_still_fences_io_failure_and_unwind() -> io::Result<()> {
    for fault in [Fault::Io, Fault::Panic] {
        let directory = Directory::new("failed-overlap");
        {
            let store = store(&directory.0)?;
            group(
                &store,
                &[
                    Request::native(b"doc", b"rejected leader", true),
                    Request::raw(b"ordinary", b"must not acknowledge"),
                    Request::native(b"ordinary", b"must not acknowledge either", false),
                ],
                true,
                fault,
            );
            assert!(store.read(b"ordinary", |_| ()).is_err());
        }
        let reopened = PersistentStore::<true>::open_with_shards(&directory.0, 1)?;
        assert_eq!(
            reopened.read(b"doc", |raw| raw.map(<[u8]>::to_vec))?,
            Some(document())
        );
        assert_eq!(
            reopened
                .read(b"ordinary", |raw| raw.map(<[u8]>::to_vec))?
                .as_deref(),
            Some(b"original".as_slice())
        );
        assert!(reopened.opaque_search_catalog());
    }
    Ok(())
}

#[test]
fn opaque_admission_sync_queue_keeps_active_subexpiry_for_admitted_encoded_values() -> io::Result<()>
{
    let directory = Directory::new("subexpiry-overlap");
    {
        let store = store(&directory.0)?;
        let encoded = expired_set()?;
        group(
            &store,
            &[
                Request::native(b"ordinary", b"first string", false),
                Request::encoded(b"ordinary", &encoded),
                Request::raw(b"companion", b"same shared flush"),
            ],
            true,
            Fault::None,
        );
        assert_eq!(
            store.read(b"ordinary", |raw| raw.unwrap().to_vec())?,
            encoded
        );
        assert_eq!(store.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 1);
        assert!(store.read(b"ordinary", |raw| raw.is_none())?);
        assert_eq!(
            store
                .read(b"companion", |raw| raw.map(<[u8]>::to_vec))?
                .as_deref(),
            Some(b"same shared flush".as_slice())
        );
    }
    let reopened = PersistentStore::<true>::open_with_shards(&directory.0, 1)?;
    assert!(reopened.read(b"ordinary", |raw| raw.is_none())?);
    assert_eq!(
        reopened.read(b"doc", |raw| raw.map(<[u8]>::to_vec))?,
        Some(document())
    );
    assert_eq!(Native::new(&reopened).no_evict(b"doc")?, Some(true));
    Ok(())
}

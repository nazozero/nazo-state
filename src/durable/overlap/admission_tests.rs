//! Exercise the real ordinary-WAL overlap coordinator with an ordered mixture
//! of physical and Native callers. Scheduling does not depend on a sleep.
use super::*;
use crate::native::{
    Native, admission_test_hook as hook,
    reduced_search_tests::{Directory, SEARCH, WAIT, catalog, document, image as fixture_image},
};
use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc,
    thread,
};

// A legitimate skip-initial-scan image has existing HASH sources but no
// committed postings yet. This separates typed predecessor admission from
// the retained-binding oracles in reduced_search_tests.
fn queue_catalog() -> Vec<u8> {
    let mut value: serde_json::Value = serde_json::from_slice(&catalog()).unwrap();
    value[0][0][1]["options"]["skip_initial_scan"] = serde_json::json!(true);
    serde_json::to_vec(&value).unwrap()
}
fn image(active: bool) -> Vec<crate::SnapshotEntry> {
    let mut rows = fixture_image(false);
    if active {
        rows.push(crate::SnapshotEntry {
            key: SEARCH.to_vec(),
            value: queue_catalog(),
            expires_at: None,
            no_evict: false,
        });
    }
    rows
}

#[derive(Clone)]
struct Request {
    native: bool,
    key: &'static [u8],
    value: Vec<u8>,
    reject: bool,
}

impl Request {
    fn native(key: &'static [u8], value: &[u8], reject: bool) -> Self {
        Self {
            native: true,
            key,
            value: value.to_vec(),
            reject,
        }
    }

    fn raw(key: &'static [u8], value: &[u8]) -> Self {
        Self {
            native: false,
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
    let mut store = PersistentStore::<true>::open_default::<false>(path, 1, false)?;
    assert!(matches!(store.journal, Committer::Original(_)));
    // Production avoids Sync overlap on memory filesystems. This correctness
    // fixture explicitly selects the existing coordinator regardless of where
    // the test directory lives; it does not replace the WAL or the byte table.
    store.put_lanes = vec![std::sync::OnceLock::new()].into_boxed_slice();
    store.replace_snapshot(image(false))?;
    Ok(store)
}

fn group(
    store: &PersistentStore<true>,
    requests: &[Request],
    activate: bool,
    fault: Fault,
) -> Vec<Outcome> {
    let Committer::Original(original) = &store.journal else {
        unreachable!()
    };
    let (results, syncs) = thread::scope(|scope| {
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
                        if request.native {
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
        let held = store.inner.write_table(0).write();
        let before = original.test_sync_count();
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
        if fault == Fault::Io {
            original.test_fail_writes();
        }
        drop(held);
        let results: Vec<Outcome> = handles
            .into_iter()
            .map(|handle| handle.unwrap().join().unwrap())
            .collect();
        (results, original.test_sync_count() - before)
    });
    let lane = store.put_lanes[0].get().unwrap();
    let queue = lane.queue.lock();
    assert!(!queue.active);
    assert_eq!(queue.reserved, 0);
    assert!(queue.entries.is_empty());
    assert!(!lane.slow.load(Ordering::Acquire));
    drop(queue);
    // Rejections, I/O failure and unwinding all return every admission permit.
    let permits: Vec<_> = (0..crate::MAX_WRITE_KEYS)
        .map(|_| original.try_group_slot())
        .collect();
    assert!(permits.iter().all(Option::is_some));
    assert!(original.try_group_slot().is_none());
    drop(permits);
    if fault == Fault::None {
        assert!(
            !original.is_failed(),
            "Unsupported is an admission result, not uncertain durability"
        );
        assert_eq!(
            syncs,
            usize::from(requests.iter().any(|request| !request.reject)),
            "all admitted requests retain their one shared Sync flush"
        );
        for (request, result) in requests.iter().zip(&results) {
            let result = result.as_ref().expect("unexpected writer panic");
            if request.reject {
                let error = match result {
                    Ok(()) => panic!("reduced Search admission accepted protected queued mutation"),
                    Err(error) => error,
                };
                assert_eq!(error.kind(), io::ErrorKind::Unsupported);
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
                    .err()
                    .expect("leader must unwind at the actual append boundary");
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
fn reduced_search_admission_sync_queue_uses_each_accepted_predecessor_and_preserves_raw_writers()
-> io::Result<()> {
    let directory = Directory::new("mixed-overlap");
    {
        let store = store(&directory.0)?;
        let requests = [
            Request::native(b"d:changed", b"reject first", true),
            Request::raw(b"d:changed", b"raw string"),
            Request::native(b"d:changed", b"legal after raw string", false),
            Request::raw(b"d:changed", &document()),
            Request::native(b"d:changed", b"reject after raw hash", true),
            Request::raw(b"ordinary", b"raw ordinary"),
            Request::native(b"ordinary", b"native ordinary", false),
        ];
        group(&store, &requests, true, Fault::None);
        assert_eq!(
            store.read(b"d:changed", |raw| raw.map(<[u8]>::to_vec))?,
            Some(document())
        );
        assert_eq!(Native::new(&store).no_evict(b"d:changed")?, Some(true));
        assert_eq!(store.ttl(b"d:changed")?, Some(None));
        assert_eq!(
            store
                .read(b"ordinary", |raw| raw.map(<[u8]>::to_vec))?
                .as_deref(),
            Some(b"native ordinary".as_slice())
        );
    }
    {
        let reopened = PersistentStore::<true>::open_default::<false>(&directory.0, 1, false)?;
        assert_eq!(
            reopened.read(b"d:changed", |raw| raw.map(<[u8]>::to_vec))?,
            Some(document())
        );
        assert_eq!(Native::new(&reopened).no_evict(b"d:changed")?, Some(true));
        assert_eq!(
            reopened
                .read(b"ordinary", |raw| raw.map(<[u8]>::to_vec))?
                .as_deref(),
            Some(b"native ordinary".as_slice())
        );
        assert_eq!(
            reopened.read(SEARCH, |v| v.map(<[u8]>::to_vec))?,
            Some(queue_catalog())
        );
        reopened.checkpoint()?;
    }
    let reopened = PersistentStore::<true>::open_default::<false>(&directory.0, 1, false)?;
    assert_eq!(
        reopened.read(b"d:changed", |raw| raw.map(<[u8]>::to_vec))?,
        Some(document())
    );
    assert_eq!(Native::new(&reopened).no_evict(b"d:changed")?, Some(true));
    Ok(())
}

#[test]
fn reduced_search_admission_sync_queue_catalog_put_changes_later_native_admission_in_the_same_group()
-> io::Result<()> {
    let directory = Directory::new("catalog-overlap");
    let store = store(&directory.0)?;
    let requests = [
        Request::native(b"d:changed", b"legal before catalog", false),
        Request::raw(b"d:changed", &document()),
        Request::raw(SEARCH, &queue_catalog()),
        Request::native(b"d:changed", b"reject after catalog", true),
        Request::raw(b"ordinary", b"still legal"),
    ];
    group(&store, &requests, false, Fault::None);
    assert_eq!(
        store.read(SEARCH, |v| v.map(<[u8]>::to_vec))?,
        Some(queue_catalog())
    );
    assert_eq!(
        store.read(b"d:changed", |raw| raw.map(<[u8]>::to_vec))?,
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
fn reduced_search_admission_all_rejected_sync_group_writes_nothing_and_keeps_the_lane_usable()
-> io::Result<()> {
    let directory = Directory::new("rejected-overlap");
    let store = store(&directory.0)?;
    group(
        &store,
        &[
            Request::native(b"d:changed", b"first rejected", true),
            Request::native(b"d:changed", b"second rejected", true),
        ],
        true,
        Fault::None,
    );
    assert_eq!(
        store.read(b"d:changed", |raw| raw.map(<[u8]>::to_vec))?,
        Some(document())
    );
    assert!(store.ttl(b"d:changed")?.flatten().is_some());
    assert_eq!(Native::new(&store).no_evict(b"d:changed")?, Some(true));
    Native::new(&store).set(b"ordinary", b"ordinary still writable")?;
    store.put(b"d:changed", b"raw still writable", None)?;
    assert_eq!(
        store
            .read(b"d:changed", |raw| raw.map(<[u8]>::to_vec))?
            .as_deref(),
        Some(b"raw still writable".as_slice())
    );
    Ok(())
}

#[test]
fn reduced_search_admission_mixed_sync_group_still_fences_io_failure_and_unwind() -> io::Result<()>
{
    for fault in [Fault::Io, Fault::Panic] {
        let directory = Directory::new("failed-overlap");
        {
            let store = store(&directory.0)?;
            group(
                &store,
                &[
                    Request::native(b"d:changed", b"rejected leader", true),
                    Request::raw(b"ordinary", b"must not acknowledge"),
                    Request::native(b"ordinary", b"must not acknowledge either", false),
                ],
                true,
                fault,
            );
            assert!(store.read(b"ordinary", |_| ()).is_err());
        }
        let reopened = PersistentStore::<true>::open_default::<false>(&directory.0, 1, false)?;
        assert_eq!(
            reopened.read(b"d:changed", |raw| raw.map(<[u8]>::to_vec))?,
            Some(document())
        );
        assert_eq!(
            reopened
                .read(b"ordinary", |raw| raw.map(<[u8]>::to_vec))?
                .as_deref(),
            Some(b"original".as_slice())
        );
        assert_eq!(
            reopened.read(SEARCH, |v| v.map(<[u8]>::to_vec))?,
            Some(queue_catalog())
        );
    }
    Ok(())
}

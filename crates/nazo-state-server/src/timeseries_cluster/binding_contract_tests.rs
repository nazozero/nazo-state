//! Candidate-only private first-binding contract; not a public-constructor regression.
use super::*;
use crate::engine::Memory;
use std::sync::Barrier;

fn settings(coordinator: &Arc<Coordinator>) -> Arc<Waiters> {
    Arc::new(Waiters {
        timeseries: coordinator.clone(),
        ..Waiters::default()
    })
}
fn source_weak(source: &Arc<Memory>) -> Weak<dyn Executor> {
    Arc::<Memory>::downgrade(source)
}
fn assert_pair(binding: &Binding, source: &Arc<Memory>, settings: &Arc<Waiters>) {
    assert!(Weak::ptr_eq(&binding.source, &source_weak(source)));
    assert!(Weak::ptr_eq(&binding.settings, &Arc::downgrade(settings)));
}
fn execute_arity(binding: &Binding, settings: &Arc<Waiters>, client: &Arc<Record>) {
    let mut auth = Auth::new(client);
    auth.initialize(&settings.acl);
    let reply = Arc::new(Mutex::new(None));
    let bytes = settings.timeseries.bytes.clone();
    let size = 7 + std::mem::size_of::<(usize, usize)>();
    bytes.fetch_add(size, Ordering::AcqRel);
    binding.execute(Task {
        data: b"TS.MGET".to_vec(),
        spans: vec![(0, 7)],
        database: 0,
        version: RespVersion::Resp2,
        auth,
        client: Arc::downgrade(client),
        reply: reply.clone(),
        deadline: Instant::now() + Duration::from_secs(10),
        _budget: Budget {
            bytes: bytes.clone(),
            size,
        },
    });
    assert_eq!(
        reply.lock().unwrap().take().unwrap(),
        b"-ERR wrong number of arguments for 'ts.mget' command\r\n"
    );
    assert_eq!(bytes.load(Ordering::Acquire), 0);
}

#[test]
fn first_successful_private_binding_retains_its_complete_pair() {
    let coordinator = Arc::new(Coordinator::default());
    let first = settings(&coordinator);
    let second = settings(&coordinator);
    let db_first = Arc::new(Memory::new(1));
    let db_second = Arc::new(Memory::new(1));
    bind(&db_first, &first).unwrap();
    let error = bind(&db_second, &second).unwrap_err();
    assert_eq!(
        error.to_string(),
        "time-series query executor already bound"
    );
    let binding = coordinator.binding.get().unwrap();
    assert_pair(binding, &db_first, &first);
    drop(db_second);
    drop(second);
    execute_arity(binding, &first, &Record::new(9101));
    assert!(coordinator.queue.lock().unwrap().is_none());
}

#[test]
fn concurrent_private_aliases_choose_one_complete_pair() {
    // Public runtime/embedded constructors do not share one Coordinator across
    // different Waiters. This test defines the new, deliberately narrower
    // private first-binding contract instead of claiming all old interleavings.
    for id in 0..16 {
        let coordinator = Arc::new(Coordinator::default());
        let first = settings(&coordinator);
        let second = settings(&coordinator);
        let db_first = Arc::new(Memory::new(1));
        let db_second = Arc::new(Memory::new(1));
        let barrier = Barrier::new(3);
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| {
                barrier.wait();
                bind(&db_first, &first)
            });
            let b = scope.spawn(|| {
                barrier.wait();
                bind(&db_second, &second)
            });
            barrier.wait();
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_ne!(a.is_ok(), b.is_ok());
        let binding = coordinator.binding.get().unwrap();
        let client = Record::new(9200 + id);
        match (a, b) {
            (Ok(()), Err(error)) => {
                assert_eq!(
                    error.to_string(),
                    "time-series query executor already bound"
                );
                assert_pair(binding, &db_first, &first);
                drop(db_second);
                drop(second);
                execute_arity(binding, &first, &client);
            }
            (Err(error), Ok(())) => {
                assert_eq!(
                    error.to_string(),
                    "time-series query executor already bound"
                );
                assert_pair(binding, &db_second, &second);
                drop(db_first);
                drop(first);
                execute_arity(binding, &second, &client);
            }
            _ => unreachable!("the preceding assertion requires exactly one successful bind"),
        }
        assert!(coordinator.queue.lock().unwrap().is_none());
    }
}

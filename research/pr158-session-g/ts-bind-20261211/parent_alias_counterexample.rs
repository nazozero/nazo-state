//! Exact-parent-only observation of the former split private binding state.
//! Install as a child module of timeseries_cluster only in the frozen parent.
use super::*;
use crate::engine::Memory;

#[test]
fn parent_can_publish_source_b_while_its_settings_slot_still_names_a() {
    let coordinator = Arc::new(Coordinator::default());
    let a = Arc::new(Waiters {
        timeseries: coordinator.clone(),
        ..Waiters::default()
    });
    let b = Arc::new(Waiters {
        timeseries: coordinator.clone(),
        ..Waiters::default()
    });
    let db_a = Arc::new(Memory::new(1));
    let db_b = Arc::new(Memory::new(1));
    // Exact first settings-write statement of the old bind, then suspend A.
    // B runs the entire original bind; A resumes through the same function.
    assert!(coordinator.settings.set(Arc::downgrade(&a)).is_ok());
    bind(&db_b, &b).unwrap();
    assert_eq!(
        bind(&db_a, &a).unwrap_err().to_string(),
        "time-series query executor already bound"
    );
    assert!(Weak::ptr_eq(
        coordinator.settings.get().unwrap(),
        &Arc::downgrade(&a)
    ));
    drop(db_a);
    drop(a);
    assert!(coordinator.settings.get().unwrap().upgrade().is_none());
    let client = Record::new(9300);
    let mut auth = Auth::new(&client);
    auth.initialize(&b.acl);
    let reply = Arc::new(Mutex::new(None));
    let size = 7 + std::mem::size_of::<(usize, usize)>();
    coordinator.bytes.fetch_add(size, Ordering::AcqRel);
    coordinator.execute.get().unwrap()(Task {
        data: b"TS.MGET".to_vec(),
        spans: vec![(0, 7)],
        database: 0,
        version: RespVersion::Resp2,
        auth,
        client: Arc::downgrade(&client),
        reply: reply.clone(),
        deadline: Instant::now() + Duration::from_secs(10),
        _budget: Budget {
            bytes: coordinator.bytes.clone(),
            size,
        },
    });
    // The original closure independently retained B's Weak settings and runs.
    assert_eq!(
        reply.lock().unwrap().take().unwrap(),
        b"-ERR wrong number of arguments for 'ts.mget' command\r\n"
    );
    assert_eq!(coordinator.bytes.load(Ordering::Acquire), 0);
}

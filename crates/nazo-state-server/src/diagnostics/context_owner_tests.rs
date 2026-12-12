//! Common observations for instance ownership; no candidate field assumptions.
use super::*;
use crate::engine::{Memory, execute_version};
use std::panic::{AssertUnwindSafe, catch_unwind};

fn scope(registry: &Registry, record: &Arc<Record>) -> Scope {
    enter(
        registry,
        record,
        #[cfg(feature = "cluster")]
        &None,
    )
}

fn ping(db: &Memory) {
    let mut reply = Vec::new();
    assert!(
        !execute_version(
            db,
            Args::from_spans(b"PING", &[(0, 4)]),
            &mut reply,
            RespVersion::Resp2,
        )
        .unwrap()
    );
    assert_eq!(reply, b"+PONG\r\n");
}

fn calls(registry: &Registry) -> u64 {
    registry
        .diagnostics
        .info(true, false, false)
        .lines()
        .find_map(|line| {
            line.strip_prefix("cmdstat_ping:calls=")
                .map(|counts| counts.split(',').next().unwrap().parse().unwrap())
        })
        .unwrap_or(0)
}

fn empty_thread_context() {
    assert!(CONTEXT.with_borrow(Option::is_none));
    assert!(ACTIVE.get().is_none());
}

#[test]
fn registered_and_unregistered_records_keep_the_supplied_instance() {
    empty_thread_context();
    let db = Memory::new(2);
    let first = Registry::default();
    let other = Registry::default();
    let registered = Record::new(1);
    let unregistered = Record::new(2);
    first.register(&registered);

    // A Record can be passed to another private instance scope. The supplied
    // Registry remains authoritative, including when a Record has no binding.
    for (registry, record) in [
        (&first, &registered),
        (&other, &registered),
        (&other, &unregistered),
        (&first, &unregistered),
    ] {
        let guard = scope(registry, record);
        ping(&db);
        drop(guard);
        empty_thread_context();
    }
    assert_eq!(calls(&first), 2);
    assert_eq!(calls(&other), 2);
}

#[test]
fn nested_instance_scope_restores_its_owner_after_unwind() {
    empty_thread_context();
    let db = Memory::new(2);
    let first = Registry::default();
    let other = Registry::default();
    let record = Record::new(3);
    first.register(&record);
    let outer = scope(&first, &record);
    ping(&db);
    let failure = catch_unwind(AssertUnwindSafe(|| {
        let _inner = scope(&other, &record);
        ping(&db);
        panic!("context owner unwind control");
    }));
    assert!(failure.is_err());
    ping(&db);
    assert_eq!(calls(&first), 2);
    assert_eq!(calls(&other), 1);
    drop(outer);
    empty_thread_context();
}

#[test]
fn cached_client_scope_observes_instance_reset_and_reconfiguration() {
    let db = Memory::new(2);
    let registry = Registry::default();
    let record = Record::new(4);
    registry.register(&record);
    let guard = scope(&registry, &record);
    ping(&db);
    assert_eq!(calls(&registry), 1);
    registry.diagnostics.reset();
    assert_eq!(calls(&registry), 0);
    let mut options = registry.diagnostics.options();
    options.tracking = false;
    options.off_cpu = false;
    registry.diagnostics.configure(options);
    ping(&db);
    assert_eq!(calls(&registry), 1);
    drop(guard);
    empty_thread_context();
}

#[test]
fn scope_keeps_stats_alive_until_its_real_owners_are_released() {
    let db = Memory::new(2);
    let registry = Registry::default();
    let record = Record::new(5);
    registry.register(&record);
    let stats = Arc::downgrade(&registry.diagnostics);
    let client = Arc::downgrade(&record);
    let guard = scope(&registry, &record);
    drop(registry);
    drop(record);
    ping(&db);
    assert!(
        stats
            .upgrade()
            .unwrap()
            .info(true, false, false)
            .contains("cmdstat_ping:calls=1,")
    );
    assert!(client.upgrade().is_some());
    drop(guard);
    empty_thread_context();
    assert!(client.upgrade().is_none());
    assert!(stats.upgrade().is_none());
}

#[test]
fn registered_monitor_does_not_form_a_statistics_owner_cycle() {
    let registry = Registry::default();
    let record = Record::new(6);
    registry.register(&record);
    assert!(registry.diagnostics.monitors.enable(&record));
    let stats = Arc::downgrade(&registry.diagnostics);
    let client = Arc::downgrade(&record);
    drop(registry);
    drop(record);
    assert!(client.upgrade().is_none());
    assert!(stats.upgrade().is_none());
}

#[test]
fn thread_local_scopes_keep_shared_instance_totals_exact() {
    let db = Memory::new(2);
    let registry = Registry::default();
    let records: Vec<_> = (0..4)
        .map(|id| {
            let record = Record::new(10 + id);
            registry.register(&record);
            record
        })
        .collect();
    std::thread::scope(|threads| {
        for record in &records {
            let db = &db;
            let registry = &registry;
            threads.spawn(move || {
                for _ in 0..64 {
                    let guard = scope(registry, record);
                    ping(db);
                    drop(guard);
                    empty_thread_context();
                }
            });
        }
    });
    assert_eq!(calls(&registry), 256);
}

#[test]
fn report_real_record_layout_and_scoped_statistics_owners() {
    let registry = Registry::default();
    let record = Record::new(20);
    registry.register(&record);
    let before = Arc::strong_count(&registry.diagnostics);
    let guard = scope(&registry, &record);
    let during = Arc::strong_count(&registry.diagnostics);
    drop(guard);
    let after = Arc::strong_count(&registry.diagnostics);
    println!(
        "CONTEXT_OWNER_LAYOUT record={} record_align={} context={} scope={} stats_owners_before={} during={} after={}",
        std::mem::size_of::<Record>(),
        std::mem::align_of::<Record>(),
        std::mem::size_of::<Context>(),
        std::mem::size_of::<Scope>(),
        before,
        during,
        after,
    );
    assert_eq!(before, after);
    empty_thread_context();
}

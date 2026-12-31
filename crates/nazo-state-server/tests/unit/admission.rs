use super::*;
use crate::{database::Database, engine::PersistedView};

fn worker() -> Worker {
    Worker {
        #[cfg(target_os = "linux")]
        tid: 0,
        tx: mpsc::sync_channel(1).0,
        wake: wake_pair().unwrap().0,
        active: Arc::default(),
        last_assigned: 0,
        #[cfg(target_os = "linux")]
        nearby: Vec::new(),
    }
}

#[test]
fn readers_balance_after_a_short_lived_writer_disconnects() {
    let mut workers = [worker(), worker(), worker(), worker()];
    let mut connect = |ordinal| {
        let i = select_worker(&workers, false, |_| true).unwrap();
        workers[i].last_assigned = ordinal;
        let permit = Permit {
            total: Arc::new(AtomicUsize::new(1)),
            worker: None,
        };
        (i, permit.assign(&workers[i].active))
    };
    let (control, _control_permit) = connect(1);
    let (writer, writer_permit) = connect(2);
    assert_eq!((control, writer), (0, 1));
    drop(writer_permit);

    let readers: Vec<_> = (3..=10).map(connect).collect();
    let owners: Vec<_> = readers.iter().map(|&(i, _)| i).collect();
    assert_eq!(owners, [2, 3, 1, 0, 2, 3, 1, 0]);
}

#[test]
fn assignment_age_does_not_override_load_or_locality() {
    let buffered = Database::<PersistedView<false>>::NEEDS_SYNC;
    let sync = Database::<PersistedView<true>>::NEEDS_SYNC;
    let mut workers = [worker(), worker()];
    workers[1].last_assigned = 1;
    let remote = |w: &Worker| std::ptr::eq(w, &workers[0]);
    workers[1].active.store(1, Relaxed);
    assert_eq!(select_worker(&workers, buffered, remote), Some(1));
    assert_eq!(select_worker(&workers, sync, remote), Some(0));
    workers[0].active.store(1, Relaxed);
    assert_eq!(select_worker(&workers, sync, remote), Some(1));
    workers[1].active.store(RESERVED + 1, Relaxed);
    assert_eq!(select_worker(&workers, buffered, remote), Some(0));
}

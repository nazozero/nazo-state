use super::*;

#[test]
fn deferred_tasks_reuse_the_worker_mailbox() {
    prepare(1);
    let pair = FIRST.take().unwrap();
    let retained = std::sync::Arc::clone(&pair.0.retained);
    FIRST.set(Some(pair));
    prepare(1);
    let (sender, mailbox) = FIRST.take().unwrap();
    assert!(std::sync::Arc::ptr_eq(&retained, &sender.retained));

    LANE.set(Some((1, sender)));
    prepare(1);
    assert!(FIRST.take().is_none());
    prepare(2);
    assert!(FIRST.take().is_some());
    drop(mailbox);
    prepare(1);
    assert!(FIRST.take().is_some());
    LANE.take();
}

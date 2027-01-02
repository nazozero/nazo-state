use super::*;

#[test]
fn a_lone_turn_only_inherits_recent_contention() {
    let end = Instant::now();
    let lone = |now| SyncWindow::contended(now, Some(end), 1, false);
    assert!(!SyncWindow::contended(end, None, 1, false));
    assert!(lone(end + Duration::from_micros(199)));
    assert!(!lone(end + Duration::from_micros(200)));
    assert!(!lone(end + Duration::from_secs(1)));
}

#[test]
fn fresh_contention_can_start_a_new_group_after_idle() {
    let end = Instant::now();
    let now = end + Duration::from_secs(1);
    for previous in [None, Some(end)] {
        assert!(SyncWindow::contended(now, previous, 2, false));
        assert!(SyncWindow::contended(now, previous, 1, true));
    }
}

#[test]
fn only_a_cheap_sync_with_spare_workers_can_skip_waiting() {
    let short = Duration::from_micros(20);
    let normal = Duration::from_micros(200);
    let mut window = SyncWindow::new(16);
    assert_eq!(window.duration(2), short);
    window.observe(Duration::from_micros(100));
    assert_eq!(window.duration(2), normal);

    window.observe(Duration::from_micros(19));
    assert_eq!(window.duration(5), short);
    assert_eq!(window.duration(6), Duration::ZERO);
    assert_eq!(window.duration(14), Duration::ZERO);
    assert_eq!(window.duration(15), short);
    window.observe(Duration::from_micros(20));
    assert_eq!(window.duration(14), short);
    for expected in [short, short, normal, normal] {
        window.observe(Duration::from_micros(100));
        assert_eq!(window.duration(2), expected);
    }

    for (cpus, peers) in [(0, 6), (7, 6), (MAX_GROUP + 8, MAX_GROUP as u16)] {
        let mut limited = SyncWindow::new(cpus);
        limited.observe(Duration::ZERO);
        assert_eq!(limited.duration(peers), short);
    }
}

#[test]
fn only_sustained_backlog_extends_a_measured_short_wait() {
    let mut window = SyncWindow::new(16);
    let wait = |w: &SyncWindow, peers| w.batch_window(w.duration(peers), 8);
    assert_eq!(wait(&window, 128), SyncWindow::SHORT);
    window.observe(Duration::from_micros(19));
    assert_eq!(wait(&window, 8), Duration::ZERO);
    assert_eq!(
        window.batch_window(window.duration(128), 7),
        SyncWindow::SHORT
    );
    assert_eq!(window.duration(128), SyncWindow::SHORT);
    assert_eq!(wait(&window, 128), Duration::from_micros(70));
    window.observe(Duration::from_micros(20));
    assert_eq!(wait(&window, 128), SyncWindow::SHORT);
    for _ in 0..3 {
        window.observe(Duration::from_millis(2));
    }
    assert_eq!(wait(&window, 128), Duration::from_micros(200));
}

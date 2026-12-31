use super::*;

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

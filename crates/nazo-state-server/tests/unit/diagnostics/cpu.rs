#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn cpu_sample_has_one_connection_thread_and_fixed_origin() {
    use super::{Sample, Window};
    use std::time::{Duration, Instant};
    let t = Instant::now();
    let mut a = Window::default();
    let mut b = Window::default();
    let sample = |micros| Some(Sample { micros });
    assert_eq!(a.at(t, || sample(1)).unwrap().micros, 1);
    assert_eq!(b.at(t, || sample(4)).unwrap().micros, 4);
    assert_eq!(
        a.at(t + Duration::from_nanos(7_999), || panic!())
            .unwrap()
            .micros,
        1
    );
    let t2 = t + Duration::from_micros(8);
    assert_eq!(a.at(t2, || sample(2)).unwrap().micros, 2);
    assert_eq!(a.at(t, || sample(3)).unwrap().micros, 3);
    std::thread::scope(|s| {
        s.spawn(|| assert_eq!(a.at(t, || sample(6)).unwrap().micros, 6))
            .join()
            .unwrap();
    });
    assert_eq!(a.at(t, || sample(7)).unwrap().micros, 7);
    assert!(a.start(false, t).is_none());
    assert_eq!(a.at(t, || sample(8)).unwrap().micros, 8);
    assert!(a.at(t2, || None).is_none());
    assert_eq!(a.at(t2, || sample(9)).unwrap().micros, 9);
    a.clear();
    assert_eq!(a.at(t2, || sample(10)).unwrap().micros, 10);
}

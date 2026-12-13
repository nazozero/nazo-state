// Only an embedded connection has this window. The server already shares a
// start across a reactor turn. Elapsed latency is always measured per command.
#[derive(Default)]
pub(super) struct Window {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    last: Option<(std::thread::ThreadId, std::time::Instant, Sample)>,
}

impl Window {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(super) fn start(&mut self, enabled: bool) -> Option<Sample> {
        if !enabled {
            self.last = None;
            return None;
        }
        self.at(std::time::Instant::now(), sample)
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn at(&mut self, now: std::time::Instant, read: impl FnOnce() -> Option<Sample>) -> Option<Sample> {
        let owner = std::thread::current().id();
        if let Some((id, at, sample)) = self.last
            && owner == id
            && now.checked_duration_since(at).is_some_and(|age| age < std::time::Duration::from_micros(8))
        {
            return Some(sample);
        }
        let sample = read();
        self.last = sample.map(|s| (owner, now, s));
        sample
    }

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    pub(super) fn start(&mut self, enabled: bool) -> Option<Sample> {
        enabled.then(sample).flatten()
    }
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn cpu_sample_has_one_connection_thread_and_fixed_origin() {
    use std::time::{Duration, Instant};
    let t = Instant::now();
    let mut a = Window::default();
    let mut b = Window::default();
    let sample = |micros| Some(Sample { micros });
    assert_eq!(a.at(t, || sample(1)).unwrap().micros, 1);
    assert_eq!(b.at(t, || sample(4)).unwrap().micros, 4);
    assert_eq!(a.at(t + Duration::from_nanos(7_999), || panic!()).unwrap().micros, 1);
    let t2 = t + Duration::from_micros(8);
    assert_eq!(a.at(t2, || sample(2)).unwrap().micros, 2);
    assert_eq!(a.at(t, || sample(3)).unwrap().micros, 3);
    std::thread::scope(|s| {
        s.spawn(|| assert_eq!(a.at(t, || sample(6)).unwrap().micros, 6)).join().unwrap();
    });
    assert_eq!(a.at(t, || sample(7)).unwrap().micros, 7);
    assert!(a.start(false).is_none());
    assert_eq!(a.at(t, || sample(8)).unwrap().micros, 8);
    assert!(a.at(t2, || None).is_none());
    assert_eq!(a.at(t2, || sample(9)).unwrap().micros, 9);
}

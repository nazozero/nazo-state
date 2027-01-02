use super::*;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

#[test]
fn ready_slots_cross_64bit_boundary_dedup_and_renotify() {
    let mut rs = ReadySlots::default();
    assert!(rs.is_empty());
    let input = [0usize, 63, 64, 65, 127, 128, 255, 256, 513, 64, 0, 513, 128];
    rs.extend(input);
    let mut out = Vec::new();
    rs.take_into(&mut out);
    out.sort_unstable();
    assert_eq!(out, vec![0, 63, 64, 65, 127, 128, 255, 256, 513]);
    assert!(rs.is_empty());

    let bits_cap = rs.bits.capacity();
    for _ in 0..32 {
        rs.extend([0, 63, 64, 128, 513, 64, 513]);
        rs.take_into(&mut out);
        out.sort_unstable();
        assert_eq!(out, vec![0, 63, 64, 128, 513]);
        assert_eq!(rs.bits.capacity(), bits_cap);
    }
}

#[cfg(unix)]
#[test]
fn wake_full_pipe_duplicate_notify_and_rewake() {
    let waiters = Waiters::default();
    let mut delivery = Delivery::new(&waiters);
    let wake = delivery.notifier().unwrap();
    let mut out = Vec::new();

    // Saturate the non-blocking wake pipe until WouldBlock.
    let buf = [1u8; 4096];
    let mut filled = false;
    for _ in 0..1024 {
        match (&wake.writer).write(&buf) {
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                filled = true;
                break;
            }
            Err(e) => panic!("unexpected pipe write error: {e}"),
        }
    }
    assert!(filled, "expected wake pipe to reach WouldBlock");

    wake.ready_iter([3, 65, 3, 129, 65]);
    delivery.take_ready_into(&mut out).unwrap();
    out.sort_unstable();
    assert_eq!(out, vec![3, 65, 129]);

    // After draining, subsequent notification wakes normally.
    wake.ready(42);
    delivery.take_ready_into(&mut out).unwrap();
    assert_eq!(out, vec![42]);
}

#[test]
fn wake_in_process_consecutive_independent_wakeups() {
    let waiters = Waiters::default();
    let mut delivery = Delivery::new(&waiters);
    let wake = delivery.notifier().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<usize>();
    let producer = std::thread::spawn(move || {
        for round in 0..12usize {
            rx.recv().unwrap();
            std::thread::sleep(Duration::from_millis(2));
            wake.ready(round + 10);
        }
    });
    for round in 0..12usize {
        tx.send(round).unwrap();
        let start = Instant::now();
        delivery
            .wait_for_notification(Some(start + Duration::from_secs(2)))
            .unwrap();
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "in-process wakeup round {round} timed out (lost wakeup)"
        );
    }
    producer.join().unwrap();
}

#[test]
fn wake_multi_producer_concurrent_with_blocking_pipe_wait() {
    const PRODUCERS: usize = 4;
    const PER_PRODUCER: usize = 250;
    let waiters = Waiters::default();
    let mut delivery = Delivery::new(&waiters);
    let wake = delivery.notifier().unwrap();
    let start_bar = Arc::new(Barrier::new(PRODUCERS + 1));
    let mut handles = Vec::new();

    for p in 0..PRODUCERS {
        let w = wake.clone();
        let b = start_bar.clone();
        handles.push(std::thread::spawn(move || {
            b.wait();
            for i in 0..PER_PRODUCER {
                w.ready(p * 100 + (i % 70));
                if i % 16 == 0 {
                    std::thread::yield_now();
                }
            }
        }));
    }

    let joiner = std::thread::spawn(move || {
        for h in handles {
            h.join().unwrap();
        }
        wake.ready(999);
    });

    start_bar.wait();
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(
            Instant::now() < deadline,
            "lost wakeup under concurrent producers"
        );
        {
            let (reader, _) = delivery.pipe.as_mut().unwrap();
            reader
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            reader.set_nonblocking(false).unwrap();
            reader
                .read_exact(&mut [0; 1])
                .expect("missing notification byte");
            reader.set_nonblocking(true).unwrap();
            reader.set_read_timeout(None).unwrap();
        }
        delivery.take_ready_into(&mut out).unwrap();
        seen.extend(out.iter().copied());
        if seen.contains(&999) {
            break;
        }
    }
    assert_eq!(seen.len(), PRODUCERS * 70 + 1);
    joiner.join().unwrap();
}

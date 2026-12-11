use super::{Record, Registry};
use std::{sync::atomic::Ordering, time::Duration};

#[test]
fn delayed_clock_samples_preserve_idle_timeout_boundaries() {
    let registry = Registry::default();
    let origin = std::time::Instant::now();
    assert_eq!(registry.tick(origin), 0);
    let client = Record::new(1);
    registry.register(&client);

    assert_eq!(registry.tick(origin + Duration::from_millis(1_200)), 1_200);
    registry.observe(&client);
    assert_eq!(registry.tick(origin + Duration::from_millis(1_199)), 1_199);
    assert_eq!(registry.tick(origin + Duration::from_millis(1_200)), 1_200);
    assert!(!registry.idle_expired(&client, 1));

    // Expiry is strictly after the configured idle duration. A late sample
    // from another reactor must not move this shared boundary backwards.
    registry.tick(origin + Duration::from_millis(2_200));
    assert!(!registry.idle_expired(&client, 1));
    registry.tick(origin + Duration::from_millis(2_201));
    assert!(registry.idle_expired(&client, 1));
    assert_eq!(registry.tick(origin), 0);
    assert!(registry.idle_expired(&client, 1));

    registry.observe(&client);
    assert!(!registry.idle_expired(&client, 1));
    registry.tick(origin + Duration::from_millis(3_202));
    assert!(registry.idle_expired(&client, 1));
    client.waiting.store(true, Ordering::Release);
    assert!(!registry.idle_expired(&client, 1));
    client.waiting.store(false, Ordering::Release);
    assert!(registry.idle_expired(&client, 1));
    assert!(!registry.idle_expired(&client, 0));
}

#[test]
fn concurrent_clock_samples_keep_the_newest_client_observation() {
    let registry = Registry::default();
    let origin = std::time::Instant::now();
    registry.tick(origin);
    let client = Record::new(2);
    registry.register(&client);

    const SAMPLES: u64 = 4_096;
    std::thread::scope(|scope| {
        for worker in 0..4 {
            let registry = &registry;
            scope.spawn(move || {
                let observed = Record::new(100 + worker as i64);
                registry.register(&observed);
                // The permutation includes the complete range for each
                // producer, with different order and a deliberately old tail.
                for sample in 0..SAMPLES {
                    let millis = (sample * 17 + worker * 29) % SAMPLES + 1;
                    assert_eq!(
                        registry.tick(origin + Duration::from_millis(millis)),
                        millis
                    );
                    registry.observe(&observed);
                    assert!(observed.seen.load(Ordering::Relaxed) >= millis);
                }
                assert_eq!(registry.tick(origin), 0);
            });
        }
    });

    registry.observe(&client);
    registry.tick(origin + Duration::from_millis(SAMPLES + 1_000));
    assert!(!registry.idle_expired(&client, 1));
    registry.tick(origin + Duration::from_millis(SAMPLES + 1_001));
    assert!(registry.idle_expired(&client, 1));
    registry.observe(&client);
    assert!(!registry.idle_expired(&client, 1));
}

use super::*;

#[test]
fn native_shard_queue_keeps_an_absolute_deadline_without_growing_the_key_plan() {
    assert_eq!(size_of::<Keys>(), 2 * size_of::<usize>());
    let words = [
        b"TS._LOCAL".as_slice(),
        b"1",
        b"5000",
        b"TS.QUERYINDEX",
        b"x=y",
    ];
    let mut data = Vec::new();
    let spans: Vec<_> = words
        .into_iter()
        .map(|word| {
            let start = data.len();
            data.extend_from_slice(word);
            (start, data.len())
        })
        .collect();
    let before = Instant::now();
    let Keys::TimeseriesLocal(deadline) = plan(Args::from_spans(&data, &spans)).unwrap() else {
        panic!("native shard command did not retain its queue deadline");
    };
    assert!(*deadline >= before + std::time::Duration::from_secs(5));
    assert!(*deadline <= Instant::now() + std::time::Duration::from_secs(5));
}

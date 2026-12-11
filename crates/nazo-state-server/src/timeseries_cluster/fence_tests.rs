//! Shared assertion for the cluster persistence-failure fixture. The fixture
//! owns the failure injection; this module checks actual TS execution paths.
use super::*;

fn with_args<R>(words: &[&[u8]], run: impl FnOnce(Args<'_>) -> R) -> R {
    let mut data = Vec::new();
    let spans: Vec<_> = words
        .iter()
        .map(|word| {
            let start = data.len();
            data.extend_from_slice(word);
            (start, data.len())
        })
        .collect();
    run(Args::from_spans(&data, &spans))
}

pub(crate) fn assert_fenced(store: &impl Engine, waiters: &Waiters) {
    let cluster = waiters.cluster.as_ref().expect("cluster fixture");
    let coordinator = &waiters.timeseries;
    let _ = coordinator.cluster.set(Arc::downgrade(cluster));
    let previous = coordinator.source.lock().unwrap().clone();
    let database = crate::database::Database::new(store, 0).with_waiters(waiters);
    let expected = format!("{}\r\n", crate::cluster::CLUSTER_DOWN).into_bytes();
    let client = crate::client::Record::new(-1);
    for source in [
        Source::Automatic(None),
        Source::Explicit(Topology {
            own: "local".to_owned(),
            shards: Vec::new(),
        }),
    ] {
        *coordinator.source.lock().unwrap() = source;
        assert!(coordinator.topology().is_err());
        for operation in [
            vec![b"TS.QUERYINDEX".as_slice(), b"site=fixture"],
            vec![b"TS.MGET".as_slice(), b"LATEST", b"FILTER", b"site=fixture"],
            vec![
                b"TS.MRANGE".as_slice(),
                b"-",
                b"+",
                b"LATEST",
                b"FILTER",
                b"site=fixture",
            ],
        ] {
            with_args(&operation, |args| {
                let mut out = Vec::new();
                crate::commands::timeseries::multi_query(
                    &database,
                    args,
                    &mut out,
                    RespVersion::Resp2,
                )
                .unwrap();
                assert_eq!(out, expected);
                let error = coordinator
                    .dispatch(0, RespVersion::Resp2, args, Auth::default(), &client)
                    .err()
                    .expect("fenced admission");
                assert_eq!(
                    error.to_string(),
                    crate::cluster::CLUSTER_DOWN.trim_start_matches('-')
                );
            });
            let mut envelope = vec![native::LOCAL, b"1".as_slice(), b"5000"];
            envelope.extend(operation);
            with_args(&envelope, |args| {
                let mut out = Vec::new();
                native::execute(&database, args, &mut out).unwrap();
                assert_eq!(out, expected);
            });
        }
    }
    *coordinator.source.lock().unwrap() = previous;
}

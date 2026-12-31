//! Exercise the existing Cluster publication-failure fixtures through the
//! TimeSeries query and asynchronous-admission entries. No network worker is
//! installed by these fixtures; rejected admission must precede queue creation.
use super::*;
use crate::engine::Engine;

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

pub(crate) fn assert_routes(store: &impl Engine, waiters: &mut Waiters, fenced: bool) {
    let (previous_cluster, counts) = {
        let cluster = waiters.cluster.as_ref().expect("cluster fixture");
        let counts = (Arc::strong_count(cluster), Arc::weak_count(cluster));
        let coordinator = Arc::get_mut(&mut waiters.timeseries).expect("exclusive fixture owner");
        let previous = coordinator.cluster.take();
        if let Some(bound) = previous.as_ref().and_then(Weak::upgrade) {
            assert!(Arc::ptr_eq(&bound, cluster));
        }
        assert!(coordinator.cluster.set(Arc::downgrade(cluster)).is_ok());
        (previous, counts)
    };
    {
        let coordinator = &waiters.timeseries;
        let previous = coordinator.source.lock().unwrap().clone();
        let database = crate::database::Database::new(store, 0).with_waiters(waiters);
        let expected = if fenced {
            format!("{}\r\n", crate::cluster::CLUSTER_DOWN).into_bytes()
        } else {
            b"*0\r\n".to_vec()
        };
        let client = crate::client::Record::new(-1);
        // The explicit local source comes first: the uncorrected parent fails its
        // observable admission assertion without connecting to fixture addresses.
        for source in [
            Source::Explicit(Topology {
                own: "local".to_owned(),
                shards: Vec::new(),
            }),
            Source::Automatic(None),
        ] {
            *coordinator.source.lock().unwrap() = source;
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
                    let admitted =
                        coordinator.dispatch(0, RespVersion::Resp2, args, Auth::default(), &client);
                    if fenced {
                        let Err(error) = admitted else {
                            panic!("fenced TimeSeries admission must fail before queueing");
                        };
                        assert_eq!(
                            error.to_string(),
                            crate::cluster::CLUSTER_DOWN.trim_start_matches('-'),
                        );
                    } else {
                        assert!(matches!(admitted.unwrap(), Dispatch::Local));
                    }
                    let mut out = Vec::new();
                    crate::commands::timeseries::multi_query(
                        &database,
                        args,
                        &mut out,
                        RespVersion::Resp2,
                    )
                    .unwrap();
                    assert_eq!(out, expected);
                });
            }
        }
        *coordinator.source.lock().unwrap() = previous;
    }
    let coordinator = Arc::get_mut(&mut waiters.timeseries).expect("exclusive fixture owner");
    drop(
        coordinator
            .cluster
            .take()
            .expect("temporary fixture binding"),
    );
    if let Some(previous) = previous_cluster {
        assert!(coordinator.cluster.set(previous).is_ok());
    }
    let cluster = waiters.cluster.as_ref().expect("cluster fixture");
    assert_eq!(
        (Arc::strong_count(cluster), Arc::weak_count(cluster)),
        counts,
        "the query assertions must return the fixture's Cluster ownership",
    );
}

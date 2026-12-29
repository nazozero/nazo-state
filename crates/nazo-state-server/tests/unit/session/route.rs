use super::{Route, classify};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn routes_agree_with_runtime_handler_admission() {
    let mut names = BTreeSet::new();
    for json in [
        include_str!(concat!(env!("OUT_DIR"), "/command_catalog.json")),
        #[cfg(feature = "sentinel")]
        include_str!("../../../src/sentinel/catalog.json"),
    ] {
        let catalog: BTreeMap<String, serde_json::Value> = serde_json::from_str(json).unwrap();
        for name in catalog.keys() {
            names.insert(name.split('|').next().unwrap().to_owned());
        }
    }
    #[cfg(all(feature = "search", feature = "cluster"))]
    names.extend(["_FT._LOCAL".to_owned(), "_FT._QUERY".to_owned()]);
    for name in names {
        let mixed: Vec<_> = name
            .bytes()
            .enumerate()
            .map(|(i, b)| {
                if i % 2 == 0 {
                    b.to_ascii_lowercase()
                } else {
                    b.to_ascii_uppercase()
                }
            })
            .collect();
        let upper = name.as_bytes().to_ascii_uppercase();
        for verb in [name.as_bytes(), upper.as_slice(), mixed.as_slice()] {
            let route = classify(verb);
            assert_eq!(
                route == Route::Persistence,
                crate::persistence::is_command(verb),
                "persistence {verb:?}"
            );
            assert_eq!(
                route == Route::Transfer,
                crate::transfer::handles(verb),
                "transfer {verb:?}"
            );

            #[cfg(feature = "timeseries")]
            assert_eq!(
                route == Route::TimeseriesQuery,
                matches!(
                    upper.as_slice(),
                    b"TS.MGET"
                        | b"TS.MRANGE"
                        | b"TS.MREVRANGE"
                        | b"TS.QUERYINDEX"
                        | b"TS.QUERYLABELS"
                ),
                "time series {verb:?}"
            );
            #[cfg(feature = "search")]
            {
                assert_eq!(
                    crate::search::is_command(verb),
                    (upper.starts_with(b"FT.") && !upper.starts_with(b"FT.SUG"))
                        || matches!(upper.as_slice(), b"_FT.CONFIG" | b"_FT.DEBUG"),
                    "{name}"
                );
                let search = crate::search::is_command(verb);
                #[cfg(feature = "cluster")]
                let search = search || crate::search_cluster::command(verb);
                assert_eq!(route == Route::Search, search, "search {verb:?}");
            }
            assert_eq!(
                route == Route::BlockingList,
                matches!(
                    upper.as_slice(),
                    b"BLPOP"
                        | b"BRPOP"
                        | b"LMPOP"
                        | b"BLMPOP"
                        | b"LMOVE"
                        | b"BLMOVE"
                        | b"LMOVEM"
                        | b"BLMOVEM"
                        | b"RPOPLPUSH"
                        | b"BRPOPLPUSH"
                        | b"BZPOPMIN"
                        | b"BZPOPMAX"
                        | b"BZMPOP"
                        | b"BZMOVE"
                ),
                "{name}"
            );
            assert_eq!(
                matches!(route, Route::Blocking | Route::BlockingList),
                super::blocking_list_word(&upper)
                    || crate::acknowledgement::is_wait(verb)
                    || [
                        b"XREAD".as_slice(),
                        b"XREADGROUP",
                        #[cfg(feature = "timeseries")]
                        b"TS.READ",
                    ]
                    .iter()
                    .any(|name| verb.eq_ignore_ascii_case(name)),
                "blocking {verb:?}"
            );
            #[cfg(all(feature = "search", feature = "cluster"))]
            assert_eq!(
                route == Route::LocalQuery,
                verb.eq_ignore_ascii_case(crate::search_cluster::query::LOCAL),
                "internal search {verb:?}"
            );
        }
    }
}

#[test]
fn unknown_binary_words_never_alias_connection_controls() {
    for name in [
        b"CLIENT".as_slice(),
        b"ACL",
        b"MULTI",
        b"_FT._LOCAL",
        b"_FT._QUERY",
        b"TIMESERIES.REFRESHCLUSTER",
    ] {
        let mut unknown = name.to_vec();
        unknown.push(0);
        assert_eq!(classify(&unknown), Route::Native);
        unknown.pop();
        unknown[0] |= 128;
        assert_eq!(classify(&unknown), Route::Native);
    }
    assert_eq!(classify(&[]), Route::Native);
    assert_eq!(classify(&[b'A'; 4096]), Route::Native);
}

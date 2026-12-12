//! Connection/control routing is separate from native data dispatch. Classify
//! only the command word; keys, values and optional features are not consulted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Route {
    Native,
    Transaction,
    Connection,
    Client,
    Controls,
    Acl,
    Role,
    #[cfg(feature = "replication")]
    Follower,
    Info,
    #[cfg(feature = "sentinel")]
    Sentinel,
    Config,
    Persistence,
    Debug,
    Diagnostics,
    Himport,
    Transfer,
    #[cfg(feature = "lua")]
    Script,
    #[cfg(feature = "search")]
    Search,
    #[cfg(all(feature = "search", feature = "cluster"))]
    LocalCatalog,
    #[cfg(all(feature = "search", feature = "cluster"))]
    LocalQuery,
    #[cfg(all(feature = "search", feature = "cluster"))]
    SearchInfo,
    #[cfg(all(feature = "search", feature = "cluster"))]
    SearchRefresh,
    #[cfg(feature = "timeseries")]
    TimeseriesTopology,
    #[cfg(feature = "timeseries")]
    TimeseriesQuery,
    Blocking,
    Shutdown,
    #[cfg(feature = "replication")]
    Failover,
}

#[inline]
pub(super) fn classify(verb: &[u8]) -> Route {
    // ACL is the only control word shorter than four bytes. This structural
    // bound also avoids copying ordinary short native commands.
    if verb.len() < 4 {
        return if verb.eq_ignore_ascii_case(b"ACL") {
            Route::Acl
        } else {
            Route::Native
        };
    }
    // Every control word below fits here. Longer or binary unknown names keep
    // the engine's ordinary unknown-command reply without allocating a copy.
    let mut buffer = [0; 32];
    let Some(name) = buffer.get_mut(..verb.len()) else {
        return Route::Native;
    };
    name.copy_from_slice(verb);
    name.make_ascii_uppercase();
    classify_canonical(name)
}

/// Classify a complete uppercase command word supplied by immutable metadata.
#[inline]
pub(super) fn classify_canonical(name: &[u8]) -> Route {
    if name.len() < 4 {
        return if name == b"ACL" {
            Route::Acl
        } else {
            Route::Native
        };
    }
    if name.len() > 32 {
        return Route::Native;
    }
    match name {
        b"MULTI" | b"EXEC" | b"DISCARD" | b"WATCH" | b"UNWATCH" => Route::Transaction,
        b"PING" | b"QUIT" | b"RESET" | b"MONITOR" | b"SELECT" | b"SUBSCRIBE" | b"PSUBSCRIBE"
        | b"SSUBSCRIBE" | b"UNSUBSCRIBE" | b"PUNSUBSCRIBE" | b"SUNSUBSCRIBE" | b"PUBSUB"
        | b"PUBLISH" | b"SPUBLISH" => Route::Connection,
        b"CLIENT" => Route::Client,
        b"AUTH" | b"HELLO" => Route::Controls,
        #[cfg(feature = "cluster")]
        b"ASKING" | b"READONLY" | b"READWRITE" | b"CLUSTER" => Route::Controls,
        #[cfg(feature = "replication")]
        b"REPLCONF" => Route::Controls,
        b"ROLE" => Route::Role,
        #[cfg(feature = "replication")]
        b"REPLICAOF" | b"SLAVEOF" => Route::Follower,
        b"INFO" => Route::Info,
        #[cfg(feature = "sentinel")]
        b"SENTINEL" => Route::Sentinel,
        b"CONFIG" => Route::Config,
        b"SAVE" | b"BGSAVE" | b"BGREWRITEAOF" | b"LASTSAVE" | b"BACKUP" | b"MODULE" => {
            Route::Persistence
        }
        b"DEBUG" => Route::Debug,
        b"SLOWLOG" | b"LATENCY" | b"HOTKEYS" => Route::Diagnostics,
        b"HIMPORT" => Route::Himport,
        b"RENAME" | b"RENAMENX" | b"COPY" | b"MOVE" => Route::Transfer,
        #[cfg(feature = "lua")]
        b"EVAL" | b"EVALSHA" | b"EVAL_RO" | b"EVALSHA_RO" | b"SCRIPT" | b"FUNCTION" | b"FCALL"
        | b"FCALL_RO" => Route::Script,
        #[cfg(all(feature = "search", feature = "cluster"))]
        b"_FT._LOCAL" => Route::LocalCatalog,
        #[cfg(all(feature = "search", feature = "cluster"))]
        b"_FT._QUERY" => Route::LocalQuery,
        #[cfg(feature = "search")]
        b"FT.CREATE" | b"FT.CONFIG" | b"_FT.CONFIG" | b"_FT.DEBUG" | b"FT._CREATEIFNX"
        | b"FT._ALTERIFNX" | b"FT._DROPINDEXIFX" | b"FT._DROPIFX" | b"FT._ALIASADDIFNX"
        | b"FT._ALIASDELIFX" | b"FT.DROP" | b"FT.DROPINDEX" | b"FT._LIST" | b"FT.SEARCH"
        | b"FT.EXPLAIN" | b"FT.EXPLAINCLI" | b"FT.PROFILE" | b"FT.AGGREGATE" | b"FT.HYBRID"
        | b"FT.CURSOR" | b"FT.DICTADD" | b"FT.DICTDEL" | b"FT.DICTDUMP" | b"FT.SYNUPDATE"
        | b"FT.SYNADD" | b"FT.GET" | b"FT.ADD" | b"FT.SAFEADD" | b"FT.MGET" | b"FT.DEL"
        | b"FT.SYNDUMP" | b"FT.SPELLCHECK" | b"FT.ALIASADD" | b"FT.ALIASDEL"
        | b"FT.ALIASUPDATE" | b"FT.ALIASLIST" | b"FT.TAGVALS" | b"FT.INFO" | b"FT.ALTER" => {
            Route::Search
        }
        #[cfg(all(feature = "search", feature = "cluster"))]
        b"SEARCH.CLUSTERINFO" => Route::SearchInfo,
        #[cfg(all(feature = "search", feature = "cluster"))]
        b"SEARCH.CLUSTERREFRESH" => Route::SearchRefresh,
        #[cfg(feature = "timeseries")]
        b"TIMESERIES.REFRESHCLUSTER" | b"TIMESERIES.CLUSTERSET" => Route::TimeseriesTopology,
        #[cfg(feature = "timeseries")]
        b"TS.QUERYINDEX" | b"TS.QUERYLABELS" | b"TS.MGET" | b"TS.MRANGE" | b"TS.MREVRANGE" => {
            Route::TimeseriesQuery
        }
        #[cfg(feature = "timeseries")]
        b"TS.READ" => Route::Blocking,
        b"WAIT" | b"WAITAOF" | b"XREAD" | b"XREADGROUP" | b"BLPOP" | b"BRPOP" | b"LMPOP"
        | b"BLMPOP" | b"LMOVE" | b"BLMOVE" | b"LMOVEM" | b"BLMOVEM" | b"RPOPLPUSH"
        | b"BRPOPLPUSH" | b"BZPOPMIN" | b"BZPOPMAX" | b"BZMPOP" | b"BZMOVE" => Route::Blocking,
        b"SHUTDOWN" => Route::Shutdown,
        #[cfg(feature = "replication")]
        b"FAILOVER" => Route::Failover,
        _ => Route::Native,
    }
}

#[cfg(test)]
mod tests {
    use super::{Route, classify, classify_canonical};
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn routes_agree_with_runtime_handler_admission() {
        let mut names = BTreeSet::new();
        for json in [
            include_str!(concat!(env!("OUT_DIR"), "/command_catalog.json")),
            #[cfg(feature = "sentinel")]
            include_str!("../sentinel/catalog.json"),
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
                assert_eq!(classify_canonical(&upper), route, "canonical {verb:?}");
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
                #[cfg(feature = "lua")]
                assert_eq!(
                    route == Route::Script,
                    crate::script::invoked(verb),
                    "script {verb:?}"
                );
                #[cfg(feature = "timeseries")]
                assert_eq!(
                    route == Route::TimeseriesQuery,
                    crate::timeseries_cluster::query(verb),
                    "time series {verb:?}"
                );
                #[cfg(feature = "search")]
                {
                    let search = crate::search::is_command(verb);
                    #[cfg(feature = "cluster")]
                    let search = search || crate::search_cluster::command(verb);
                    assert_eq!(route == Route::Search, search, "search {verb:?}");
                }
                assert_eq!(
                    route == Route::Blocking,
                    crate::blocking_list::is_command(verb)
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
            assert_eq!(classify_canonical(&unknown), Route::Native);
            unknown.pop();
            unknown[0] |= 128;
            assert_eq!(classify(&unknown), Route::Native);
            assert_eq!(classify_canonical(&unknown), Route::Native);
        }
        assert_eq!(classify(&[]), Route::Native);
        assert_eq!(classify(&[b'A'; 4096]), Route::Native);
        assert_eq!(classify_canonical(&[]), Route::Native);
        assert_eq!(classify_canonical(&[b'A'; 4096]), Route::Native);
    }
}

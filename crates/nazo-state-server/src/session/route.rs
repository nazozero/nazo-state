//! Connection/control routing is separate from native data dispatch. Classify
//! only the command word; keys, values and optional features are not consulted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Route {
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
    #[cfg(feature = "lua")]
    Scripting,
    Debug,
    Diagnostics,
    Himport,
    Transfer(crate::transfer::Kind),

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
    BlockingList,
    Shutdown,
    #[cfg(feature = "replication")]
    Failover,
}

#[inline]
pub(crate) fn classify(verb: &[u8]) -> Route {
    let mut scratch = [0; 32];
    crate::engine::command_word(verb, &mut scratch).map_or(Route::Native, classify_word)
}

#[inline]
pub(super) fn classify_word(name: &[u8]) -> Route {
    match name {
        b"ACL" => Route::Acl,
        b"MULTI" | b"EXEC" | b"DISCARD" | b"WATCH" | b"UNWATCH" => Route::Transaction,
        b"QUIT" | b"RESET" | b"MONITOR" | b"SELECT" | b"SUBSCRIBE" | b"PSUBSCRIBE"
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
        #[cfg(feature = "lua")]
        b"EVAL" | b"EVALSHA" | b"EVAL_RO" | b"EVALSHA_RO" | b"SCRIPT" | b"FUNCTION" | b"FCALL"
        | b"FCALL_RO" => Route::Scripting,
        b"CONFIG" => Route::Config,
        word if crate::persistence::is_command_word(word) => Route::Persistence,
        b"DEBUG" => Route::Debug,
        b"SLOWLOG" | b"LATENCY" | b"HOTKEYS" => Route::Diagnostics,
        b"HIMPORT" => Route::Himport,
        _ if let Some(kind) = crate::transfer::Kind::from_word(name) => Route::Transfer(kind),

        #[cfg(all(feature = "search", feature = "cluster"))]
        b"_FT._LOCAL" => Route::LocalCatalog,
        #[cfg(all(feature = "search", feature = "cluster"))]
        b"_FT._QUERY" => Route::LocalQuery,
        #[cfg(feature = "search")]
        word if crate::search::classify_word(word).is_some() => Route::Search,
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
        b"WAIT" | b"WAITAOF" | b"XREAD" | b"XREADGROUP" => Route::Blocking,
        command if blocking_list_word(command) => Route::BlockingList,
        b"SHUTDOWN" => Route::Shutdown,
        #[cfg(feature = "replication")]
        b"FAILOVER" => Route::Failover,
        _ => Route::Native,
    }
}

#[inline]
pub(crate) fn blocking_list_word(word: &[u8]) -> bool {
    matches!(
        word,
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
    )
}

#[cfg(test)]
#[path = "../../tests/unit/session/route.rs"]
mod tests;

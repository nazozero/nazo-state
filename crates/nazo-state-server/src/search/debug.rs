//! Redis Search's internal debugging surface. Disabled commands are admitted
//! identically; controls for absent Redis internals are never simulated.
use crate::resp::{self, Args};
const COMMANDS: &[&[u8]] = &[
    b"DUMP_INVIDX",
    b"DUMP_NUMIDX",
    b"DUMP_NUMIDXTREE",
    b"DUMP_TAGIDX",
    b"INFO_TAGIDX",
    b"DUMP_GEOMIDX",
    b"DUMP_PREFIX_TRIE",
    b"IDTODOCID",
    b"DOCIDTOID",
    b"DOCINFO",
    b"DUMP_PHONETIC_HASH",
    b"DUMP_SUFFIX_TRIE",
    b"DUMP_TERMS",
    b"INVIDX_SUMMARY",
    b"NUMIDX_SUMMARY",
    b"SPEC_INVIDXES_INFO",
    b"GC_FORCEINVOKE",
    b"GC_FORCEBGINVOKE",
    b"DISK_FLUSH",
    b"DISK_FLUSH_NOWAIT",
    b"DISK_LIVE_SNAPSHOTS",
    b"DISK_PAUSE_BG_WORK",
    b"DISK_RESUME_BG_WORK",
    b"GC_CLEAN_NUMERIC",
    b"GC_STOP_SCHEDULE",
    b"GC_CONTINUE_SCHEDULE",
    b"GC_WAIT_FOR_JOBS",
    b"GIT_SHA",
    b"TTL",
    b"TTL_PAUSE",
    b"TTL_EXPIRE",
    b"VECSIM_INFO",
    b"VECSIM_RELABEL_SUPPORTED",
    b"DELETE_LOCAL_CURSORS",
    b"DELETE_LOCAL_COORD_CURSORS",
    b"DUMP_HNSW",
    b"SET_MONITOR_EXPIRATION",
    b"WORKERS",
    b"COORD_THREADS",
    b"BG_SCAN_CONTROLLER",
    b"INDEXES",
    b"INFO",
    b"GET_HIDE_USER_DATA_FROM_LOGS",
    b"HASH_SUBKEY_NOTIFICATIONS",
    b"FORCE_PLAIN_HASH_NOTIFICATIONS",
    b"YIELDS_COUNTER",
    b"GC_TIMER_ARMS",
    b"INDEXER_SLEEP_BEFORE_YIELD_MICROS",
    b"QUERY_CONTROLLER",
    b"DUMP_SCHEMA",
    b"VECSIM_MOCK_TIMEOUT",
    b"MOCK_REVALIDATE_TIMEOUT",
    b"GET_MAX_DOC_ID",
    b"DUMP_DELETED_IDS",
    b"NUMERIC_BUCKET_MAP",
    b"DISK_IO_CONTROL",
    b"REGISTER_TEST_SCORERS",
    b"SET_MAX_INDEXES",
    b"FT.AGGREGATE",
    b"_FT.AGGREGATE",
    b"FT.SEARCH",
    b"_FT.SEARCH",
    b"FT.HYBRID",
    b"_FT.HYBRID",
    b"FT.PROFILE",
    b"_FT.PROFILE",
    b"SHARD_CONNECTION_STATES",
    b"PAUSE_TOPOLOGY_UPDATER",
    b"RESUME_TOPOLOGY_UPDATER",
    b"CLEAR_PENDING_TOPOLOGY",
];
pub(super) fn command(a: Args<'_>, out: &mut Vec<u8>) {
    let Some(sub) = a.get(1) else {
        resp::wrong_arity(out, b"_FT.DEBUG");
        return;
    };
    if sub.eq_ignore_ascii_case(b"HELP") {
        super::header(out, b'*', COMMANDS.len());
        for name in COMMANDS {
            resp::bulk(out, Some(name));
        }
    } else if !COMMANDS.iter().any(|name| sub.eq_ignore_ascii_case(name)) {
        resp::error(
            out,
            &format!(
                "-ERR unknown subcommand '{}'. Try _FT.DEBUG HELP.",
                String::from_utf8_lossy(sub)
            ),
        );
    } else if matches!(
        crate::debug::MODE.get().copied().unwrap_or_default(),
        crate::debug::Mode::No
    ) {
        resp::error(
            out,
            "-Debug commands are disabled, please follow the redis configuration guide to enable them",
        );
    } else {
        // This branch deliberately does not promise the layout or test-only
        // scheduling hooks of Redis's C module. Native diagnostics are explicit.
        resp::error(
            out,
            "-ERR This internal debug operation is not available in the native Search engine",
        );
    }
}

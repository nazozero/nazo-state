//! Usage lines for connection management and server settings.
use crate::resp::{self, Args};

const CLIENT: &[&str] = &[
    "CLIENT <subcommand> [<arg> [value] [opt] ...]. Available forms:",
    "CACHING (YES|NO)",
    "    Choose tracking for the next request in OPTIN or OPTOUT mode.",
    "GETREDIR",
    "    Show the connection that receives tracking invalidations.",
    "GETNAME",
    "    Read this connection's assigned name.",
    "ID",
    "    Show this connection's numeric identifier.",
    "INFO",
    "    Inspect this session's connection details.",
    "KILL <ip:port>",
    "    Disconnect the client at <ip:port>.",
    "KILL <option> <value> [<option> <value> [...]]",
    "    Select clients to disconnect using these filters.",
    "    * ADDR (<ip:port>|<unixsocket>:0)",
    "      Match a remote endpoint.",
    "    * LADDR (<ip:port>|<unixsocket>:0)",
    "      Match the server endpoint.",
    "    * TYPE (NORMAL|MASTER|REPLICA|PUBSUB)",
    "      Select a connection role.",
    "    * USER <username>",
    "      Match the authenticated account.",
    "    * SKIPME (YES|NO)",
    "      Exclude this connection by default.",
    "    * ID <client-id>",
    "      Match a connection identifier.",
    "    * MAXAGE <maxage>",
    "      Select clients older than this limit.",
    "LIST [options ...]",
    "    Inspect connected clients using these filters.",
    "    * TYPE (NORMAL|MASTER|REPLICA|PUBSUB)",
    "      Restrict output to one connection role.",
    "UNPAUSE",
    "    Resume processing paused requests.",
    "PAUSE <timeout> [WRITE|ALL]",
    "    Pause all traffic or just writes for <timeout> milliseconds.",
    "REPLY (ON|OFF|SKIP)",
    "    Choose which replies this session receives.",
    "SETNAME <name>",
    "    Name this connection <name>.",
    "SETINFO <option> <value>",
    "    Identify the client software.",
    "    * LIB-NAME: name of the calling library.",
    "    * LIB-VER: version of the calling library.",
    "UNBLOCK <clientid> [TIMEOUT|ERROR]",
    "    Release a client waiting on a blocking command.",
    "TRACKING (ON|OFF) [REDIRECT <id>] [BCAST] [PREFIX <prefix> [...]]",
    "         [OPTIN] [OPTOUT] [NOLOOP]",
    "    Configure invalidation notices for the local cache.",
    "TRACKINGINFO",
    "    Inspect this session's tracking settings.",
    "NO-EVICT (ON|OFF)",
    "    Exclude this session from client eviction.",
    "NO-TOUCH (ON|OFF)",
    "    Suppress access statistics for reads on this connection.",
    "HELP",
    "    Show available subcommands.",
];

const CONFIG: &[&str] = &[
    "CONFIG <subcommand> [<arg> [value] [opt] ...]. Available forms:",
    "GET <pattern>",
    "    List settings and values selected by the glob pattern.",
    "SET <directive> <value>",
    "    Assign <value> to the named setting.",
    "RESETSTAT",
    "    Clear the counters exposed through INFO.",
    "REWRITE",
    "    Save current settings to the configuration file.",
    "HELP",
    "    Show available subcommands.",
];

fn definition(a: Args<'_>) -> Option<(&'static [&'static str], &'static [u8])> {
    if !a
        .get(1)
        .is_some_and(|sub| sub.eq_ignore_ascii_case(b"HELP"))
    {
        return None;
    }
    let (lines, name) = match a.at(0) {
        verb if verb.eq_ignore_ascii_case(b"CLIENT") => (CLIENT, b"client|help".as_slice()),

        verb if verb.eq_ignore_ascii_case(b"CONFIG") => (CONFIG, b"config|help".as_slice()),
        _ => return None,
    };
    Some((lines, name))
}
pub(crate) fn validate(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    if let Some((_, name)) = definition(a)
        && a.len() != 2
    {
        resp::wrong_arity(out, name);
        return false;
    }
    true
}
pub(crate) fn run(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    let Some((lines, name)) = definition(a) else {
        return false;
    };
    if a.len() != 2 {
        resp::wrong_arity(out, name);
    } else {
        out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', lines.len() as i64));
        for line in lines {
            out.push(b'+');
            out.extend_from_slice(line.as_bytes());
            out.extend_from_slice(b"\r\n");
        }
    }
    true
}

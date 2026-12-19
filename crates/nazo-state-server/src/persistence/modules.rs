use super::{Args, Options, RespVersion, help, resp};

// These capabilities are linked Rust implementations. They register the same
// module names that client capability discovery receives from Redis 8.12.
const BUILTINS: &[(&[u8], i64)] = &[
    #[cfg(feature = "json")]
    (b"ReJSON", 81200),
    #[cfg(feature = "search")]
    (b"search", 81201),
    #[cfg(feature = "timeseries")]
    (b"timeseries", 81200),
    #[cfg(feature = "probabilistic")]
    (b"bf", 81200),
    #[cfg(feature = "vector")]
    (b"vectorset", 1),
];

pub(super) fn command(options: &Options, a: Args<'_>, version: RespVersion, out: &mut Vec<u8>) {
    let sub = a.get(1).unwrap_or_default();
    if sub.eq_ignore_ascii_case(b"HELP") && a.len() == 2 {
        help(
            out,
            &[
                "MODULE <subcommand> [<arg> [value] [opt] ...]. Subcommands are:",
                "LIST",
                "    Return a list of loaded modules.",
                "LOAD <path> [<arg> ...]",
                "    Load a module library from <path>, passing to it any optional arguments.",
                "LOADEX <path> [[CONFIG NAME VALUE] [CONFIG NAME VALUE]] [ARGS ...]",
                "    Load a module library from <path>, while passing it module configurations and optional arguments.",
                "UNLOAD <name>",
                "    Unload a module.",
                "HELP",
                "    Print this help.",
            ],
        );
    } else if sub.eq_ignore_ascii_case(b"LIST") && a.len() == 2 {
        out.extend_from_slice(resp::numeric_line(
            &mut [0; 24],
            b'*',
            BUILTINS.len() as i64,
        ));
        for &(name, version_number) in BUILTINS {
            out.extend_from_slice(if version == RespVersion::Resp3 {
                b"%4\r\n"
            } else {
                b"*8\r\n"
            });
            resp::bulk(out, Some(b"name"));
            resp::bulk(out, Some(name));
            resp::bulk(out, Some(b"ver"));
            resp::int(out, version_number);
            resp::bulk(out, Some(b"path"));
            resp::bulk(out, Some(b"builtin"));
            resp::bulk(out, Some(b"args"));
            out.extend_from_slice(b"*0\r\n");
        }
    } else if ((sub.eq_ignore_ascii_case(b"LOAD") || sub.eq_ignore_ascii_case(b"LOADEX"))
        && a.len() >= 3)
        || (sub.eq_ignore_ascii_case(b"UNLOAD") && a.len() == 3)
    {
        if !options.module_command {
            resp::error(
                out,
                "-ERR MODULE command not allowed. If the enable-module-command option is set to \"local\", you can run it from a local connection, otherwise you need to set this option in the configuration file, and then restart the server.",
            );
        } else if sub.eq_ignore_ascii_case(b"UNLOAD") {
            resp::error(
                out,
                if BUILTINS.iter().any(|(name, _)| *name == a.at(2)) {
                    "-ERR Error unloading module: the module exports one or more module-side data types, can't unload"
                } else {
                    "-ERR Error unloading module: no such module with that name"
                },
            );
        } else {
            resp::error(
                out,
                "-ERR Error loading the extension. Please check the server logs.",
            );
        }
    } else {
        resp::unknown_command(out, a);
    }
}

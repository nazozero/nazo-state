use super::Controls;
use crate::{
    resp::{self, Args},
    session::Waiters,
};

fn number(raw: &[u8], out: &mut Vec<u8>) -> Option<i64> {
    crate::commands::integer(raw)
        .map_err(|_| resp::error(out, "-ERR value is not an integer or out of range"))
        .ok()
}
fn boolean(raw: &[u8], out: &mut Vec<u8>) -> Option<bool> {
    let value = number(raw, out)?;
    if !(0..=1).contains(&value) {
        resp::error(
            out,
            "-ERR value is out of range, value must between 0 and 1",
        );
        None
    } else {
        Some(value == 1)
    }
}
impl Controls<'_> {
    pub(super) fn replconf(&mut self, waiters: &Waiters, args: Args<'_>, out: &mut Vec<u8>) {
        if args.len().is_multiple_of(2) {
            resp::error(out, "-ERR syntax error");
            return;
        }
        let settings = self.settings.get_or_insert_default();
        for i in (1..args.len()).step_by(2) {
            let option = args.at(i);
            let value = args.at(i + 1);
            if option.eq_ignore_ascii_case(b"listening-port") {
                let Some(port) = number(value, out) else {
                    return;
                };
                settings.replica_port = port;
            } else if option.eq_ignore_ascii_case(b"ip-address") {
                if value.len() >= 256 {
                    resp::error(
                        out,
                        &format!(
                            "-ERR REPLCONF ip-address provided by replica instance is too long: {} bytes",
                            value.len()
                        ),
                    );
                    return;
                }
                settings.replica_ip = Some(value.to_vec());
            } else if option.eq_ignore_ascii_case(b"capa") {
                if value.eq_ignore_ascii_case(b"eof") {
                    settings.replica_options.eof = true;
                }
                if value.eq_ignore_ascii_case(b"psync2") {
                    settings.replica_options.psync2 = true;
                }
            } else if option.eq_ignore_ascii_case(b"compression") {
                if number(value, out).is_none() {
                    return;
                }
                resp::error(out, "-ERR Master has not enabled replication compression");
                return;
            } else if option.eq_ignore_ascii_case(b"ack") {
                // Established downstream sessions are owned by Primary::send.
                // An ordinary connection's ACK is intentionally silent.
                return;
            } else if option.eq_ignore_ascii_case(b"getack") {
                waiters.follower.request_ack();
                return;
            } else if option.eq_ignore_ascii_case(b"rdb-only") {
                let Some(enabled) = boolean(value, out) else {
                    return;
                };
                settings.replica_options.rdb_only = enabled;
            } else if option.eq_ignore_ascii_case(b"rdb-no-compress") {
                let Some(enabled) = boolean(value, out) else {
                    return;
                };
                settings.replica_options.no_compress = enabled;
            } else if option.eq_ignore_ascii_case(b"rdb-no-checksum") {
                let Some(enabled) = boolean(value, out) else {
                    return;
                };
                settings.replica_options.no_checksum = enabled;
            } else if option.eq_ignore_ascii_case(b"rdb-channel") {
                if boolean(value, out).is_none() {
                    return;
                }
                // This primary does not advertise the optional second-channel
                // capability. Ordinary replication stays on the main socket.
            } else if option.eq_ignore_ascii_case(b"main-ch-client-id") {
                let Some(id) = number(value, out) else {
                    return;
                };
                resp::error(out, &format!("-ERR Unrecognized RDB client id: {id}"));
                return;
            } else if option.eq_ignore_ascii_case(b"rdb-filter-only") {
                // Redis's byte tokenizer sees the first NUL as the end of its
                // source, while escaped byte values remain part of a token.
                let value = &value[..value.iter().position(|b| *b == 0).unwrap_or(value.len())];
                let Ok(filters) = resp::quoted_args(value) else {
                    resp::error(out, "-ERR Missing rdb-filter-only values");
                    return;
                };
                settings.replica_options.exclude_data = true;
                settings.replica_options.exclude_functions = true;
                for filter in filters {
                    if filter.eq_ignore_ascii_case(b"functions") {
                        settings.replica_options.exclude_functions = false;
                    } else {
                        resp::error(
                            out,
                            &format!(
                                "-ERR Unsupported rdb-filter-only option: {}",
                                String::from_utf8_lossy(&filter)
                            ),
                        );
                        return;
                    }
                }
            } else {
                resp::error(
                    out,
                    &format!(
                        "-ERR Unrecognized REPLCONF option: {}",
                        String::from_utf8_lossy(option)
                    ),
                );
                return;
            }
        }
        out.extend_from_slice(resp::OK);
    }
}

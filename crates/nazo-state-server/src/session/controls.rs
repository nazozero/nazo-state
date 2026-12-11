//! Connection state shared by ordinary execution and ordered EXEC children.
#[cfg(feature = "replication")]
mod replconf;
use super::{Waiters, name_ok};
use crate::{
    acl::Auth,
    client::Record,
    engine::Engine,
    resp::{self, Args, bulk, error, int},
    resp_codec::RespVersion,
};
use std::{
    io,
    sync::{Arc, atomic::Ordering},
};

pub(crate) struct Controls<'a> {
    pub(super) auth: &'a mut Auth,
    pub(super) name: &'a mut Vec<u8>,
    pub(super) version: &'a mut RespVersion,
    #[cfg(feature = "cluster")]
    pub(super) asking: &'a mut bool,
    #[cfg(feature = "cluster")]
    pub(super) readonly: &'a mut bool,
    #[cfg(feature = "replication")]
    pub(super) replica_port: &'a mut i64,
    #[cfg(feature = "replication")]
    pub(super) replica_options: &'a mut crate::replication::primary::Options,
    #[cfg(feature = "replication")]
    pub(super) replica_ip: &'a mut Option<Vec<u8>>,
    pub(super) record: &'a Arc<Record>,
}
impl Controls<'_> {
    pub(crate) fn version(&self) -> RespVersion {
        *self.version
    }
    pub(crate) fn authority(&self) -> Option<crate::acl::Current> {
        self.auth.enter()
    }
    pub(crate) fn no_touch(&self) -> bool {
        self.record.no_touch.load(Ordering::Relaxed)
    }
    fn sync(&self, database: u64) {
        self.record
            .connection_state(self.name, self.auth.name(), database, *self.version);
    }
    pub(crate) fn command(
        &mut self,
        _db: &impl Engine,
        database: u64,
        waiters: &Waiters,
        a: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        let is = |word: &[u8]| a.at(0).eq_ignore_ascii_case(word);
        if is(b"AUTH") {
            if a.len() == 3 && a.at(1) == b"internal connection" {
                #[cfg(feature = "cluster")]
                if let Some(cluster) = &waiters.cluster {
                    if cluster.valid_internal_secret(a.at(2)) {
                        self.auth.authenticate_internal();
                        out.extend_from_slice(resp::OK);
                    } else {
                        error(out, "-WRONGPASS invalid internal password");
                    }
                    self.sync(database);
                    return Ok(true);
                }
                error(
                    out,
                    "-ERR Cannot authenticate as an internal connection on non-cluster instances",
                );
            } else if a.len() == 2 && waiters.acl.default_nopass() {
                error(
                    out,
                    "-ERR AUTH <password> called without any password configured for the default user. Are you sure your configuration is correct?",
                );
            } else if a.len() == 2 || a.len() == 3 {
                let (user, password) = if a.len() == 2 {
                    (b"default".as_slice(), a.at(1))
                } else {
                    (a.at(1), a.at(2))
                };
                if self.auth.authenticate(&waiters.acl, user, password) {
                    out.extend_from_slice(resp::OK);
                } else {
                    error(
                        out,
                        "-WRONGPASS invalid username-password pair or user is disabled.",
                    );
                }
            } else {
                resp::wrong_arity(out, b"auth");
            }
        } else if is(b"HELLO") {
            self.hello(a, out, waiters);
        } else if is(b"CLIENT") {
            self.sync(database);
            let Some(sub) = a.get(1) else {
                resp::wrong_arity(out, b"client");
                return Ok(true);
            };
            if sub.eq_ignore_ascii_case(b"SETNAME") {
                if a.len() != 3 {
                    resp::wrong_arity(out, b"client|setname");
                } else if name_ok(a.at(2)) {
                    *self.name = a.at(2).to_vec();
                    out.extend_from_slice(resp::OK);
                } else {
                    error(out, "-ERR invalid client name");
                }
            } else if sub.eq_ignore_ascii_case(b"GETNAME") {
                if a.len() != 2 {
                    resp::wrong_arity(out, b"client|getname");
                } else if self.name.is_empty() {
                    out.extend_from_slice(resp::nil(*self.version));
                } else {
                    bulk(out, Some(self.name));
                }
            } else if sub.eq_ignore_ascii_case(b"ID") {
                if a.len() != 2 {
                    resp::wrong_arity(out, b"client|id");
                } else {
                    int(out, self.record.id);
                }
            } else {
                return Ok(waiters.clients.command(self.record, a, out));
            }
        } else if is(b"ACL") {
            let start = out.len();
            let handled = waiters.acl.command(self.auth, a, *self.version, out);
            if a.get(1)
                .is_some_and(|sub| sub.eq_ignore_ascii_case(b"DELUSER"))
                && out.get(start) == Some(&b':')
            {
                waiters
                    .clients
                    .kill_users(&a.tail(2).collect::<Vec<_>>(), self.record.id);
            }
            return Ok(handled);
        } else if cfg!(feature = "cluster")
            && (is(b"ASKING") || is(b"READONLY") || is(b"READWRITE"))
        {
            if a.len() != 1 {
                resp::wrong_arity(out, a.at(0));
            } else if !waiters.cluster_mode() {
                error(out, "-ERR This instance has cluster support disabled");
            } else {
                #[cfg(feature = "cluster")]
                {
                    if is(b"ASKING") {
                        *self.asking = true;
                    } else {
                        *self.readonly = is(b"READONLY");
                    }
                }
                out.extend_from_slice(resp::OK);
            }
        } else if cfg!(feature = "cluster") && is(b"CLUSTER") {
            if !crate::commands::validate_family(a, out) {
                return Ok(true);
            }
            if a.get(1).is_some_and(|sub| {
                sub.eq_ignore_ascii_case(b"MIGRATION") || sub.eq_ignore_ascii_case(b"SYNCSLOTS")
            }) {
                error(
                    out,
                    "-ERR atomic slot migration is not supported by Nazo-State",
                );
                return Ok(true);
            }
            if let Some(sub) = a.get(1) {
                // Removing an identity from the published slot table cannot
                // retire live bus sessions or detach a replica atomically.
                if sub.eq_ignore_ascii_case(b"RESET") || sub.eq_ignore_ascii_case(b"FORGET") {
                    error(
                        out,
                        "-ERR cluster identity removal is not supported by Nazo-State",
                    );
                    return Ok(true);
                }
                if sub.eq_ignore_ascii_case(b"LINKS") {
                    error(
                        out,
                        "-ERR Redis cluster link diagnostics are not supported by Nazo-State",
                    );
                    return Ok(true);
                }
            }
            #[cfg(feature = "cluster")]
            if let Some(cluster) = &waiters.cluster {
                return cluster.command(_db, a, *self.version, out);
            }
            error(out, "-ERR This instance has cluster support disabled");
        } else {
            #[cfg(feature = "replication")]
            if is(b"REPLCONF") {
                self.replconf(waiters, a, out);
                self.sync(database);
                return Ok(true);
            }
            return Ok(false);
        }
        self.sync(database);
        Ok(true)
    }
    fn hello(&mut self, a: Args<'_>, out: &mut Vec<u8>, waiters: &Waiters) {
        let version = match a.get(1) {
            None => *self.version,
            Some(b"2") => RespVersion::Resp2,
            Some(b"3") => RespVersion::Resp3,
            _ => {
                error(out, "-NOPROTO unsupported protocol version");
                return;
            }
        };
        let mut i = 2;
        let mut client_name = None;
        while i < a.len() {
            if a.at(i).eq_ignore_ascii_case(b"SETNAME") && i + 1 < a.len() && name_ok(a.at(i + 1)) {
                client_name = Some(a.at(i + 1));
                i += 2;
            } else if a.at(i).eq_ignore_ascii_case(b"AUTH") && i + 2 < a.len() {
                if !self
                    .auth
                    .authenticate(&waiters.acl, a.at(i + 1), a.at(i + 2))
                {
                    error(
                        out,
                        "-WRONGPASS invalid username-password pair or user is disabled.",
                    );
                    return;
                }
                i += 3;
            } else {
                error(out, "-ERR syntax error");
                return;
            }
        }
        if !self.auth.authenticated() {
            error(
                out,
                "-NOAUTH HELLO must be called with the client already authenticated, otherwise the HELLO <proto> AUTH <user> <pass> option can be used to authenticate the client and select the RESP protocol version at the same time",
            );
            return;
        }
        if let Some(name) = client_name {
            *self.name = name.to_vec();
        }
        *self.version = version;
        let fields = if waiters.sentinel_mode() { 6 } else { 7 };
        out.extend_from_slice(resp::numeric_line(
            &mut [0; 24],
            if version == RespVersion::Resp3 {
                b'%'
            } else {
                b'*'
            },
            fields * if version == RespVersion::Resp3 { 1 } else { 2 },
        ));
        bulk(out, Some(b"server"));
        bulk(out, Some(b"nazo-state"));
        bulk(out, Some(b"version"));
        bulk(out, Some(env!("CARGO_PKG_VERSION").as_bytes()));
        bulk(out, Some(b"proto"));
        int(out, if version == RespVersion::Resp3 { 3 } else { 2 });
        bulk(out, Some(b"id"));
        int(out, self.record.id);
        bulk(out, Some(b"mode"));
        bulk(
            out,
            Some(if waiters.sentinel_mode() {
                b"sentinel"
            } else if waiters.cluster_mode() {
                b"cluster"
            } else {
                b"standalone"
            }),
        );
        if !waiters.sentinel_mode() {
            bulk(out, Some(b"role"));
            #[cfg(feature = "replication")]
            let role = if waiters.follower.active() {
                b"slave".as_slice()
            } else {
                b"master"
            };
            #[cfg(not(feature = "replication"))]
            let role = b"master";
            bulk(out, Some(role));
        }
        bulk(out, Some(b"modules"));
        out.extend_from_slice(b"*0\r\n");
    }
}

use super::*;

type Memberships = Option<(Vec<Arc<[u8]>>, Vec<Arc<[u8]>>)>;

pub(crate) struct Context<'a, 'b> {
    normal: &'a mut Option<Box<Subscriber>>,
    shards: &'a mut Option<Box<Subscriber>>,
    version: RespVersion,
    delivery: &'a mut Delivery<'b>,
    slot: usize,
    original: Option<(Memberships, Memberships)>,
}
impl<'a, 'b> Context<'a, 'b> {
    pub(crate) fn version(&mut self, version: RespVersion) {
        self.version = version;
    }
    pub(super) fn new(
        normal: &'a mut Option<Box<Subscriber>>,
        shards: &'a mut Option<Box<Subscriber>>,
        version: RespVersion,
        delivery: &'a mut Delivery<'b>,
        slot: usize,
    ) -> Self {
        Self {
            normal,
            shards,
            version,
            delivery,
            slot,
            original: None,
        }
    }
    pub(crate) fn command(
        &mut self,
        a: Args<'_>,
        out: &mut Vec<u8>,
        pending: &crate::pubsub::Pending<'_>,
    ) -> io::Result<Option<bool>> {
        if a.at(0).eq_ignore_ascii_case(b"SSUBSCRIBE") {
            resp::error(
                out,
                "-ERR SSUBSCRIBE isn't allowed for a DENY BLOCKING client",
            );
            return Ok(Some(false));
        }
        let member = membership(a.at(0));
        if a.at(0).eq_ignore_ascii_case(b"PING")
            && self.version == RespVersion::Resp2
            && self
                .normal
                .iter()
                .chain(self.shards.iter())
                .any(|s| !s.inbox.is_empty())
        {
            if a.len() <= 2 {
                out.extend_from_slice(b"*2\r\n");
                bulk(out, Some(b"pong"));
                bulk(out, Some(a.get(1).unwrap_or(b"")));
            } else {
                resp::wrong_arity(out, b"ping");
            }
            return Ok(Some(false));
        }
        if !member
            && ![b"PUBSUB".as_slice(), b"PUBLISH", b"SPUBLISH"]
                .iter()
                .any(|name| a.at(0).eq_ignore_ascii_case(name))
        {
            return Ok(None);
        }
        pending.begin();
        if member && self.original.is_none() {
            let snapshot = |sub: &Option<Box<Subscriber>>| {
                sub.as_ref()
                    .map(|s| (s.inbox.channels().to_vec(), s.inbox.patterns().to_vec()))
            };
            self.original = Some((snapshot(self.normal), snapshot(self.shards)));
        }
        change(
            self.normal,
            self.shards,
            self.version,
            a,
            out,
            self.delivery,
            self.slot,
            Some(pending),
        )?;
        Ok(Some(member))
    }
    pub(crate) fn commit(&mut self) {
        self.original = None;
    }
    pub(crate) fn rollback(&mut self) {
        let Some((normal, shards)) = self.original.take() else {
            return;
        };
        for (slot, original) in [(&mut *self.normal, normal), (&mut *self.shards, shards)] {
            if let Some((channels, patterns)) = original {
                let sub = slot.as_mut().expect("retained transaction subscriber");
                sub.inbox.unsubscribe_all();
                sub.inbox.punsubscribe_all();
                sub.inbox
                    .subscribe_many(&channels.iter().map(|s| &**s).collect::<Vec<_>>(), false);
                sub.inbox
                    .subscribe_many(&patterns.iter().map(|s| &**s).collect::<Vec<_>>(), true);
            } else {
                *slot = None;
            }
        }
    }
}
impl Drop for Context<'_, '_> {
    fn drop(&mut self) {
        self.rollback();
    }
}

pub(crate) fn validate_introspection(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    if a.len() == 1 {
        resp::wrong_arity(out, b"pubsub");
        return false;
    }
    let Some((name, row)) = crate::commands::acl_metadata(a).filter(|(name, _)| name.contains('|'))
    else {
        resp::unknown_command(out, a);
        return false;
    };
    let arity = row[1].as_i64().unwrap();
    if a.len() < arity.unsigned_abs() as usize || arity > 0 && a.len() != arity as usize {
        resp::wrong_arity(out, name.as_bytes());
        false
    } else {
        true
    }
}

impl Session {
    /// Validate before pause admission or control dispatch. Metadata arity and
    /// unknown-command errors precede the RESP2 subscribed-context restriction.
    pub(super) fn subscribed_admission(&self, args: Args<'_>, out: &mut Vec<u8>) -> bool {
        if self.version != RespVersion::Resp2 || !self.subscribed() {
            return true;
        }
        let Some((name, row)) = crate::commands::acl_metadata(args) else {
            resp::unknown_command(out, args);
            return false;
        };
        let arity = row[1].as_i64().expect("command arity");
        if args.len() < arity.unsigned_abs() as usize || arity > 0 && args.len() != arity as usize {
            resp::wrong_arity(out, name.as_bytes());
            return false;
        }
        if !name.contains('|') {
            let prefix = format!("{name}|");
            if crate::commands::acl_commands()
                .range(prefix.clone()..)
                .next()
                .is_some_and(|(child, _)| child.starts_with(&prefix))
            {
                resp::unknown_command(out, args);
                return false;
            }
        }
        if matches!(
            name.as_str(),
            "subscribe"
                | "unsubscribe"
                | "psubscribe"
                | "punsubscribe"
                | "ssubscribe"
                | "sunsubscribe"
                | "ping"
                | "quit"
                | "reset"
        ) {
            return true;
        }
        out.extend_from_slice(b"-ERR Can't execute '");
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(b"': only (P|S)SUBSCRIBE / (P|S)UNSUBSCRIBE / PING / QUIT / RESET are allowed in this context\r\n");
        false
    }

    pub(super) fn pubsub(
        &mut self,
        a: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<bool> {
        let handled = change(
            &mut self.sub,
            &mut self.shard_sub,
            self.version,
            a,
            out,
            delivery,
            slot,
            None,
        )?;
        if handled {
            self.reply_handled = membership(a.at(0)) && (a.len() > 1 || removal(a.at(0)));
            self.sync_record();
        }
        Ok(handled)
    }
}

fn removal(verb: &[u8]) -> bool {
    [b"UNSUBSCRIBE".as_slice(), b"PUNSUBSCRIBE", b"SUNSUBSCRIBE"]
        .iter()
        .any(|name| verb.eq_ignore_ascii_case(name))
}
fn membership(verb: &[u8]) -> bool {
    removal(verb)
        || [b"SUBSCRIBE".as_slice(), b"PSUBSCRIBE", b"SSUBSCRIBE"]
            .iter()
            .any(|name| verb.eq_ignore_ascii_case(name))
}
#[allow(clippy::too_many_arguments)]
fn change(
    normal: &mut Option<Box<Subscriber>>,
    shard_sub: &mut Option<Box<Subscriber>>,
    v: RespVersion,
    a: Args<'_>,
    out: &mut Vec<u8>,
    delivery: &mut Delivery<'_>,
    slot: usize,
    pending: Option<&crate::pubsub::Pending<'_>>,
) -> io::Result<bool> {
    let in_exec = pending.is_some();
    let verb = a.at(0);
    let is = |name: &[u8]| verb.eq_ignore_ascii_case(name);
    if is(b"SUBSCRIBE") || is(b"PSUBSCRIBE") || is(b"SSUBSCRIBE") {
        if a.len() < 2 {
            resp::wrong_arity(out, verb);
            return Ok(true);
        }
        let shard = is(b"SSUBSCRIBE");
        let pattern = is(b"PSUBSCRIBE");
        let target = if shard { &mut *shard_sub } else { &mut *normal };
        if target.is_none() {
            let inbox = if shard {
                let wake = delivery.notifier()?;
                delivery
                    .waiters
                    .shards
                    .subscriber(resp::MAX_FRAME, move || wake.ready(slot))
            } else {
                delivery.subscriber(slot)?
            };
            *target = Some(Box::new(Subscriber {
                inbox,
                unsubscribing: None,
            }));
        }
        let names = a.tail(1).collect::<Vec<_>>();
        let counts = target
            .as_mut()
            .unwrap()
            .inbox
            .subscribe_many(&names, pattern);
        let kind: &'static [u8] = if shard {
            b"ssubscribe".as_slice()
        } else if pattern {
            b"psubscribe"
        } else {
            b"subscribe"
        };
        for (name, count) in names.into_iter().zip(counts) {
            ack(out, v, kind, Some(name), count);
        }
    } else if is(b"UNSUBSCRIBE") || is(b"PUNSUBSCRIBE") || is(b"SUNSUBSCRIBE") {
        let shard = is(b"SUNSUBSCRIBE");
        let pattern = is(b"PUNSUBSCRIBE");
        let kind: &'static [u8] = if shard {
            b"sunsubscribe".as_slice()
        } else if pattern {
            b"punsubscribe"
        } else {
            b"unsubscribe"
        };
        let target = if shard { &mut *shard_sub } else { &mut *normal };
        if let Some(sub) = target.as_mut() {
            let change = sub
                .inbox
                .unsubscribe_many(&a.tail(1).collect::<Vec<_>>(), pattern);
            if in_exec {
                for (name, count) in change.acknowledgements {
                    ack(out, v, kind, name.as_deref(), count);
                }
            } else {
                sub.unsubscribing = Some(Unsubscribing {
                    earlier_messages: change.pending_messages,
                    kind,
                    acks: change.acknowledgements.into_iter(),
                });
            }
        } else if a.len() == 1 {
            ack(out, v, kind, None, 0);
        } else {
            for name in a.tail(1) {
                ack(out, v, kind, Some(name), 0);
            }
        }
    } else if is(b"PUBLISH") || is(b"SPUBLISH") {
        if a.len() != 3 {
            resp::wrong_arity(out, verb);
            return Ok(true);
        }
        let shard = is(b"SPUBLISH");
        let count = if let Some(pending) = pending {
            pending.publish(a.at(1), a.at(2), shard)?
        } else {
            crate::pubsub::publish(delivery.waiters, a.at(1), a.at(2), shard)?
        };
        int(out, count as i64);
    } else if is(b"PUBSUB") {
        crate::pubsub::introspect(a, delivery.broker, &delivery.waiters.shards, out);
    } else {
        return Ok(false);
    }
    Ok(true)
}

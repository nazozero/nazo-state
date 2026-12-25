use super::{
    BTreeSet, Change, MemberState, Native, NativeBackend, Ordered, SET, invalid, io, ordered,
};
use crate::native::{ESC, HashCondition, HashDeadline, HashExpireCondition, ordered::deadline};
use std::collections::BTreeMap;

const EXPIRING: u8 = b'u';
pub type SetCondition = HashCondition;
pub type SetDeadline = HashDeadline;
pub type SetExpireCondition = HashExpireCondition;

#[derive(Clone, Copy)]
pub enum SetOperation {
    Union,
    Intersection,
    Difference,
}

#[inline]
pub(in crate::native) fn timed(value: Option<&[u8]>) -> bool {
    matches!(value, Some([ESC, b'u' | b'U', ..]))
}
fn expired(at: u64, now: u64) -> bool {
    at != 0 && at < now
}

pub(super) fn find(value: Option<&[u8]>, name: &[u8]) -> io::Result<Option<u64>> {
    if timed(value) {
        Ordered::open(value, EXPIRING)?
            .find::<2>(name)?
            .map(|[_, at]| deadline(at))
            .transpose()
    } else {
        Ok(Ordered::open(value, SET)?.find::<1>(name)?.map(|_| 0))
    }
}

/// Stored cardinality, without allocating a member tree or visiting payload bytes.
pub(in crate::native) fn stored_count(value: Option<&[u8]>) -> io::Result<usize> {
    Ok(
        Ordered::open(value, if timed(value) { EXPIRING } else { SET })?
            .pack
            .count,
    )
}

pub fn set_expirations(value: Option<&[u8]>) -> io::Result<BTreeMap<&[u8], u64>> {
    let mut remaining = usize::MAX;
    set_expirations_impl::<false>(value, &mut remaining)
}

fn charge<const BOUNDED: bool>(remaining: &mut usize, count: usize) -> io::Result<()> {
    if BOUNDED {
        *remaining = remaining
            .checked_sub(count)
            .ok_or_else(|| crate::resource_limit("set operation exceeds work budget"))?;
    }
    Ok(())
}

fn set_expirations_impl<'a, const BOUNDED: bool>(
    value: Option<&'a [u8]>,
    remaining: &mut usize,
) -> io::Result<BTreeMap<&'a [u8], u64>> {
    let mut entries = BTreeMap::new();
    visit_set_members_impl::<BOUNDED>(value, 0, remaining, |member, deadline| {
        entries.insert(member, deadline.unwrap_or(0));
        Ok(())
    })?;
    Ok(entries)
}

/// Borrow set members and their absolute deadlines. Zero time includes every
/// stored member, including members awaiting passive or active expiration.
pub fn visit_set_members<'a>(
    value: Option<&'a [u8]>,
    now: u64,
    visit: impl FnMut(&'a [u8], Option<u64>) -> io::Result<()>,
) -> io::Result<usize> {
    let mut remaining = usize::MAX;
    visit_set_members_impl::<false>(value, now, &mut remaining, visit)
}

fn visit_set_members_impl<'a, const BOUNDED: bool>(
    value: Option<&'a [u8]>,
    now: u64,
    remaining: &mut usize,
    mut visit: impl FnMut(&'a [u8], Option<u64>) -> io::Result<()>,
) -> io::Result<usize> {
    let timed = timed(value);
    let mut data = Ordered::open(value, if timed { EXPIRING } else { SET })?.pack;
    charge::<BOUNDED>(remaining, data.count)?;
    let mut count = 0;
    for _ in 0..data.count {
        let member = data.one()?;
        let at = if timed { deadline(data.one()?)? } else { 0 };
        if !expired(at, now) {
            visit(member, (at != 0).then_some(at))?;
            count += 1;
        }
    }
    data.done()?;
    Ok(count)
}

pub fn encode_set_expirations(members: &BTreeMap<&[u8], u64>) -> io::Result<Change<Vec<u8>>> {
    if members.is_empty() {
        return Ok(Change::Delete);
    }
    if members.values().all(|&at| at == 0) {
        return ordered::write(SET, members.len(), members.keys().map(|&member| [member]));
    }
    let size = members.keys().map(|member| member.len() + 16).sum();
    let mut writer = ordered::Writer::new(EXPIRING, members.len(), size)?;
    for (&member, &at) in members {
        writer.push([member, &at.to_le_bytes()])?;
    }
    Ok(writer.finish())
}

pub fn set_next_expiration(value: &[u8]) -> io::Result<Option<u64>> {
    if !timed(Some(value)) {
        return Ok(None);
    }
    let mut first = None;
    visit_set_members(Some(value), 0, |_, at| {
        if let Some(at) = at {
            first = Some(first.map_or(at, |old: u64| old.min(at)));
        }
        Ok(())
    })?;
    Ok(first)
}

pub fn expire_set_members(value: &[u8], now: u64) -> io::Result<Change<Vec<u8>>> {
    if set_next_expiration(value)?.is_none_or(|at| at >= now) {
        return Ok(Change::Keep);
    }
    let mut members = set_expirations(Some(value))?;
    members.retain(|_, at| !expired(*at, now));
    encode_set_expirations(&members)
}

pub fn set_members_at(value: Option<&[u8]>, now: u64) -> io::Result<BTreeSet<&[u8]>> {
    set_members_at_impl::<false>(value, now, usize::MAX)
}

/// Reject an oversized stored set before building the ordered member tree.
pub(in crate::native) fn set_members_at_bounded(
    value: Option<&[u8]>,
    now: u64,
    max_members: usize,
) -> io::Result<BTreeSet<&[u8]>> {
    set_members_at_impl::<true>(value, now, max_members)
}

fn set_members_at_impl<const BOUNDED: bool>(
    value: Option<&[u8]>,
    now: u64,
    mut remaining: usize,
) -> io::Result<BTreeSet<&[u8]>> {
    let mut members = BTreeSet::new();
    visit_set_members_impl::<BOUNDED>(value, now, &mut remaining, |member, _| {
        members.insert(member);
        Ok(())
    })?;
    Ok(members)
}

fn combine<'a, const BOUNDED: bool>(
    result: &mut BTreeMap<&'a [u8], u64>,
    current: BTreeMap<&'a [u8], u64>,
    operation: SetOperation,
    first: bool,
    remaining: &mut usize,
) -> io::Result<()> {
    if first {
        *result = current;
        return Ok(());
    }
    charge::<BOUNDED>(
        remaining,
        if matches!(operation, SetOperation::Union) {
            current.len()
        } else {
            result.len()
        },
    )?;
    match operation {
        SetOperation::Union => {
            for (member, at) in current {
                result
                    .entry(member)
                    .and_modify(|old| {
                        if at != 0 {
                            *old = (*old).max(at);
                        }
                    })
                    .or_insert(at);
            }
        }
        SetOperation::Intersection => result.retain(|member, at| {
            if let Some(&other) = current.get(member) {
                if other != 0 {
                    *at = if *at == 0 { other } else { (*at).min(other) };
                }
                true
            } else {
                false
            }
        }),
        SetOperation::Difference => result.retain(|member, _| !current.contains_key(member)),
    }
    Ok(())
}

pub fn combine_set_values<'a>(
    values: &[Option<&'a [u8]>],
    operation: SetOperation,
    now: u64,
) -> io::Result<BTreeMap<&'a [u8], u64>> {
    combine_set_values_impl::<false>(values, operation, now, usize::MAX)
}

pub fn combine_set_values_bounded<'a>(
    values: &[Option<&'a [u8]>],
    operation: SetOperation,
    now: u64,
    max_work: usize,
) -> io::Result<BTreeMap<&'a [u8], u64>> {
    combine_set_values_impl::<true>(values, operation, now, max_work)
}

fn combine_set_values_impl<'a, const BOUNDED: bool>(
    values: &[Option<&'a [u8]>],
    operation: SetOperation,
    now: u64,
    mut remaining: usize,
) -> io::Result<BTreeMap<&'a [u8], u64>> {
    let mut result = BTreeMap::new();
    for (index, value) in values.iter().enumerate() {
        let mut current = set_expirations_impl::<BOUNDED>(*value, &mut remaining)?;
        current.retain(|_, at| !expired(*at, now));
        combine::<BOUNDED>(&mut result, current, operation, index == 0, &mut remaining)?;
    }
    Ok(result)
}

fn preserve_deadline(
    mut change: Change<Vec<u8>>,
    entry: Option<crate::EntryRef<'_, [u8]>>,
) -> Change<Vec<u8>> {
    if let Change::Put { expires_at, .. } = &mut change {
        *expires_at = entry.and_then(|entry| entry.expires_at);
    }
    change
}

pub(super) fn change(
    raw: Option<&[u8]>,
    names: &[&[u8]],
    add: bool,
    now: u64,
) -> io::Result<(Change<Vec<u8>>, usize, bool)> {
    let mut members = set_expirations(raw)?;
    let before = members.len();
    if add {
        members.retain(|_, at| !expired(*at, now));
    }
    let recreated = before != 0 && members.is_empty();
    let mut changed = before != members.len();
    let mut count = 0;
    for &member in names {
        if add {
            if let std::collections::btree_map::Entry::Vacant(entry) = members.entry(member) {
                entry.insert(0);
                count += 1;
            }
        } else if members.remove(member).is_some() {
            count += 1;
        }
    }
    changed |= count != 0;
    Ok((
        if changed {
            encode_set_expirations(&members)?
        } else {
            Change::Keep
        },
        count,
        recreated,
    ))
}

impl<B: NativeBackend> Native<B> {
    pub fn set_store(
        &self,
        destination: &[u8],
        sources: &[&[u8]],
        operation: SetOperation,
    ) -> io::Result<usize> {
        self.set_store_impl::<false>(destination, sources, operation, usize::MAX)
    }

    pub fn set_store_bounded(
        &self,
        destination: &[u8],
        sources: &[&[u8]],
        operation: SetOperation,
        max_work: usize,
    ) -> io::Result<usize> {
        self.set_store_impl::<true>(destination, sources, operation, max_work)
    }

    fn set_store_impl<const BOUNDED: bool>(
        &self,
        destination: &[u8],
        sources: &[&[u8]],
        operation: SetOperation,
        mut remaining: usize,
    ) -> io::Result<usize> {
        if sources.is_empty() {
            return Err(invalid("set operation requires at least one source"));
        }
        let mut keys = sources.to_vec();
        keys.push(destination);
        keys.sort_unstable();
        keys.dedup();
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        self.0.native_indexed_transaction(&keys, |entries| {
            let mut edits: Vec<_> = entries.iter().map(|_| Change::Keep.into()).collect();
            if matches!(operation, SetOperation::Intersection)
                && sources
                    .iter()
                    .all(|s| !timed(entries[keys.binary_search(s).unwrap()].map(|e| e.value)))
            {
                use ordered::IntersectionCursor;
                let mut cursors: smallvec::SmallVec<[ordered::RawSetCursor<'_>; 8]> =
                    smallvec::SmallVec::with_capacity(sources.len());
                let mut seen: smallvec::SmallVec<[usize; 8]> =
                    smallvec::SmallVec::with_capacity(sources.len());
                let mut any_empty = false;
                for source in sources {
                    let index = keys.binary_search(source).unwrap();
                    let Some(entry) = entries[index] else {
                        any_empty = true;
                        continue;
                    };
                    if seen.contains(&index) {
                        continue;
                    }
                    seen.push(index);
                    let cursor = match ordered::RawSetCursor::open(entry.value) {
                        Ok(c) => c,
                        Err(error) => return Ok((edits, Err(error))),
                    };
                    if cursor.len() == 0 {
                        any_empty = true;
                    } else {
                        cursors.push(cursor);
                    }
                }
                let dst_idx = keys.binary_search(&destination).unwrap();
                if any_empty || cursors.is_empty() {
                    edits[dst_idx] = Change::Delete.into();
                    return Ok((edits, Ok(0)));
                }
                let mut matched = Vec::new();
                let length = match ordered::intersect(&mut cursors, 0, |member| {
                    matched.push(member);
                    Ok(())
                }) {
                    Ok(length) => length,
                    Err(error) => return Ok((edits, Err(error))),
                };
                edits[dst_idx] = if length == 0 {
                    Change::Delete.into()
                } else {
                    ordered::write(SET, length, matched.into_iter().map(|m| [m]))?.into()
                };
                return Ok((edits, Ok(length)));
            }
            let mut result = BTreeMap::new();
            for (position, source) in sources.iter().enumerate() {
                let index = keys.binary_search(source).unwrap();
                let mut current = match set_expirations_impl::<BOUNDED>(
                    entries[index].map(|entry| entry.value),
                    &mut remaining,
                ) {
                    Ok(current) => current,
                    Err(error) => return Ok((edits, Err(error))),
                };
                let before = current.len();
                current.retain(|_, at| !expired(*at, now));
                if current.len() != before {
                    edits[index] =
                        preserve_deadline(encode_set_expirations(&current)?, entries[index]).into();
                }
                combine::<BOUNDED>(
                    &mut result,
                    current,
                    operation,
                    position == 0,
                    &mut remaining,
                )?;
            }
            let length = result.len();
            edits[keys.binary_search(&destination).unwrap()] =
                encode_set_expirations(&result)?.into();
            Ok((edits, Ok(length)))
        })?
    }

    pub fn smove(&self, source: &[u8], destination: &[u8], member: &[u8]) -> io::Result<bool> {
        self.smove_impl::<false>(source, destination, member, usize::MAX)
    }

    pub fn smove_bounded(
        &self,
        source: &[u8],
        destination: &[u8],
        member: &[u8],
        max_work: usize,
    ) -> io::Result<bool> {
        self.smove_impl::<true>(source, destination, member, max_work)
    }

    fn smove_impl<const BOUNDED: bool>(
        &self,
        source: &[u8],
        destination: &[u8],
        member: &[u8],
        mut remaining: usize,
    ) -> io::Result<bool> {
        let mut keys = [source, destination];
        keys.sort_unstable();
        let keys = if source == destination {
            &keys[..1]
        } else {
            &keys[..]
        };
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        let transfer = |store: &dyn super::SetBackend| {
            let from = store.staged_members(source).expect("declared source");
            let state = from.state(member);
            if source == destination {
                if state.expired(now) {
                    from.assign(member, MemberState::Absent);
                    from.finish();
                    return Ok(false);
                }
                return Ok(state.live());
            }
            // Both distinct rows are read by the ordinary indexed transaction,
            // including a miss on the source member.
            let to = store
                .staged_members(destination)
                .ok_or_else(crate::native::wrong_type)?;
            if !state.live() {
                return Ok(false);
            }
            from.assign(member, MemberState::Absent);
            from.finish();
            if state.expired(now) {
                return Ok(false);
            }
            if to.state(member).expired(now) {
                to.assign(member, MemberState::Absent);
                to.finish();
            }
            if to.assign(member, state) {
                to.finish();
            }
            Ok(true)
        };
        if let Some(store) = self.0.native_set_store()
            && let Some((count, _)) = store.staged_set(source)
        {
            if count == 0 {
                return Ok(false);
            }
            return transfer(store);
        }
        if let Some(result) = super::stage(&self.0, keys, 2, super::Scope::Edit, transfer) {
            return result;
        }
        self.0.native_indexed_transaction(keys, |entries| {
            let mut edits: Vec<_> = entries.iter().map(|_| Change::Keep.into()).collect();
            let source_index = keys.binary_search(&source).unwrap();
            let destination_index = keys.binary_search(&destination).unwrap();
            if entries[source_index].is_none() {
                return Ok((edits, false));
            }
            let mut from = set_expirations_impl::<BOUNDED>(
                entries[source_index].map(|entry| entry.value),
                &mut remaining,
            )?;
            let mut to = if source_index == destination_index {
                BTreeMap::new()
            } else {
                set_expirations_impl::<BOUNDED>(
                    entries[destination_index].map(|entry| entry.value),
                    &mut remaining,
                )?
            };
            let Some(&at) = from.get(member) else {
                return Ok((edits, false));
            };
            if expired(at, now) {
                from.remove(member);
                edits[source_index] =
                    preserve_deadline(encode_set_expirations(&from)?, entries[source_index]).into();
                return Ok((edits, false));
            }
            if source_index == destination_index {
                return Ok((edits, true));
            }
            let reclaimed = to.get(member).is_some_and(|&at| expired(at, now));
            if reclaimed {
                to.remove(member);
            }
            let recreated = reclaimed && to.is_empty();
            from.remove(member);
            edits[source_index] =
                preserve_deadline(encode_set_expirations(&from)?, entries[source_index]).into();
            if to.insert(member, at) != Some(at) || reclaimed {
                let change = encode_set_expirations(&to)?;
                edits[destination_index] = if recreated {
                    change
                } else {
                    preserve_deadline(change, entries[destination_index])
                }
                .into();
            }
            Ok((edits, true))
        })
    }

    pub(super) fn edit_set<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, R, bool)>,
    ) -> io::Result<R> {
        self.0
            .native_indexed_update(key, super::super::WriteIntent::All, |entry| {
                match edit(entry.map(|entry| entry.value)) {
                    Ok((mut change, result, recreated)) => {
                        if let Change::Put { expires_at, .. } = &mut change
                            && !recreated
                        {
                            *expires_at = entry.and_then(|entry| entry.expires_at);
                        }
                        (change, Ok(result))
                    }
                    Err(error) => (Change::Keep, Err(error)),
                }
            })?
    }

    pub fn smember_expire(
        &self,
        key: &[u8],
        names: &[&[u8]],
        expires: Option<u64>,
        condition: SetExpireCondition,
    ) -> io::Result<Vec<i64>> {
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        // On an untimed set an immediately due, unconditional deadline is
        // exactly a removal. Timed sets and conditional edits need the old TTL.
        let evaluate = |state: MemberState| -> (i64, MemberState) {
            let Some(at) = state.stamp().filter(|&at| !expired(at, now)) else {
                return (-2, state);
            };
            match expires {
                Some(end) if !crate::native::field_expiry::condition_allows(at, end, condition) => {
                    (0, state)
                }
                Some(end) if end <= now => (2, MemberState::Absent),
                Some(end) => (1, MemberState::present(end)),
                None if at == 0 => (-1, state),
                None => (1, MemberState::Permanent),
            }
        };
        let apply = |view: &dyn super::StagedMembers| {
            let mut results = Vec::with_capacity(names.len());
            let mut changed = false;
            for &name in names {
                let (code, state) = evaluate(view.state(name));
                if code > 0 {
                    view.assign(name, state);
                    changed = true;
                }
                results.push(code);
            }
            if changed {
                view.finish();
            }
            Ok(results)
        };
        if let Some(view) = self
            .0
            .native_set_store()
            .and_then(|s| s.staged_members(key))
        {
            return apply(view);
        }
        if let Some(result) =
            super::stage(&self.0, &[key], names.len(), super::Scope::Edit, |store| {
                apply(store.staged_members(key).expect("declared key"))
            })
        {
            return result;
        }
        if let [name] = names
            && matches!(condition, SetExpireCondition::Always)
            && expires.is_some_and(|at| at <= now)
            && let Some(result) = self
                .0
                .native_set_store()
                .and_then(|db| db.change_set_index(key, &[*name], false))
        {
            return Ok(vec![if result? == 1 { 2 } else { -2 }]);
        }
        self.edit(key, |raw| {
            let mut members = set_expirations(raw)?;
            let mut changed = false;
            let mut results = Vec::with_capacity(names.len());
            for &name in names {
                let (code, state) = evaluate(
                    members
                        .get(name)
                        .copied()
                        .map_or(MemberState::Absent, MemberState::present),
                );
                if code > 0 {
                    if let Some(at) = state.stamp() {
                        members.insert(name, at);
                    } else {
                        members.remove(name);
                    }
                    changed = true;
                }
                results.push(code);
            }
            Ok((
                if changed {
                    encode_set_expirations(&members)?
                } else {
                    Change::Keep
                },
                results,
            ))
        })
    }

    pub fn smember_ttls(
        &self,
        key: &[u8],
        names: &[&[u8]],
        absolute: bool,
        seconds: bool,
    ) -> io::Result<Vec<i64>> {
        let now = self.0.native_time_millis();
        let ttl = |stamp: Option<u64>| match stamp {
            None => -2,
            Some(0) => -1,
            Some(at) if expired(at, now) => -2,
            Some(at) => {
                let time = if absolute { at } else { at - now };
                if seconds {
                    time.div_ceil(1000) as i64
                } else {
                    time as i64
                }
            }
        };
        if let Some(view) = self
            .0
            .native_set_store()
            .and_then(|s| s.staged_members(key))
        {
            return Ok(names.iter().map(|m| ttl(view.state(m).stamp())).collect());
        }
        self.0.native_set_read(key, |view| match view {
            super::SetView::Resident(set) => {
                Ok(names.iter().map(|m| ttl(set.state(m).stamp())).collect())
            }
            super::SetView::List(_)
            | super::SetView::Stream(_)
            | super::SetView::Scores(_)
            | super::SetView::Hash(_) => Err(crate::native::wrong_type()),
            super::SetView::Bytes(raw) => {
                names.iter().map(|name| find(raw, name).map(ttl)).collect()
            }
            super::SetView::Overlay(..) => unreachable!("handled by staged_members"),
        })
    }

    pub fn sadd_ex(
        &self,
        key: &[u8],
        names: &[&[u8]],
        condition: SetCondition,
        deadline: SetDeadline,
    ) -> io::Result<bool> {
        let now = if self.0.native_lazy_expiry_enabled() {
            self.0.native_time_millis()
        } else {
            0
        };
        let allowed = |present: &dyn Fn(&[u8]) -> bool| match condition {
            SetCondition::Always => true,
            SetCondition::AllExist => names.iter().all(|name| present(name)),
            SetCondition::NoneExist => names.iter().all(|name| !present(name)),
        };
        let target = |previous: MemberState| match deadline {
            SetDeadline::At(at) if at <= now => MemberState::Absent,
            SetDeadline::At(at) => MemberState::present(at),
            SetDeadline::Keep if previous.live() => previous,
            SetDeadline::Keep | SetDeadline::Persist => MemberState::Permanent,
        };
        let apply = |view: &dyn super::StagedMembers| {
            view.purge(now);
            if !allowed(&|name| view.state(name).live()) {
                return Ok(false);
            }
            let mut changed = false;
            for &name in names {
                changed |= view.assign(name, target(view.state(name)));
            }
            if changed {
                view.finish();
            }
            Ok(changed)
        };
        if let Some(view) = self
            .0
            .native_set_store()
            .and_then(|s| s.staged_members(key))
        {
            return apply(view);
        }
        if let Some(result) =
            super::stage(&self.0, &[key], names.len(), super::Scope::Edit, |store| {
                apply(store.staged_members(key).expect("declared key"))
            })
        {
            return result;
        }
        self.edit_set(key, |raw| {
            let mut members = set_expirations(raw)?;
            let before = members.len();
            members.retain(|_, at| !expired(*at, now));
            let reclaimed = before != members.len();
            let recreated = before != 0 && members.is_empty();
            let mut modified = false;
            if allowed(&|name| members.contains_key(name)) {
                for &name in names {
                    let old = members
                        .get(name)
                        .copied()
                        .map_or(MemberState::Absent, MemberState::present);
                    match target(old).stamp() {
                        Some(at) => modified |= members.insert(name, at) != Some(at),
                        None => modified |= members.remove(name).is_some(),
                    }
                }
            }
            Ok((
                if modified || reclaimed {
                    encode_set_expirations(&members)?
                } else {
                    Change::Keep
                },
                modified,
                recreated,
            ))
        })
    }

    pub fn spurge_expired(&self, key: &[u8]) -> io::Result<()> {
        if !self.0.native_lazy_expiry_enabled() {
            return Ok(());
        }
        let now = self.0.native_time_millis();
        if let Some(done) = super::stage(&self.0, &[key], 0, super::Scope::Purge, |store| {
            store.staged_members(key).unwrap().purge(now);
            Ok(())
        }) {
            return done;
        }
        let due = self.0.native_read(key, |raw| {
            raw.map(set_next_expiration)
                .transpose()
                .map(|at| at.flatten().is_some_and(|at| at < now))
        })??;
        if due {
            self.edit(key, |raw| {
                Ok((
                    raw.map(|value| expire_set_members(value, now))
                        .transpose()?
                        .unwrap_or(Change::Keep),
                    (),
                ))
            })?;
        }
        Ok(())
    }

    pub(super) fn smember_reclaim(&self, key: &[u8], names: &[&[u8]]) -> io::Result<Vec<bool>> {
        let now = self.0.native_time_millis();
        let apply = |view: &dyn super::StagedMembers| {
            let mut changed = false;
            let found = names
                .iter()
                .map(|m| match view.state(m).stamp() {
                    None => false,
                    Some(at) if expired(at, now) => {
                        if self.0.native_lazy_expiry_enabled() {
                            changed |= view.assign(m, MemberState::Absent);
                        }
                        false
                    }
                    _ => true,
                })
                .collect();
            if changed {
                view.finish();
            }
            Ok(found)
        };
        if let Some(view) = self
            .0
            .native_set_store()
            .and_then(|s| s.staged_members(key))
        {
            return apply(view);
        }
        if let Some(done) =
            super::stage(&self.0, &[key], names.len(), super::Scope::Purge, |store| {
                apply(store.staged_members(key).unwrap())
            })
        {
            return done;
        }
        self.edit(key, |raw| {
            let mut members = set_expirations(raw)?;
            let mut changed = false;
            let mut result = Vec::with_capacity(names.len());
            for &name in names {
                let found = match members.get(name) {
                    Some(&at) if expired(at, now) => {
                        if self.0.native_lazy_expiry_enabled() {
                            members.remove(name);
                            changed = true;
                        }
                        false
                    }
                    Some(_) => true,
                    None => false,
                };
                result.push(found);
            }
            Ok((
                if changed {
                    encode_set_expirations(&members)?
                } else {
                    Change::Keep
                },
                result,
            ))
        })
    }
}

use super::{
    Change, Native, NativeBackend, field_expiry, invalid,
    ordered::{self, Ordered},
    packed::Pack,
};
use crate::time::Instant;
use std::{collections::BTreeSet, io};
pub(super) mod expiry;
#[cfg(test)]
#[path = "../../tests/unit/native/set/tests.rs"]
mod tests;
const SET: u8 = b's';
pub(crate) fn edit_set_member<'a>(
    raw: Option<&'a [u8]>,
    member: &'a [u8],
    add: bool,
) -> io::Result<(Change<Vec<u8>>, usize)> {
    Ordered::open(raw, SET)?.edit_one(SET, member, add.then_some([member]))
}
// The encoded payload can stay in its owner when no sparse index is
// needed. Validate and resolve the edit before touching the guarded row.
pub(crate) struct Insertion<'a> {
    member: &'a [u8],
    at: usize,
    count: u32,
}
impl<'a> Insertion<'a> {
    #[inline]
    pub(crate) fn plan(raw: &[u8], member: &'a [u8]) -> Option<io::Result<Option<Self>>> {
        if !raw.starts_with(&[super::ESC, SET]) {
            return None;
        }
        let ordered = Ordered::open(Some(raw), SET).ok()?;
        if !ordered.appendable() {
            return None;
        }
        Some(ordered.compact_position::<1>(member, true).map(|pos| {
            pos.map(|(pos, _)| Self {
                member,
                at: pos + 6,
                count: ordered.pack.count as u32 + 1,
            })
        }))
    }
    pub(crate) fn apply(self, v: &mut Vec<u8>) {
        let start = self.at;
        let end = v.len();
        let width = self.member.len() + 4;
        if v.capacity() < end + width {
            v.reserve_exact(width.max((end / 4).min(4096)));
        }
        v.resize(end + width, 0);
        v.copy_within(start..end, start + width);
        v[start..start + 4].copy_from_slice(&(self.member.len() as u32).to_le_bytes());
        v[start + 4..start + width].copy_from_slice(self.member);
        v[2..6].copy_from_slice(&self.count.to_le_bytes());
    }
}
pub(super) enum Scope {
    Edit,
    Purge,
}

// Direct member operations use the same locked deltas and durable submit
// as EXEC. No callback runs if the backend declines the view.
pub(super) fn stage<R>(
    backend: &impl NativeBackend,
    keys: &[&[u8]],
    bound: usize,
    scope: Scope,
    run: impl FnOnce(&dyn SetBackend) -> io::Result<R>,
) -> Option<io::Result<R>> {
    let store = backend.native_set_store()?;
    let mut call = Some(run);
    let mut out = None;
    let result = store.stage_set(
        SetPlan {
            member_keys: &[RowUse::Members; 2][..keys.len()],
            logical: keys,
            physical: keys,
            bound,
            resident_only: !matches!(scope, Scope::Edit),
            millis: &|| match scope {
                Scope::Purge => 0,
                Scope::Edit => field_expiry::lazy_now(backend),
            },
            changed: |_| {},
            published: || {},
        },
        &mut |batch, rows| {
            out = Some(call.take().unwrap()(batch)?);
            Ok(rows.iter().map(|_| Change::Keep.into()).collect())
        },
    )?;
    Some(result.map(|_| out.unwrap()))
}

/// Stored member count, including members awaiting active expiration.
pub fn set_len(raw: Option<&[u8]>) -> io::Result<usize> {
    Ok(
        Ordered::open(raw, if expiry::timed(raw) { b'u' } else { SET })?
            .pack
            .count,
    )
}

impl<B: NativeBackend> Native<B> {
    pub fn sadd(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        self.change_set(key, members, true)
    }
    pub fn srem(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        self.change_set(key, members, false)
    }
    fn change_set(&self, key: &[u8], members: &[&[u8]], add: bool) -> io::Result<usize> {
        if members.is_empty() {
            return Err(invalid("set operation requires at least one member"));
        }
        if let Some(result) = self
            .0
            .native_set_store()
            .and_then(|db| db.change_set_index(key, members, add))
        {
            return result;
        }
        if let Some(result) = stage(&self.0, &[key], members.len(), Scope::Purge, |store| {
            // SADD sees the surviving set before inserting; SREM counts
            // physically present members, exactly as in the compact codec.
            if add && self.0.native_lazy_expiry_enabled() {
                store
                    .staged_members(key)
                    .expect("declared member row")
                    .purge(self.0.native_time_millis());
            }
            store
                .change_set_index(key, members, add)
                .expect("declared member row")
        }) {
            return result;
        }
        self.edit_set(key, |v| {
            if expiry::timed(v) {
                let now = field_expiry::lazy_now(&self.0);
                return expiry::change(v, members, add, now);
            }
            let old = Ordered::open(v, SET)?;
            if let [member] = members {
                return old
                    .edit_one(SET, member, add.then_some([*member]))
                    .map(|(change, result)| (change, result, false));
            }
            let mut all = unpack_members(old.pack)?;
            let before = all.len();
            for &member in members {
                if add {
                    all.insert(member);
                } else {
                    all.remove(member);
                }
            }
            let changed = before.abs_diff(all.len());
            if changed == 0 {
                return Ok((Change::Keep, 0, false));
            }
            Ok((
                ordered::write(SET, all.len(), all.into_iter().map(|member| [member]))?,
                changed,
                false,
            ))
        })
    }
    fn read_members<R>(
        &self,
        key: &[u8],
        mut read: impl FnMut(MemberView<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.native_set_read(key, |view| {
            read(match view {
                SetView::Bytes(bytes) => MemberView::Bytes(bytes),
                SetView::Resident(set) => MemberView::Resident(set),
                SetView::Overlay(set, edits, count) => MemberView::Overlay(set, edits, count),
                SetView::List(_) | SetView::Stream(_) | SetView::Scores(_) | SetView::Hash(_) => {
                    return Err(super::wrong_type());
                }
                #[cfg(feature = "vector")]
                SetView::Vector(_) => return Err(super::wrong_type()),
            })
        })
    }

    pub fn scard(&self, key: &[u8]) -> io::Result<usize> {
        self.read_members(key, |view| match view {
            MemberView::Overlay(_, _, n) => Ok(n),
            MemberView::Resident(s) => Ok(s.count()),
            MemberView::Bytes(v) => set_len(v),
        })
    }
    fn member_visible(&self, state: MemberState) -> Option<bool> {
        match state {
            MemberState::Until(at) if at.get() < self.0.native_time_millis() => None,
            _ => Some(state.live()),
        }
    }
    pub fn sismember(&self, key: &[u8], member: &[u8]) -> io::Result<bool> {
        let found = self.read_members(key, |view| {
            let v = match view {
                MemberView::Overlay(s, d, _) => {
                    let state = d.get(member).copied().unwrap_or_else(|| s.state(member));
                    return Ok(self.member_visible(state));
                }
                MemberView::Resident(s) => {
                    if s.has_terms()
                        && s.deadline(member)
                            .is_some_and(|at| at < self.0.native_time_millis())
                    {
                        return Ok(None);
                    }
                    return Ok(Some(s.contains(member)));
                }
                MemberView::Bytes(v) => v,
            };
            if expiry::timed(v) {
                return Ok(match expiry::find(v, member)? {
                    Some(at) if at != 0 && at < self.0.native_time_millis() => None,
                    value => Some(value.is_some()),
                });
            }
            if Ordered::is_indexed(v, SET) {
                return Ok(Some(Ordered::find_indexed::<1>(v, SET, member)?.is_some()));
            }
            let mut pack = Pack::open(v, SET)?;
            // Small packed sets have no index. Equality can reject a different
            // length without comparing any bytes of the member.
            for _ in 0..pack.count {
                if pack.one()? == member {
                    return Ok(Some(true));
                }
            }
            Ok(Some(false))
        })?;
        match found {
            Some(found) => Ok(found),
            None => self.smember_reclaim(key, &[member]).map(|values| values[0]),
        }
    }
    pub fn visit_smembers(
        &self,
        key: &[u8],
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.read_members(key, |view| self.visit_view(view, &mut visit))
    }
    /// Visit the half-open range of visible member ranks and report whether
    /// another member exists. Expiring and staged members need a live cursor.
    pub fn visit_smembers_page(
        &self,
        key: &[u8],
        start: usize,
        stop: usize,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.read_members(key, |view| match view {
            MemberView::Bytes(raw) if !expiry::timed(raw) => {
                let ordered = Ordered::open(raw, SET)?;
                let total = ordered.pack.count;
                let end = stop.min(total);
                if start < end {
                    let mut data = ordered.set_at(start)?;
                    for _ in start..end {
                        visit(data.one()?)?;
                    }
                    if end == total {
                        data.done()?;
                    }
                }
                Ok(total > stop)
            }
            MemberView::Resident(set) if !set.has_terms() => {
                for member in set.sorted().skip(start).take(stop.saturating_sub(start)) {
                    visit(member)?;
                }
                Ok(set.count() > stop)
            }
            view => {
                let mut rank = 0;
                let mut more = false;
                // The shared live visitor is fallible. Distinguish our early
                // stop at the first extra live row from any visitor error.
                let result = self.visit_view(view, |member| {
                    if rank == stop {
                        more = true;
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    if rank >= start {
                        visit(member)?;
                    }
                    rank += 1;
                    Ok(())
                });
                if !more {
                    result?;
                }
                Ok(more)
            }
        })
    }

    fn visit_view(
        &self,
        view: MemberView<'_>,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        let v = match view {
            MemberView::Overlay(s, d, n) => {
                if !s.has_terms() && !d.values().any(|v| matches!(v, MemberState::Until(_))) {
                    s.visit_overlay(d, &mut visit)?;
                    return Ok(n);
                }
                let now = self.0.native_time_millis();
                let mut visible = 0;
                s.visit_overlay(d, |m| {
                    let at = d
                        .get(m)
                        .copied()
                        .and_then(MemberState::stamp)
                        .or_else(|| s.deadline(m));
                    if at.is_none_or(|at| !field_expiry::expired(at, now)) {
                        visit(m)?;
                        visible += 1;
                    }
                    Ok(())
                })?;
                return Ok(visible);
            }
            MemberView::Resident(s) => {
                let now = if s.has_terms() {
                    self.0.native_time_millis()
                } else {
                    0
                };
                let mut n = 0;
                for x in s.sorted() {
                    if now == 0 || s.deadline(x).is_none_or(|at| at >= now) {
                        visit(x)?;
                        n += 1;
                    }
                }
                return Ok(n);
            }
            MemberView::Bytes(v) => v,
        };
        if expiry::timed(v) {
            return expiry::visit_set_members(v, self.0.native_time_millis(), |member, _| {
                visit(member)
            });
        }
        let mut data = Ordered::open(v, SET)?.pack;
        for _ in 0..data.count {
            visit(data.one()?)?;
        }
        data.done()?;
        Ok(data.count)
    }
    pub fn smembers(&self, key: &[u8]) -> io::Result<Vec<Vec<u8>>> {
        self.read_members(key, |view| {
            let mut members = match view {
                MemberView::Resident(s) => Vec::with_capacity(s.count()),
                MemberView::Overlay(_, _, n) => Vec::with_capacity(n),
                MemberView::Bytes(_) => Vec::new(),
            };
            self.visit_view(view, |member| {
                members.push(member.to_vec());
                Ok(())
            })?;
            Ok(members)
        })
    }
}

/// Decode a set into borrowed members for a consistent multi-key command.
pub fn set_members(value: Option<&[u8]>) -> io::Result<BTreeSet<&[u8]>> {
    if expiry::timed(value) {
        let now = crate::time::SystemTime::now()
            .duration_since(crate::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        return expiry::set_members_at(value, now);
    }
    unpack_members(Ordered::open(value, SET)?.pack)
}

fn unpack_members(mut data: Pack<'_>) -> io::Result<BTreeSet<&[u8]>> {
    let mut members = BTreeSet::new();
    for _ in 0..data.count {
        members.insert(data.one()?);
    }
    data.done()?;
    Ok(members)
}

/// Encode a destination set after an atomic set operation.
pub fn encode_set(members: &BTreeSet<&[u8]>) -> io::Result<Change<Vec<u8>>> {
    ordered::write(SET, members.len(), members.iter().map(|&v| [v]))
}

impl<B: NativeBackend> Native<B> {
    pub fn smismember(&self, key: &[u8], members: &[&[u8]]) -> io::Result<Vec<bool>> {
        let result = self.read_members(key, |view| {
            let raw = match view {
                MemberView::Overlay(s, d, _) => {
                    return Ok(members
                        .iter()
                        .map(|m| {
                            self.member_visible(d.get(*m).copied().unwrap_or_else(|| s.state(m)))
                        })
                        .collect());
                }
                MemberView::Resident(s) => {
                    if s.has_terms() {
                        let now = self.0.native_time_millis();
                        if members
                            .iter()
                            .any(|m| s.deadline(m).is_some_and(|at| at < now))
                        {
                            return Ok(None);
                        }
                    }
                    return Ok(Some(members.iter().map(|m| s.contains(m)).collect()));
                }
                MemberView::Bytes(raw) => raw,
            };
            if expiry::timed(raw) {
                let now = self.0.native_time_millis();
                let mut found = Vec::with_capacity(members.len());
                for member in members {
                    match expiry::find(raw, member)? {
                        Some(at) if field_expiry::expired(at, now) => return Ok(None),
                        at => found.push(at.is_some()),
                    }
                }
                return Ok(Some(found));
            }
            let old = Ordered::open(raw, SET)?;
            members
                .iter()
                .map(|member| old.find::<1>(member).map(|v| v.is_some()))
                .collect::<io::Result<Vec<_>>>()
                .map(Some)
        })?;
        match result {
            Some(found) => Ok(found),
            None => self.smember_reclaim(key, members),
        }
    }

    pub fn spop_count(
        &self,
        key: &[u8],
        count: usize,
        mut random: impl FnMut(usize) -> usize,
    ) -> io::Result<Vec<Vec<u8>>> {
        if count != 1
            && let Some(store) = self.0.native_set_store()
            && let Some(result) = store.pop_staged(key, count, &mut random)
        {
            return result;
        }
        if count == 1
            && let Some(store) = self.0.native_set_store()
        {
            let mut value = Vec::new();
            if let Some(r) = store.pop_resident(key, &mut random, &mut value) {
                return Ok(if r? == 0 { Vec::new() } else { vec![value] });
            }
        }
        self.edit(key, |raw| {
            if expiry::timed(raw) {
                let mut members = expiry::set_expirations(raw)?;
                if count == 0 {
                    return Ok((Change::Keep, Vec::new()));
                }
                let now = field_expiry::lazy_now(&self.0);
                members.retain(|_, at| !field_expiry::expired(*at, now));
                let mut values: Vec<_> = members.keys().copied().collect();
                let count = count.min(values.len());
                for i in 0..count {
                    let next = i + random(values.len() - i);
                    values.swap(i, next);
                }
                let mut result = Vec::with_capacity(count);
                for &member in &values[..count] {
                    result.push(member.to_vec());
                    members.remove(member);
                }
                return Ok((expiry::encode_set_expirations(&members)?, result));
            }
            let members = set_members(raw)?;
            let mut values: Vec<_> = members.iter().copied().collect();
            let count = count.min(values.len());
            for i in 0..count {
                let next = i + random(values.len() - i);
                values.swap(i, next);
            }
            let chosen = &values[..count];
            let result = chosen.iter().map(|v| v.to_vec()).collect();
            let kept = values[count..].iter().copied().collect();
            Ok((
                if count == 0 {
                    Change::Keep
                } else {
                    encode_set(&kept)?
                },
                result,
            ))
        })
    }
}

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberState {
    Absent,
    Permanent,
    Until(std::num::NonZeroU64),
}
impl MemberState {
    pub(crate) fn present(at: u64) -> Self {
        std::num::NonZeroU64::new(at).map_or(Self::Permanent, Self::Until)
    }
    pub(crate) fn stamp(self) -> Option<u64> {
        match self {
            Self::Absent => None,
            Self::Permanent => Some(0),
            Self::Until(at) => Some(at.get()),
        }
    }
    pub(crate) fn expired(self, now: u64) -> bool {
        matches!(self, Self::Until(at) if at.get() < now)
    }
    pub(crate) fn live(self) -> bool {
        self != Self::Absent
    }
}
#[doc(hidden)]
pub trait StagedMembers {
    fn purge(&self, now: u64) -> Option<u64>;
    fn finish(&self);
    fn remove_key(&self) -> bool;
    fn replace_with_bytes(&self) -> (Option<u32>, bool);
    fn state(&self, member: &[u8]) -> MemberState;
    fn assign(&self, member: &[u8], state: MemberState) -> bool;
}
enum MemberView<'a> {
    Bytes(Option<&'a [u8]>),
    Resident(&'a super::NativeSet),
    Overlay(
        &'a super::NativeSet,
        &'a std::collections::BTreeMap<Vec<u8>, MemberState>,
        usize,
    ),
}

#[doc(hidden)]
pub enum SetView<'a> {
    List(super::ListPages<'a>),
    Stream(super::StreamView<'a>),
    Scores(&'a dyn super::ScoreView),
    Hash(&'a dyn super::HashView),
    #[cfg(feature = "vector")]
    // Only a physical row owns an image. Transaction overlays expose the type.
    Vector(Option<&'a crate::byte_memory::ResidentVector>),
    Bytes(Option<&'a [u8]>),
    Resident(&'a super::NativeSet),
    Overlay(
        &'a super::NativeSet,
        &'a std::collections::BTreeMap<Vec<u8>, MemberState>,
        usize,
    ),
}
#[doc(hidden)]
pub type SetRun<'a> = dyn FnMut(
        &dyn SetBackend,
        &[Option<crate::EntryRef<'_, [u8]>>],
    ) -> io::Result<Vec<crate::TransactionEdit>>
    + 'a;
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowUse {
    // Requires the encoded image, including arbitrary byte consumers.
    Bytes,
    // Key metadata and replacement can operate on either representation.
    Value,
    // Single-row commands can also execute on an existing non-set byte row.
    MemberOrBytes,
    Fields,
    PurgeFields,
    Sequences,
    Scores,
    #[cfg(feature = "vector")]
    Vectors,
    // Direct calls and joint operations require every member view.
    Members,
}
impl RowUse {
    pub fn uses_fields(self) -> bool {
        matches!(self, Self::Fields | Self::PurgeFields)
    }
}
#[doc(hidden)]
pub struct SetPlan<'a> {
    pub member_keys: &'a [RowUse],
    pub millis: &'a dyn Fn() -> u64,
    pub resident_only: bool,
    pub physical: &'a [&'a [u8]],
    pub logical: &'a [&'a [u8]],
    pub bound: usize,
    pub changed: fn(&[u8]),
    pub published: fn(),
}
#[doc(hidden)]
pub type SetMemberVisit<'a> = &'a mut dyn FnMut(&[u8]) -> io::Result<()>;

#[doc(hidden)]
pub trait SetBackend {
    #[cfg(feature = "vector")]
    fn vector_backend(&self) -> Option<&dyn crate::native::vector::DiskAnnBackend> {
        None
    }
    fn put_hash_field(
        &self,
        _key: &[u8],
        _field: &[u8],
        _value: &[u8],
    ) -> Option<io::Result<usize>> {
        None
    }
    fn store_score(&self, _key: &[u8], _m: &[u8], _s: Option<f64>) -> Option<io::Result<usize>> {
        None
    }
    fn edit_stream(&self, key: &[u8], edit: &mut super::StreamEdit<'_>) -> Option<io::Result<()>> {
        self.edit_sequence(key, super::SequenceEdit::Stream(edit))
    }
    fn edit_sequence(
        &self,
        _key: &[u8],
        _edit: super::SequenceEdit<'_, '_>,
    ) -> Option<io::Result<()>> {
        None
    }
    fn edit_scores(&self, _key: &[u8], _edit: &mut super::ScoreEdit<'_>) -> Option<io::Result<()>> {
        None
    }
    fn read_hash(
        &self,
        _key: &[u8],
        _read: &mut dyn FnMut(super::HashSource<'_>),
    ) -> Option<io::Result<()>> {
        None
    }
    fn edit_hash(&self, _key: &[u8], _edit: &mut super::HashEdit<'_>) -> Option<io::Result<()>> {
        None
    }
    // A byte replacement was deleted. Its predecessor must not become visible.
    fn clear_replacement(&self, _row: usize) -> bool {
        false
    }
    fn select_rows(&self, _range: std::ops::Range<usize>) {}
    fn staged_members(&self, _key: &[u8]) -> Option<&dyn StagedMembers> {
        None
    }
    fn remove_staged(&self, _key: &[u8]) -> Option<bool> {
        None
    }
    fn pop_staged(
        &self,
        _k: &[u8],
        _count: usize,
        _random: &mut dyn FnMut(usize) -> usize,
    ) -> Option<io::Result<Vec<Vec<u8>>>> {
        None
    }
    fn stages_deadlines(&self) -> bool {
        false
    }
    fn change_staged_deadline(
        &self,
        _key: &[u8],
        _at: Option<Instant>,
        _accept: &mut dyn FnMut(Option<Instant>) -> bool,
    ) -> Option<bool> {
        None
    }
    // None means the key is handled by the ordinary byte rows. A staged
    // cardinality of zero denotes absence, even after an in-batch removal.
    fn staged_set(&self, _key: &[u8]) -> Option<(usize, Option<Instant>)> {
        None
    }
    fn stage_set(&self, _plan: SetPlan<'_>, _run: &mut SetRun<'_>) -> Option<io::Result<()>> {
        None
    }

    fn pop_resident(
        &self,
        key: &[u8],
        random: &mut dyn FnMut(usize) -> usize,
        out: &mut Vec<u8>,
    ) -> Option<io::Result<usize>>;
    fn intersection(
        &self,
        keys: &[&[u8]],
        limit: usize,
        visit: Option<SetMemberVisit<'_>>,
    ) -> io::Result<Option<usize>>;

    fn visit_resident(&self, key: &[u8], visit: &mut dyn FnMut(SetView)) -> io::Result<()>;
    fn change_set_index(&self, key: &[u8], xs: &[&[u8]], add: bool) -> Option<io::Result<usize>>;
}
impl SetBackend for crate::ByteStore {
    #[cfg(feature = "vector")]
    fn vector_backend(&self) -> Option<&dyn crate::native::vector::DiskAnnBackend> {
        Some(self)
    }
    fn put_hash_field(&self, key: &[u8], field: &[u8], value: &[u8]) -> Option<io::Result<usize>> {
        self.store_hash_field(key, field, value)
    }
    fn store_score(&self, key: &[u8], m: &[u8], s: Option<f64>) -> Option<io::Result<usize>> {
        self.store_score_member(key, m, s)
    }
    fn edit_sequence(
        &self,
        key: &[u8],
        edit: super::SequenceEdit<'_, '_>,
    ) -> Option<io::Result<()>> {
        self.edit_sequence_index(key, true, None, edit, |_, _, _, _, _| Ok(()))
    }
    fn edit_scores(&self, key: &[u8], edit: &mut super::ScoreEdit<'_>) -> Option<io::Result<()>> {
        self.edit_zset_index(key, true, edit, |_, _, _, _, _| Ok(()))
    }
    fn read_hash(
        &self,
        key: &[u8],
        read: &mut dyn FnMut(super::HashSource<'_>),
    ) -> Option<io::Result<()>> {
        self.read_hash_index(key, |v| {
            read(v);
            Ok(())
        })
    }
    fn edit_hash(&self, key: &[u8], edit: &mut super::HashEdit<'_>) -> Option<io::Result<()>> {
        self.edit_hash_index::<false>(
            key,
            true,
            edit,
            |_, _, _, _, _| Ok(()),
            #[cfg(feature = "search")]
            |edit| {
                self.edit_document(
                    key,
                    true,
                    edit,
                    || super::NativeBackend::native_time_millis(self),
                    |_, _| Ok(()),
                )
            },
        )
    }
    fn stages_deadlines(&self) -> bool {
        true
    }
    fn stage_set(&self, plan: SetPlan<'_>, run: &mut SetRun<'_>) -> Option<io::Result<()>> {
        self.stage_members(plan, true, || {}, run, |_, _| Ok(()))
    }
    fn pop_resident(
        &self,
        key: &[u8],
        random: &mut dyn FnMut(usize) -> usize,
        out: &mut Vec<u8>,
    ) -> Option<io::Result<usize>> {
        self.edit_set_index(key, &[], false, None, false, Some((random, out)))
    }
    fn intersection(
        &self,
        keys: &[&[u8]],
        limit: usize,
        visit: Option<SetMemberVisit<'_>>,
    ) -> io::Result<Option<usize>> {
        self.resident_intersection(keys, limit, || Ok(()), visit)
    }

    #[inline]
    fn visit_resident(&self, key: &[u8], visit: &mut dyn FnMut(SetView)) -> io::Result<()> {
        self.visit_set_index(key, visit);
        Ok(())
    }
    #[inline]
    fn change_set_index(&self, key: &[u8], xs: &[&[u8]], add: bool) -> Option<io::Result<usize>> {
        self.edit_set_index(key, xs, add, None, false, None)
    }
}

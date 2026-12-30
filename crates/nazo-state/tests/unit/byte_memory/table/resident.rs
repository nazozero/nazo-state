thread_local! {pub(super) static RELEASE:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};}
use super::*;
use crate::native::Native;
#[test]
fn retirement_releases_shard_before_destroying_set() {
    for key in [b"k".as_slice(), b"packed key longer than 16"] {
        for op in 0..8 {
            let db = Arc::new(ByteStore::new(1));
            let data: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
            let xs: Vec<_> = data.iter().map(|v| v.as_slice()).collect();
            let c = Native::new(db.as_ref());
            c.sadd(key, &xs).unwrap();
            c.sadd(key, &[xs[1]]).unwrap();
            let raw = db.get_owned(key).unwrap();
            if op == 4 {
                db.expire(
                    key,
                    Some(Instant::now() + std::time::Duration::from_millis(5)),
                )
                .unwrap();
            }
            let owner = db.clone();
            RELEASE.with(|probe| {
                probe.replace(Some(Box::new(move || {
                    assert!(owner.shards[0].table.try_read().is_some(), "op={op}");
                })))
            });
            match op {
                0 => db.set(key, b"replace"),
                1 => assert!(db.delete(key).unwrap()),
                2 => assert_eq!(db.take(key).unwrap(), raw),
                3 => assert_eq!(db.insert_bytes(key, vec![42; 4096]).unwrap(), raw),
                4 => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    db.sweep().unwrap();
                }
                5 => {
                    assert!(
                        db.edit_field::<1>(key, 0, |_| Ok(()), |_, _, _| Ok(()))
                            .unwrap()
                    );
                    assert_eq!(db.get_owned(key).unwrap(), raw);
                }
                6 => assert!(c.evict_if_eligible(key, false).unwrap()),
                _ => {
                    db.remove_many(vec![key.to_vec()]).unwrap();
                }
            }
            assert!(
                RELEASE.with(|probe| probe.take().is_none()),
                "no retirement op={op}"
            );
        }
    }
}
#[test]
fn canonical_across_sparse_boundary_and_repeated_promotion() {
    let db = ByteStore::new(4);
    let c = Native::new(&db);
    let data: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
    let xs: Vec<_> = data.iter().map(|x| x.as_slice()).collect();
    for k in [b"a".as_slice(), b"large physical key with suffix"] {
        c.sadd(k, &xs).unwrap();
        c.sadd(k, &[xs[0]]).unwrap();
        let mut n = xs.len();
        for m in [
            257, 129, 96, 65, 64, 63, 48, 32, 31, 10, 64, 65, 128, 256, 512,
        ] {
            if m < n {
                c.srem(k, &xs[m..n]).unwrap();
            } else {
                c.sadd(k, &xs[n..m]).unwrap();
            }
            n = m;
            let expected = crate::native::encode_set(&xs[..n].iter().copied().collect()).unwrap();
            let crate::Change::Put { value, .. } = expected else {
                panic!()
            };
            assert_eq!(db.get_owned(k).unwrap(), value);
            db.read(k, |raw| assert_eq!(raw, Some(value.as_slice())));
        }
    }
}
#[test]
fn deadline_heap_tracks_moves_ties_and_cancelled_minima() {
    let mut terms = MemberTimes::new();
    let mut model = std::collections::BTreeMap::new();
    for i in 0..4000u32 {
        let key = (i.wrapping_mul(37) % 193).to_be_bytes();
        let stamp = u64::from(i.wrapping_mul(53) % 29) + 1;
        if i % 7 == 0 {
            assert_eq!(terms.remove(&key), model.remove(&key).is_some());
        } else {
            terms.put(&key, stamp);
            model.insert(key, stamp);
        }
        assert_eq!(terms.get(&key), model.get(&key).copied());
        if i % 31 == 0 {
            let mut due = Vec::new();
            let next = terms.visit_due(0, stamp, &mut |k| due.push(k.to_vec()));
            due.sort_unstable();
            assert_eq!(
                due,
                model
                    .iter()
                    .filter(|(_, v)| **v < stamp)
                    .map(|(k, _)| k.to_vec())
                    .collect::<Vec<_>>()
            );
            assert_eq!(next, model.values().copied().filter(|&v| v >= stamp).min());
        }
    }
}
#[test]
fn sparse_expiry_uses_resident_members_without_snapshot() {
    let db = ByteStore::new(4);
    let c = Native::new(&db);
    let names: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
    let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
    let k = b"timed set with long key";
    let fresh = || {
        assert_eq!(
            db.read_set_index(k, |s| s.image.get().is_none()),
            Some(true)
        )
    };
    c.sadd(k, &xs).unwrap();
    c.sadd(k, &[b"extra"]).unwrap();
    let stamp = 2_000_000_000_000;
    let always = crate::native::SetExpireCondition::Always;
    assert_eq!(
        c.smember_expire(k, &[xs[0]], Some(stamp), always).unwrap(),
        [1]
    );
    fresh();
    assert_eq!(c.key_type(k).unwrap(), "set");
    fresh();
    assert!(c.sismember(k, xs[0]).unwrap());
    assert_eq!(
        c.smember_ttls(k, &[xs[0], xs[1]], true, false).unwrap(),
        [stamp as i64, -1]
    );
    fresh();
    db.sweep_native_expiry(&db, 16).unwrap();
    fresh();
    assert_eq!(c.sadd(k, &[xs[0], b"later"]).unwrap(), 1);
    fresh();
    assert_eq!(c.srem(k, &[xs[1]]).unwrap(), 1);
    fresh();
    assert!(c.smove(k, b"dest", xs[0]).unwrap());
    assert_eq!(
        c.smember_ttls(b"dest", &[xs[0]], true, false).unwrap(),
        [stamp as i64]
    );
    fresh();
    assert_eq!(db.read_set_index(k, |s| s.terms.is_none()), Some(true));
}
#[test]
fn staged_changes_publish_together_without_bytes() {
    let db = ByteStore::new(4);
    db.configure_access(crate::AccessConfig {
        mode: crate::AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })
    .unwrap();
    let k = b"overlapping member edits";
    let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
    let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
    let c = Native::new(&db);
    c.sadd(k, &xs).unwrap();
    c.sadd(k, &[b"keep"]).unwrap();
    for fail in [true, false] {
        let freq = db.key_memory(k).unwrap().frequency;
        let result = db
            .stage_members(
                crate::native::SetPlan {
                    physical: &[k],
                    member_keys: &[crate::native::RowUse::Members],
                    millis: &|| 0,
                    resident_only: false,
                    logical: &[k],
                    bound: 6,
                    changed: |_| {},
                    published: || {},
                },
                false,
                || panic!("unexpected apply error"),
                &mut |s, _| {
                    assert_eq!(
                        s.change_set_index(k, &[b"a", b"a", b"b"], true).unwrap()?,
                        2
                    );
                    assert_eq!(s.change_set_index(k, &[b"a", xs[0]], false).unwrap()?, 2);
                    s.visit_resident(k, &mut |v| {
                        let SetView::Overlay(_, map, n) = v else {
                            panic!()
                        };
                        assert_eq!(n, 257);
                        assert_eq!(map.len(), 2);
                    })?;
                    let _peek = crate::AccessNoTouch::enter();
                    s.visit_resident(k, &mut |_| {})?;
                    Ok(vec![crate::Change::Keep.into()])
                },
                |_, edits| {
                    let crate::TransactionEdit::ContainerDelta(d) = &edits[0] else {
                        panic!()
                    };
                    let ops = d.members();
                    assert_eq!(ops.len(), 2);
                    assert_eq!(ops[0].member, b"b");
                    assert_eq!(ops[1].member, xs[0]);
                    #[cfg(feature = "persistence")]
                    assert_eq!(ops[0].after, ops[1].before);
                    if fail {
                        Err(io::Error::other("rejected"))
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap();
        assert_eq!(result.is_err(), fail);
        assert_eq!(
            db.key_memory(k).unwrap().frequency,
            freq + if fail { 0 } else { 3 }
        );
        assert_eq!(c.sismember(k, xs[0]).unwrap(), fail);
        assert_eq!(c.sismember(k, b"b").unwrap(), !fail);
        assert_eq!(
            db.read_set_index(k, |s| s.image.get().is_none()),
            Some(true)
        );
    }
}
#[test]
fn only_scoped_hash_and_score_edits_copy_and_validate_predecessors() -> io::Result<()> {
    use crate::TransactionEdit;
    use crate::native::{FieldState, RowUse, SetPlan};

    fn edit(rows: &dyn SetBackend) -> io::Result<()> {
        rows.edit_hash(b"h", &mut |_, _| {
            Ok(smallvec::smallvec![(
                b"field".to_vec(),
                FieldState::Value(b"new".to_vec(), 0)
            )])
        })
        .unwrap()?;
        rows.edit_scores(b"z", &mut |_, _| {
            Ok(smallvec::smallvec![(b"member".to_vec(), Some(2.0))])
        })
        .unwrap()
    }

    let db = ByteStore::new(4);
    let api = Native::new(&db);
    let fields: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
    let pairs: Vec<_> = fields
        .iter()
        .map(|k| (k.as_slice(), b"x".as_slice()))
        .collect();
    let scores: Vec<_> = fields.iter().map(|k| (0.0, k.as_slice())).collect();
    let large = vec![7; 128 * 1024];
    api.hset_multiple(b"h", &pairs)?;
    api.hset(b"h", b"field", &large)?;
    api.zadd_multiple(b"z", &scores)?;
    api.zadd(b"z", b"member", 1.0)?;

    let keys = [b"h".as_slice(), b"z"];
    let fixed = db.stage_members(
        SetPlan {
            physical: &keys,
            logical: &keys,
            member_keys: &[RowUse::Fields, RowUse::Scores],
            bound: 1,
            changed: |_| {},
            published: || panic!("rejected batch published"),
            millis: &|| 0,
            resident_only: false,
        },
        true,
        || panic!("rejected batch applied"),
        &mut |rows, _| {
            edit(rows)?;
            Ok(keys.map(|_| crate::Change::Keep.into()).into())
        },
        |_, edits| {
            let [
                TransactionEdit::ContainerDelta(h),
                TransactionEdit::ContainerDelta(z),
            ] = edits
            else {
                panic!("missing resident edits")
            };
            assert!(matches!(&h.effects, Effects::Fields { previous, .. } if previous.is_empty()));
            assert!(matches!(&z.effects, Effects::Scores { previous, .. } if previous.is_empty()));
            Err(io::Error::other("reject"))
        },
    );
    assert_eq!(fixed.unwrap().unwrap_err().to_string(), "reject");
    assert_eq!(api.hget(b"h", b"field")?.unwrap(), large);
    assert_eq!(api.zscore(b"z", b"member")?, Some(1.0));

    for invalid in [Some(0), Some(1), None] {
        let result = db.transaction_scope_after(
            |read| {
                let mut sets = ScopedSets::new(|_| {});
                for key in keys {
                    assert!(sets.bind(key, read.scope_entry(key), 0, 1));
                }
                edit(sets.backend().unwrap())?;
                let mut edits = Vec::new();
                sets.finish(|row, mut edit| {
                    let TransactionEdit::ContainerDelta(delta) = &mut edit else {
                        panic!("missing scoped delta")
                    };
                    match &mut delta.effects {
                        Effects::Fields { previous, .. } => {
                            assert_eq!(previous[0].as_ref().unwrap().0, large);
                            if invalid == Some(row) {
                                previous.clear();
                            }
                        }
                        Effects::Scores { previous, .. } => {
                            assert_eq!(previous.as_slice(), &[Some(1.0)]);
                            if invalid == Some(row) {
                                previous[0] = Some(3.0);
                            }
                        }
                        _ => panic!("unexpected scoped delta"),
                    }
                    edits.push((keys[row].to_vec(), edit));
                })?;
                Ok((edits, ()))
            },
            |_, _| {
                assert!(invalid.is_none());
                Ok(())
            },
            || assert!(invalid.is_none()),
        );
        if invalid.is_some() {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        } else {
            result?;
        }
    }
    assert_eq!(api.hget(b"h", b"field")?.unwrap(), b"new");
    assert_eq!(api.zscore(b"z", b"member")?, Some(2.0));
    Ok(())
}

#[test]
fn staged_expiry_removes_only_due_predecessors_and_respects_commit_failure() {
    let db = ByteStore::new(4);
    let key = b"timed";
    let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
    let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
    let c = Native::new(&db);
    c.sadd(key, &xs).unwrap();
    c.sadd(key, &[b"keep"]).unwrap();
    let at = 2_000_000_000_000;
    c.smember_expire(
        key,
        &xs[..16],
        Some(at),
        crate::native::SetExpireCondition::Always,
    )
    .unwrap();
    for fail in [true, false] {
        let result = db
            .stage_members(
                crate::native::SetPlan {
                    physical: &[key],
                    logical: &[key],
                    member_keys: &[crate::native::RowUse::Members],
                    bound: 2,
                    changed: |_| {},
                    published: || {},
                    millis: &|| at + 1,
                    resident_only: false,
                },
                false,
                || panic!("unexpected apply error"),
                &mut |s, _| {
                    let v = s.staged_members(key).unwrap();
                    assert_eq!(v.purge(at), Some(at));
                    assert_eq!(s.change_set_index(key, &[xs[0]], true).unwrap()?, 1);
                    assert_eq!(s.change_set_index(key, &[xs[1]], true).unwrap()?, 1);
                    assert_eq!(v.state(xs[0]), MemberState::Permanent);
                    assert_eq!(s.staged_set(key), Some((243, None)));
                    Ok(vec![crate::Change::Keep.into()])
                },
                |_, edits| {
                    let crate::TransactionEdit::ContainerDelta(d) = &edits[0] else {
                        panic!()
                    };
                    assert_eq!(d.members().len(), 16);
                    if fail {
                        Err(io::Error::other("rejected"))
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap();
        assert_eq!(result.is_err(), fail);
        assert_eq!(
            db.read_set_index(key, |s| (s.image.get().is_none(), s.count(), s.has_terms())),
            Some((true, if fail { 257 } else { 243 }, fail))
        );
    }
}
#[test]
fn deletion_cuts_off_the_base_and_discards_private_deadlines() {
    let db = ByteStore::new(4);
    let key = b"set";
    let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
    let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
    let c = Native::new(&db);
    c.sadd(key, &xs).unwrap();
    c.sadd(key, &[b"keep"]).unwrap();
    for fail in [true, false] {
        let result = db
            .stage_members(
                crate::native::SetPlan {
                    physical: &[key],
                    logical: &[key],
                    member_keys: &[crate::native::RowUse::Members],
                    bound: 4,
                    changed: |_| {},
                    published: || {},
                    millis: &|| 0,
                    resident_only: false,
                },
                false,
                || panic!("unexpected apply error"),
                &mut |s, _| {
                    let v = s.staged_members(key).unwrap();
                    assert!(v.assign(xs[0], MemberState::present(100)));
                    v.finish();
                    assert!(v.remove_key());
                    assert!(!v.remove_key());
                    assert_eq!(v.state(xs[0]), MemberState::Absent);
                    assert!(v.assign(xs[0], MemberState::Permanent));
                    v.finish();
                    assert_eq!(s.staged_set(key), Some((1, None)));
                    assert_eq!(v.state(xs[1]), MemberState::Absent);
                    Ok(vec![crate::Change::Keep.into()])
                },
                |_, edits| {
                    assert!(
                        matches!(&edits[0],crate::TransactionEdit::Put {value,..} if value.len()<32)
                    );
                    if fail {
                        Err(io::Error::other("rejected"))
                    } else {
                        Ok(())
                    }
                },
            )
            .unwrap();
        assert_eq!(result.is_err(), fail);
        if fail {
            assert_eq!(
                db.read_set_index(key, |s| s.image.get().is_none()),
                Some(true)
            );
        }
        assert_eq!(c.scard(key).unwrap(), if fail { 257 } else { 1 });
        assert!(c.sismember(key, xs[0]).unwrap());
        assert_eq!(c.sismember(key, xs[1]).unwrap(), fail);
    }
}
#[test]
fn failed_publish_keeps_the_predecessor() {
    let db = ByteStore::new(4);
    let k = b"published";
    let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
    let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
    let c = Native::new(&db);
    c.sadd(k, &xs).unwrap();
    c.sadd(k, &[b"live"]).unwrap();
    let h = db.hash.hash_bytes(k);
    std::thread::scope(|scope| {
        let (ready, recv) = std::sync::mpsc::channel();
        let (done, ack) = std::sync::mpsc::channel();
        let db = &db;
        let reader = scope.spawn(move || {
            recv.recv().unwrap();
            assert!(db.shards[db.shard_id(h)].table.try_read().is_none());
            done.send(()).unwrap();
            assert!(!Native::new(db).sismember(k, b"pending").unwrap());
        });
        let mut fail = |edits: &[MemberEdit], _: Option<Instant>| {
            assert_eq!(edits.len(), 1);
            ready.send(()).unwrap();
            ack.recv().unwrap();
            Err(io::Error::other("commit failed"))
        };
        assert!(
            db.edit_set_index(
                k,
                &[b"pending"],
                true,
                Some((false, &mut fail)),
                false,
                None
            )
            .unwrap()
            .is_err()
        );
        reader.join().unwrap();
    });
    assert_eq!(c.scard(k).unwrap(), 257);
}
fn assert_charges(db: &ByteStore, key: &[u8]) {
    db.shrink_to_fit();
    let before = db.memory_usage();
    let rows = db.shards[0].table.read();
    assert_eq!(
        rows.heap.allocated,
        rows.heap
            .rows
            .iter()
            .fold(super::super::Footprint::default(), |a, r| a + r
                .body
                .footprint())
    );
    assert_eq!(
        rows.long.allocated,
        rows.long
            .rows
            .iter()
            .fold(super::super::Footprint::default(), |a, r| a + r
                .body
                .footprint())
    );
    drop(rows);
    let raw = db.get_owned(key);
    assert_eq!(
        before.payload_bytes,
        raw.as_ref().map_or(0, |v| v.len() + key.len())
    );
    db.shrink_to_fit();
    assert_eq!(db.memory_usage().allocated_bytes, before.allocated_bytes);
}

#[test]
fn native_charges_follow_growth_images_and_retirement() {
    for key in [b"k".as_slice(), b"packed key longer than 16"] {
        let db = ByteStore::new(1);
        let api = Native::new(&db);
        let names: Vec<_> = (0u32..4096).map(u32::to_be_bytes).collect();
        let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
        api.sadd(key, &xs).unwrap();
        for i in [4096usize, 3100, 512, 64, 31, 0] {
            if i == xs.len() {
                api.sadd(key, &[xs[0]]).unwrap();
            } else {
                api.srem(key, &xs[i..]).unwrap();
            }
            assert_charges(&db, key);
        }
    }
}

#[test]
fn scoped_first_edit_adopts_the_directory_only_after_commit() {
    let db = ByteStore::new(4);
    let native = Native::new(&db);
    let members: Vec<_> = (0_u32..512).map(u32::to_be_bytes).collect();
    let names: Vec<_> = members.iter().map(|x| x.as_slice()).collect();
    for key in [b"s".as_slice(), b"packed key beyond sixteen bytes"] {
        native.sadd(key, &names).unwrap();
        let raw = db.get_owned(key).unwrap();
        assert!(db.read_set_index(key, |_| ()).is_none());
        for fail in [true, false] {
            let result = db.transaction_scope_after(
                |read| {
                    read.prepare_set_peers(&mut std::iter::once(key));
                    let mut sets = ScopedSets::new(|_| {});
                    assert!(sets.bind(key, read.scope_entry(key), 0, 1));
                    assert_eq!(
                        sets.backend()
                            .unwrap()
                            .change_set_index(key, &[b"x"], true)
                            .unwrap()?,
                        1
                    );
                    let mut edits = Vec::new();
                    sets.finish(|_, e| edits.push((key.to_vec(), e)))?;
                    Ok((edits, ()))
                },
                |_, edits| {
                    assert!(matches!(
                        &edits[0].1,
                        crate::TransactionEdit::ContainerDelta(_)
                    ));
                    if fail {
                        Err(io::Error::other("refuse publication"))
                    } else {
                        Ok(())
                    }
                },
                || {},
            );
            assert_eq!(result.is_err(), fail);
            if fail {
                assert!(db.read_set_index(key, |_| ()).is_none());
                assert_eq!(db.get_owned(key).unwrap(), raw);
            }
        }
        assert_eq!(
            db.read_set_index(key, |s| (s.count(), s.image.get().is_none())),
            Some((513, true))
        );
        assert!(native.sismember(key, b"x").unwrap());
        assert_eq!(native.scard(key).unwrap(), 513);
        let encoded = db.get_owned(key).unwrap();
        db.set(key, &encoded);
        assert_eq!(native.scard(key).unwrap(), 513);
    }
}
#[test]
fn overlapping_images_and_demotion() {
    let db = ByteStore::new(4);
    let c = Native::new(&db);
    let keys: &[&[u8]] = &[b"a", b"this key is deliberately long"];
    let names: Vec<_> = (0u32..256).map(u32::to_le_bytes).collect();
    let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
    for &k in keys {
        assert_eq!(c.sadd(k, &xs).unwrap(), 256);
        assert_eq!(c.sadd(k, &[b"new", b"new"]).unwrap(), 1);
        assert_eq!(c.scard(k).unwrap(), 257);
        assert!(c.sismember(k, b"new").unwrap());
        assert_eq!(c.smembers(k).unwrap().len(), 257);
        assert_eq!(
            db.read_set_index(k, |s| s.image.get().is_none()),
            Some(true)
        );
    }
    let before = db.memory_usage();
    let (a, b) = db
        .transaction_scope(|view| {
            let x = view.entry(keys[0]).unwrap().value;
            let y = view.entry(keys[1]).unwrap().value;
            assert_eq!(x, y);
            assert!(std::ptr::eq(x, view.entry(keys[0]).unwrap().value));
            Ok((vec![], (x.to_vec(), y.to_vec())))
        })
        .unwrap();
    let cached = db.memory_usage();
    assert_eq!(
        cached.allocated_bytes - before.allocated_bytes,
        a.len() + b.len() + keys[1].len()
    );
    db.shrink_to_fit();
    for &k in keys {
        assert_eq!(
            db.read_set_index(k, |s| s.image.get().is_none()),
            Some(true)
        );
        assert_eq!(db.get_owned(k).unwrap(), a);
        assert_eq!(
            db.read_set_index(k, |s| s.image.get().is_none()),
            Some(true)
        );
        db.read(k, |v| assert_eq!(v, Some(a.as_slice())));
        assert_eq!(c.srem(k, &[b"new", b"new"]).unwrap(), 1);
        assert_eq!(
            db.read_set_index(k, |s| s.image.get().is_none()),
            Some(true)
        );
        assert_ne!(db.get_owned(k).unwrap(), a);
        db.set(k, &a);
        assert_eq!(c.scard(k).unwrap(), 257);
        assert_eq!(c.srem(k, &xs[..230]).unwrap(), 230);
        assert_eq!(c.scard(k).unwrap(), 27);
        assert_eq!(db.read_set_index(k, |_| ()), None);
        assert!(db.delete(k).unwrap());
    }
    assert_eq!(db.memory_usage().payload_bytes, 0);
}

#[test]
fn split_overlap_expire_and_pop() {
    use crate::native::{SetBackend, SetExpireCondition, SetView};
    let db = ByteStore::new(8);
    let c = Native::new(&db);
    let mut data = std::collections::BTreeSet::new();
    for i in 0u32..2048 {
        let mut x = vec![0; (i % 12) as usize];
        x.extend_from_slice(&i.to_le_bytes());
        data.insert(x);
    }
    data.insert(Vec::new());
    let xs: Vec<_> = data.iter().map(Vec::as_slice).collect();
    for k in [b"a", b"b"] {
        c.sadd(k, &xs[..200]).unwrap();
        for &x in xs[200..].iter().rev() {
            assert_eq!(c.sadd(k, &[x, x]).unwrap(), 1);
        }
        assert_eq!(
            c.smembers(k)
                .unwrap()
                .iter()
                .map(Vec::as_slice)
                .collect::<Vec<_>>(),
            xs
        );
    }
    let mut seen = Vec::new();
    let mut collect = |x: &[u8]| {
        seen.push(x.to_vec());
        Ok(())
    };
    assert_eq!(
        db.intersection(&[b"a", b"b", b"a"], 0, Some(&mut collect))
            .unwrap(),
        Some(xs.len())
    );
    assert!(seen.iter().map(Vec::as_slice).eq(xs.iter().copied()));
    db.transaction_scope(|v| {
        assert!(matches!(v.set_view(b"a"), SetView::Resident(_)));
        Ok((vec![], ()))
    })
    .unwrap();
    assert_eq!(
        c.spop_count(b"a", 1, |n| n / 2).unwrap(),
        vec![xs[xs.len() / 2]]
    );
    assert_eq!(
        db.read_set_index(b"a", |s| s.image.get().is_none()),
        Some(true)
    );
    assert_eq!(
        c.smember_expire(b"a", &[xs[2]], Some(1), SetExpireCondition::Always)
            .unwrap(),
        [2]
    );
    assert!(!c.sismember(b"a", xs[2]).unwrap());
    assert_eq!(c.scard(b"a").unwrap(), xs.len() - 2);
}

#[test]
#[cfg(all(
    target_pointer_width = "64",
    target_arch = "x86_64",
    target_os = "linux"
))]
fn resident_layout_matches_performance_baseline() {
    assert_eq!(size_of::<Payload<Vec<u8>>>(), 24);
    assert_eq!(size_of::<Payload<Box<[u8]>>>(), 16);
    assert_eq!(size_of::<Container>(), 200);
    assert_eq!(size_of::<Leaf>(), 56);
    assert_eq!(size_of::<Directory<Leaf>>(), 104);
    assert_eq!(size_of::<NativeSet>(), 104);
    assert_eq!(size_of::<NativeHash>(), 104);
    assert_eq!(size_of::<NativeZSet>(), 104);
    assert_eq!(size_of::<NativeSequence>(), 192);
}

#[test]
fn rebuilding_inactive_indexes_does_not_serialize_resident_values() {
    let db = ByteStore::new(4);
    let native = Native::new(&db);
    let data: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
    let members: Vec<_> = data.iter().map(|x| x.as_slice()).collect();
    for key in [b"k".as_slice(), b"packed key longer than 16"] {
        native.sadd(key, &members).unwrap();
        native.sadd(key, &[b"last"]).unwrap();
        assert_eq!(
            db.read_set_index(key, |s| s.image.get().is_none()),
            Some(true)
        );
        #[cfg(all(feature = "search", feature = "persistence"))]
        db.rebuild_search_cache();
        db.mark_native_expiry_rebuild();
        db.sweep_native_expiry(&db, 16).unwrap();
        assert_eq!(
            db.read_set_index(key, |s| s.image.get().is_none()),
            Some(true)
        );
    }
}

#[test]
fn resident_edits_preserve_charges_and_protection_across_bucket_boundaries() -> io::Result<()> {
    for len in [16, 17] {
        let key = &b"12345678901234567"[..len];
        for kind in ["hash", "scores", "list"] {
            let db = ByteStore::new(1);
            let api = Native::new(&db);
            for i in 0u32..512 {
                let name = i.to_be_bytes();
                match kind {
                    "hash" => api.hset(key, &name, &[b'x'; 64])?,
                    "scores" => api.zadd(key, &name, f64::from(i))?,
                    _ => api.lpush(key, &[&name])?,
                };
                if i == 0 {
                    api.set_no_evict(key, true)?;
                }
                if matches!(i, 63 | 127 | 511) {
                    assert_charges(&db, key);
                    assert_eq!(api.no_evict(key)?, Some(true));
                }
            }
            for i in (0u32..512).rev() {
                let name = i.to_be_bytes();
                match kind {
                    "hash" => assert_eq!(api.hdel(key, &[&name])?, 1),
                    "scores" => assert_eq!(api.zrem(key, &[&name])?, 1),
                    _ => assert_eq!(api.lpop(key)?.as_deref(), Some(name.as_slice())),
                }
                if matches!(i, 128 | 64 | 63 | 1 | 0) {
                    assert_charges(&db, key);
                    assert_eq!(api.no_evict(key)?, (i > 0).then_some(true));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn staged_set_demotion_preserves_key_and_protection() -> io::Result<()> {
    let names: Vec<_> = (0u32..128).map(u32::to_be_bytes).collect();
    let items: Vec<_> = names.iter().map(|item| item.as_slice()).collect();
    for len in [16, 17] {
        let key = &b"12345678901234567"[..len];
        let db = ByteStore::new(1);
        let api = Native::new(&db);
        api.sadd(key, &items)?;
        api.sadd(key, &[b"keep"])?;
        api.set_no_evict(key, true)?;
        let _image = db.get_owned(key).unwrap();
        assert_eq!(
            db.read_set_index(key, |s| s.image.get().is_some()),
            Some(true)
        );
        db.stage_members(
            crate::native::SetPlan {
                physical: &[key],
                logical: &[key],
                member_keys: &[crate::native::RowUse::Members],
                bound: items.len(),
                changed: |_| {},
                published: || {},
                millis: &|| 0,
                resident_only: false,
            },
            false,
            || panic!("unexpected apply error"),
            &mut |staged, _| {
                assert_eq!(
                    staged.change_set_index(key, &items, false).unwrap()?,
                    items.len()
                );
                Ok(vec![crate::Change::Keep.into()])
            },
            |_, _| Ok(()),
        )
        .unwrap()?;
        assert_eq!(db.read_set_index(key, |_| ()), None);
        assert_eq!(api.smembers(key)?, [b"keep".to_vec()]);
        assert_eq!(api.no_evict(key)?, Some(true));
        assert_charges(&db, key);
    }
    Ok(())
}

#[test]
fn staging_rejects_counts_beyond_the_native_width_or_host_width() {
    let max = u32::MAX as usize;
    assert!(count_fits(max - 1, 1));
    assert!(!count_fits(max, 1));
    assert!(!count_fits(1, usize::MAX));
}

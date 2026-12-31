use super::*;
#[test]
fn page_addition_uses_the_same_record_and_preserves_the_group_trailer() -> io::Result<()> {
    let raw = crate::ByteStore::new(1);
    let api = crate::native::Native::new(&raw);
    let fields = [(b"".as_slice(), b"".as_slice()), (b"a\0b", &[0x7f; 4096])];
    api.xadd(b"x", b"1-0", &fields)?;
    let log = addition((1, 0), &fields, StreamConfig::default())?;
    let (payload, encoded) = super::super::record_size(&fields)?;
    assert_eq!(payload, 4099);
    assert_eq!(log.len(), 17 + encoded);
    let value = raw.get_owned(b"x").unwrap();
    let packed = open(Some(&value))?;
    assert_eq!(&log[17..], &packed.records.data[..encoded]);

    api.xadd(b"x", b"2-0", &[(b"f", b"v")])?;
    let mut value = raw.get_owned(b"x").unwrap();
    assert!(!open(Some(&value))?.spare.is_empty());
    let mut directory = groups::Groups::new();
    directory.insert(b"g\0roup".to_vec(), Default::default());
    let trailer = groups::encode_directory(&directory)?;
    groups::suffix(&mut value, &trailer);
    let packed = open(Some(&value))?;
    assert_eq!(packed.groups, trailer);
    assert!(!packed.spare.is_empty());
    assert_eq!(Pages::load(&value)?.head.spare, packed.spare.len());
    let end = HEADER + packed.records.data.len();
    value[end] = 1;
    assert!(Pages::load(&value).is_err());
    value[end] = 0;
    let len = value.len();
    value[len - 4..].fill(0);
    assert!(open(Some(&value)).is_err());
    Ok(())
}

#[test]
fn append_payload_limit_is_checked_before_allocating_a_record() {
    let block = vec![0u8; 1 << 20];
    let fields = vec![(b"".as_slice(), block.as_slice()); 1025];
    assert_eq!(
        super::super::record_payload(&fields[..1024]).unwrap(),
        1 << 30
    );
    assert!(super::super::record_size(&fields).is_err());
}

#[test]
fn incremental_ids_roundtrip_and_revert_to_plain_on_overflow() {
    for (ms, seq, width) in [
        (65536u64, 65535u64, 2),
        (65537, 1, 2),
        (130, 65536, 2),
        (130, 0, 3),
    ] {
        let mut records = Vec::new();
        let mut page = None;
        for id in (1..128).map(|x| (x, 0)).chain([(ms, seq)]) {
            let mut row = Vec::new();
            row.extend_from_slice(&id.0.to_le_bytes());
            row.extend_from_slice(&id.1.to_le_bytes());
            append(
                &mut row,
                if id == (ms, seq) && width == 3 {
                    b"abc"
                } else {
                    b"ab"
                },
            )
            .unwrap();
            records.extend_from_slice(&row);
            let next = match page.take() {
                None => Page::new(1, row.into(), Box::default(), 22),
                Some(ref prev) => Page::appended(prev, id, &row, Box::default()).unwrap(),
            };
            assert_eq!(next.canonical().unwrap().data.as_ref(), records);
            page = Some(next)
        }
        assert_eq!(page.unwrap().saved() != 0, ms == 65536);
    }
}
#[test]
fn sealed_id_limits_preserve_exact_bytes_and_seek() {
    for (delta, seq, compact) in [
        (65535u64, 65535u64, true),
        (65536, 1, false),
        (1, 65536, false),
    ] {
        let mut data = Vec::new();
        for i in 0..8u64 {
            let ms = if i == 7 { 100 + delta } else { 100 };
            data.extend_from_slice(&ms.to_le_bytes());
            data.extend_from_slice(&(if i == 7 { seq } else { i }).to_le_bytes());
            append(&mut data, b"kv").unwrap();
        }
        let page = Page::new(8, data.clone().into(), Box::default(), 22).seal();
        assert_eq!(page.saved() != 0, compact);
        assert_eq!(page.canonical().unwrap().data.as_ref(), data);
        assert_eq!(page.position((100 + delta, seq)).unwrap(), Some((7, 22, 0)));
        assert_eq!(page.position((100, 5)).unwrap().unwrap().0, 5);
    }
}
#[test]
fn point_reads_follow_staged_page_visibility_in_both_directions() {
    let db = crate::ByteStore::new(1);
    let api = crate::native::Native::new(&db);
    for i in 1..=320 {
        api.xadd(b"x", format!("{i}-0").as_bytes(), &[(b"k", b"v")])
            .unwrap();
    }
    let base = db.read(b"x", |v| Pages::load(v.unwrap()).unwrap());
    assert!(base.pages.len() > 1);
    assert!(base.head.saved > 0);
    let mut delta = base.patch();
    for i in 1..=150 {
        delta.delete(&base, (i, 0)).unwrap();
    }
    for rev in [false, true] {
        for i in [0, 1, 99, 150, 151, 199, 319, 320, 321] {
            let id = (i, 0);
            for (low, high) in [(false, false), (true, false), (false, true)] {
                let bounds = StreamRange {
                    low: (id, low),
                    high: (id, high),
                };
                let mut seen = 0;
                let count = base
                    .view(Some(&delta))
                    .range(bounds, Some(1), rev, |got, _| {
                        assert_eq!(got, format!("{i}-0").as_bytes());
                        seen += 1;
                        Ok(())
                    })
                    .unwrap();
                assert_eq!(count, Some(seen));
                assert_eq!(seen, usize::from(!low && !high && (151..=320).contains(&i)));
            }
        }
    }
}
#[test]
fn direct_marks_match_staged_replay() {
    let db = crate::ByteStore::new(1);
    let api = crate::native::Native::new(&db);
    for i in 1..=320 {
        api.xadd(b"x", format!("{i}-0").as_bytes(), &[(b"k", b"v")])
            .unwrap();
    }
    let load = || db.read(b"x", |v| Pages::load(v.unwrap()).unwrap());
    let (mut live, mut other) = (load(), load());
    for i in (2..60).step_by(2) {
        let mut n = 0;
        let ids = [(i, 0)];
        let mut req = StreamEdit {
            action: Action::Delete(&ids, &mut n),
            trim: None,
        };
        let DeletePlan::Mark(mark) = live.plan(&mut req).unwrap() else {
            panic!()
        };
        let mut patch = other.patch();
        patch.apply(&other, &mark.log()).unwrap();
        other.publish(&patch);
        live.publish_mark(mark);
        assert!(matches!(live.plan(&mut req).unwrap(), DeletePlan::Missing));
        assert_eq!(n, 0);
        let mut a = Vec::new();
        live.write(&mut a).unwrap();
        let mut b = Vec::new();
        other.write(&mut b).unwrap();
        assert_eq!(a, b);
        assert_eq!(live.len(), a.len());
    }
}
#[test]
fn only_live_deletes_enter_redo_and_replay_is_strict() {
    let db = crate::ByteStore::new(1);
    let api = crate::native::Native::new(&db);
    for id in [(1, 0), (3, 1), (u64::MAX, u64::MAX)] {
        let name = format!("{}-{}", id.0, id.1);
        assert_eq!(
            api.xadd(b"x", name.as_bytes(), &[(b"k", b"v")]).unwrap(),
            name.as_bytes()
        );
    }
    let base = db.read(b"x", |v| Pages::load(v.unwrap()).unwrap());
    let mut edit = base.patch();
    let mut count = 0;
    edit.edit(
        &base,
        &mut StreamEdit {
            action: Action::Delete(&[(0, 1), (1, 0), (2, 0), (3, 1), (3, 2)], &mut count),
            trim: None,
        },
    )
    .unwrap();
    assert_eq!(count, 2);
    let mut replay = base.patch();
    replay.apply(&base, &edit.log).unwrap();
    assert_eq!(base.view(Some(&replay)).count(), 1);
    assert!(replay.apply(&base, &edit.log).is_err());
    assert_eq!(api.xdel(b"x", &[b"3-1", b"2-0", b"3-1"]).unwrap(), 1);
}

#[test]
fn producer_expiry_preserves_arrival_order_without_missing_older_ids() {
    use crate::native::stream::{StreamConfig, idempotency::Registry};
    let mut registry = Registry::configured(StreamConfig::default());
    let window = registry.duration * 1000;
    registry.insert(b"p", b"new", (100, 0));
    registry.insert(b"p", b"old", (1, 0));
    registry.insert(b"p", b"middle", (40, 0));
    assert_eq!(registry.expire(window), (false, Some(window + 1)));
    assert_eq!(registry.expire(window + 1), (true, Some(window + 40)));
    assert_eq!(registry.lookup(b"p", b"old"), None);
    assert_eq!(
        registry.producers[b"p".as_slice()].front().unwrap().0,
        b"new"
    );
    assert_eq!(registry.expire(window + 100), (true, None));
    assert_eq!(registry.info().producers, 0);
}

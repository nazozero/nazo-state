use nazo_state::{ByteStore, native::Native};

const LARGE: i64 = 1_i64 << 32;

#[test]
fn large_start_does_not_wrap_to_the_first_byte() {
    let db = ByteStore::new(1);
    let native = Native::new(&db);
    native.append(b"k", b"abc").unwrap();
    assert!(native.getrange(b"k", LARGE, -1).unwrap().is_empty());
    assert_eq!(native.getrange(b"k", 1, LARGE).unwrap(), b"bc");
}

#[test]
fn large_remove_limits_match_for_compact_and_paged_lists() {
    let db = ByteStore::new(1);
    let native = Native::new(&db);
    for length in [2, 256] {
        for count in [LARGE, -LARGE, i64::MIN] {
            native.rpush(b"k", &vec![b"x" as &[u8]; length]).unwrap();
            assert_eq!(native.lrem(b"k", count, b"x").unwrap(), length);
        }
    }
}

#[test]
fn sparse_ring_retains_the_last_entry_when_shrinking() {
    let db = ByteStore::new(1);
    let native = Native::new(&db);
    native.arset(b"k", LARGE as u64, &[b"a"]).unwrap();
    assert_eq!(native.arring(b"k", LARGE as u64, &[b"b"]).unwrap(), 1);
    native
        .read_array(b"k", |view| {
            assert_eq!(view.get(0)?, Some(b"a".as_slice()));
            assert_eq!(view.get(1)?, Some(b"b".as_slice()));
            Ok(())
        })
        .unwrap();
}

#[cfg(feature = "vector")]
#[test]
fn large_vector_limits_return_all_members() {
    let db = ByteStore::new(1);
    let native = Native::new(&db);
    native.vadd(b"k", b"x", &[1., 2.]).unwrap();
    assert_eq!(native.vrange(b"k", b"-", b"+", LARGE).unwrap(), [b"x"]);
    assert_eq!(native.vrandmember(b"k", LARGE).unwrap(), [b"x"]);
}

#[test]
fn high_offset_bits_cannot_alias_a_valid_set_record() {
    let db = ByteStore::new(1);
    let mut raw = vec![0xff, b'S'];
    raw.extend_from_slice(&64_u32.to_le_bytes());
    for block in 1..4 {
        raw.extend_from_slice(&((1_u64 << 32) + block * 16 * 5).to_le_bytes());
    }
    for member in 0..64 {
        raw.extend_from_slice(&1_u32.to_le_bytes());
        raw.push(member);
    }
    db.set(b"s", &raw);
    assert!(Native::new(&db).sismember(b"s", &[47]).is_err());
}

#[cfg(feature = "search")]
#[test]
fn substring_limit_is_clamped_before_narrowing() {
    use nazo_state::native::search::expression::Expr;
    let expr = Expr::parse(b"substr('abc', 1, 4294967296)").unwrap();
    assert_eq!(expr.evaluate(&|_| None).unwrap().output().unwrap(), b"bc");
}

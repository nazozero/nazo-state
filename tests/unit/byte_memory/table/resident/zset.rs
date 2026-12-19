use crate::{
    ByteStore, Change,
    native::{Native, encode_sorted_set},
};
use std::collections::BTreeMap;

#[test]
fn score_order_and_lazy_images_follow_dense_id_relocations() {
    let db = ByteStore::new(4);
    let api = Native::new(&db);
    let k = b"long-key-for-zset\0and-suffix";
    let members: Vec<_> = (0..1300u32)
        .map(|j| {
            if j == 0 {
                return vec![];
            }
            let mut v = vec![0; (j % 57) as usize];
            v.extend_from_slice(&j.to_be_bytes());
            v
        })
        .collect();
    let mut data = BTreeMap::new();
    let mut seed = 17u64;
    for i in 0..14000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let m = members[if i < 1300 {
            i
        } else if i >= 12700 {
            i - 12700
        } else {
            (seed >> 32) as usize % members.len()
        }]
        .as_slice();
        if i >= 12700 || (i >= 1300 && seed % 3 == 1) {
            assert_eq!(
                api.zrem(k, &[m]).unwrap(),
                usize::from(data.remove(m).is_some())
            );
        } else {
            let s = match seed % 77 {
                0 => f64::INFINITY,
                1 => f64::NEG_INFINITY,
                v => (v % 11) as f64,
            };
            assert_eq!(
                api.zadd(k, m, s).unwrap(),
                usize::from(data.insert(m, s).is_none())
            );
        }
        if i % 211 == 0 || [95, 96, 127, 128, 129, 1299].contains(&i) {
            let Change::Put { value, .. } = encode_sorted_set(data.clone()).unwrap() else {
                panic!()
            };
            assert_eq!(db.get_owned(k).unwrap(), value);
            db.get(k, |v| assert_eq!(v.unwrap(), value)).unwrap();
            let mut rows: Vec<_> = data.iter().map(|(&m, &s)| (m.to_vec(), s)).collect();
            rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            assert_eq!(api.zrange_withscores(k, 0, -1).unwrap(), rows);
            assert_eq!(api.zcard(k).unwrap(), rows.len());
            assert!(api.zadd(k, m, f64::NAN).is_err());
            db.set(k, &value);
        }
    }
    assert!(db.get_owned(k).is_none());
}

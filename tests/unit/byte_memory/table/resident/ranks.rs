use super::*;
#[test]
fn widening_an_offset_does_not_change_other_members_or_ranks() {
    let mut rows = Ranks::<32>::with_capacity(1024);
    let mut keys: Vec<_> = (0..1010u32).map(|k| k.to_be_bytes().to_vec()).collect();
    keys[256].push(0);
    keys[579].resize(65535, 7);
    keys[1009].resize(80000, 1);
    for (i, k) in keys.iter().enumerate() {
        assert!(rows.set(k, i as f64));
    }
    for i in [10, 1009, 579, 256, 0, 1, 2] {
        assert!(rows.delete(&keys[i]));
        assert_eq!(rows.score(&keys[i]), None);
        for j in 0..rows.len() {
            let (member, score) = rows.nth(j);
            assert_eq!(member, keys[score as usize]);
            assert_eq!(rows.rank(member, score), j);
        }
        assert_eq!(
            rows.allocated,
            rows.pages.iter().map(Page::bytes).sum::<usize>()
        );
    }
}

use super::*;

fn aligned_bits(
    columns: &[Vec<Sample>],
    reverse: bool,
    count: Option<usize>,
) -> Vec<(u64, Vec<u64>)> {
    let rows = read::aligned(columns);
    let mut rows: Vec<_> = rows
        .into_iter()
        .map(|(timestamp, values)| (timestamp, values.into_iter().map(f64::to_bits).collect()))
        .collect();
    if reverse {
        rows.reverse();
    }
    rows.truncate(count.unwrap_or(usize::MAX));
    rows
}

#[test]
fn native_count_trimming_matches_the_original_alignment_oracle() {
    let nan = f64::from_bits(0x7ff8_1234_5678_9abc);
    let mut cases = vec![
        Vec::new(),
        vec![Vec::new(), Vec::new()],
        vec![vec![(1, 1.), (7, -0.)], vec![(3, 3.), (9, nan)]],
        vec![
            vec![(7, 1.), (1, 2.), (7, nan), (5, 4.)],
            vec![(5, 5.), (2, 6.), (5, -0.)],
        ],
        vec![
            vec![(u64::MAX, 1.), (0, 2.)],
            vec![(9_007_199_254_740_993, 3.)],
        ],
    ];
    let mut state = 0x8a5c_13e9_482b_d071u64;
    for count in 1..8 {
        let mut columns = Vec::new();
        for _ in 0..count {
            let mut column = Vec::new();
            for _ in 0..48 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                column.push((state % 17, f64::from_bits(state)));
            }
            columns.push(column);
        }
        cases.push(columns);
    }
    for original in cases {
        for reverse in [false, true] {
            for count in [
                None,
                Some(0),
                Some(1),
                Some(2),
                Some(5),
                Some(17),
                Some(18),
                Some(usize::MAX),
            ] {
                let expected = aligned_bits(&original, reverse, count);
                let mut trimmed = original.clone();
                trim_columns(&mut trimmed, count, reverse).unwrap();
                // No second COUNT here: all encoded rows must already lie in
                // the original selected timestamp union, including holes.
                assert_eq!(aligned_bits(&trimmed, reverse, None), expected);
            }
        }
    }
}

#[test]
fn native_count_releases_discarded_storage_before_retained_hit_accounting() {
    for reverse in [false, true] {
        for count in [0, 1] {
            let mut columns = vec![Vec::with_capacity(4096), Vec::with_capacity(4096)];
            for timestamp in 0..64 {
                columns[0].push((timestamp, 1.));
                columns[1].push((timestamp, 2.));
            }
            trim_columns(&mut columns, Some(count), reverse).unwrap();
            assert!(
                columns
                    .iter()
                    .all(|column| column.len() == count && column.capacity() == count)
            );
            let hit = Hit {
                key: Vec::new(),
                labels: Vec::new(),
                samples: Vec::new(),
                columns: Some(columns),
            };
            assert_eq!(
                hit.sample_bytes(),
                2 * std::mem::size_of::<Vec<Sample>>() + 2 * count * std::mem::size_of::<Sample>()
            );
        }
    }
    let last = f64::from_bits(0xfff8_0000_0000_0001);
    let mut columns = vec![vec![(7, 1.); 4096]];
    columns[0].push((7, last));
    trim_columns(&mut columns, None, false).unwrap();
    assert_eq!(columns[0].len(), 1);
    assert_eq!(columns[0].capacity(), 1);
    assert_eq!(columns[0][0].1.to_bits(), last.to_bits());
}

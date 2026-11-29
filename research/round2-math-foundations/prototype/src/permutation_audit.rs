//! Fixed-witness verification for the S4 necessary relaxation only.
//! Rust 1.100.0, Edition 2024, std only, no unsafe, no search or solver.
//! Permutations map residue -> physical position; bit q of h is home(q).

use std::collections::BTreeMap;

const FULL: [[u8; 4]; 16] = [
    [0, 1, 2, 3], [2, 0, 1, 3], [0, 2, 3, 1], [3, 2, 1, 0],
    [2, 1, 0, 3], [1, 0, 2, 3], [3, 2, 0, 1], [1, 2, 3, 0],
    [0, 3, 2, 1], [2, 3, 1, 0], [0, 1, 3, 2], [3, 0, 1, 2],
    [2, 3, 0, 1], [1, 3, 2, 0], [3, 1, 0, 2], [1, 0, 3, 2],
];

// For each q, rows correspond to increasing h with bit q zero. The absent
// residue q serves only as a placeholder for the empty position.
const FACE: [[[u8; 4]; 8]; 4] = [
    [
        [1, 0, 2, 3], [1, 2, 3, 0], [0, 1, 2, 3], [0, 2, 3, 1],
        [1, 3, 2, 0], [1, 0, 3, 2], [0, 3, 2, 1], [0, 1, 3, 2],
    ],
    [
        [0, 3, 2, 1], [2, 3, 1, 0], [2, 3, 0, 1], [1, 3, 2, 0],
        [0, 2, 3, 1], [3, 2, 1, 0], [3, 2, 0, 1], [1, 2, 3, 0],
    ],
    [
        [0, 1, 2, 3], [2, 0, 1, 3], [0, 2, 3, 1], [3, 2, 1, 0],
        [0, 3, 2, 1], [2, 3, 1, 0], [0, 1, 3, 2], [3, 0, 1, 2],
    ],
    [
        [0, 1, 2, 3], [2, 0, 1, 3], [0, 2, 3, 1], [3, 2, 1, 0],
        [2, 1, 0, 3], [1, 0, 2, 3], [3, 2, 0, 1], [1, 2, 3, 0],
    ],
];

fn permutation(p: [u8; 4]) -> bool {
    let mut s = p;
    s.sort_unstable();
    s == [0, 1, 2, 3]
}

fn mul(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    b.map(|i| a[usize::from(i)])
}

fn inverse(p: [u8; 4]) -> [u8; 4] {
    let mut r = [0; 4];
    for (i, &v) in p.iter().enumerate() {
        r[usize::from(v)] = i as u8;
    }
    r
}

fn algebraic_layout(h: usize) -> [u8; 4] {
    let x = h & 1;
    let y = (h >> 2) & 1;
    let a = x ^ ((h >> 1) & 1);
    let b = y ^ ((h >> 3) & 1);
    let mut p = if a == 0 { [0, 1, 2, 3] } else { [0, 2, 3, 1] };
    if y == 1 { p = mul(p, [2, 3, 0, 1]); }
    if x == 1 { p = mul(p, if a == 0 { [3, 2, 1, 0] } else { [1, 0, 3, 2] }); }
    if b == 1 { p = mul(p, [0, 3, 2, 1]); }
    p
}

fn insert_state(
    states: &mut BTreeMap<[u8; 4], [u8; 4]>,
    p: [u8; 4],
    h: usize,
    absent: Option<usize>,
) {
    let mut visible = [4; 4];
    let mut exact = [8; 4];
    for (q, &position) in p.iter().enumerate() {
        if absent == Some(q) { continue; }
        visible[usize::from(position)] = q as u8;
        exact[usize::from(position)] = (2 * q + ((h >> q) & 1)) as u8;
    }
    if let Some(previous) = states.insert(visible, exact) {
        assert_eq!(previous, exact, "conflicting decoder assignment");
    }
}

fn main() {
    let mut states = BTreeMap::new();
    let mut directed_flip_checks = 0;
    let mut full_face_edges = 0;
    for (h, &p) in FULL.iter().enumerate() {
        assert!(permutation(p));
        assert_eq!(p, algebraic_layout(h));
        assert!(!FULL[..h].contains(&p));
        insert_state(&mut states, p, h, None);
        for q in 0..4 {
            let r = mul(inverse(p), FULL[h ^ (1 << q)]);
            let changed = (0..4).filter(|&i| r[i] != i as u8).count();
            assert_ne!(r[q], q as u8);
            assert!(changed == 2 || changed == 3);
            if q == 2 { assert_eq!(r, [2, 1, 0, 3]); }
            if q == 3 { assert_eq!(r, [0, 3, 2, 1]); }
            directed_flip_checks += 1;
        }
    }
    for q in 0..4 {
        for face_number in 0..8 {
            let low_mask = (1 << q) - 1;
            let h = (face_number & low_mask) | ((face_number >> q) << (q + 1));
            let face = FACE[q][face_number];
            assert!(permutation(face));
            assert!(!FACE[q][..face_number].contains(&face));
            insert_state(&mut states, face, h, Some(q));
            for endpoint in [h, h | (1 << q)] {
                let changed_survivors = (0..4)
                    .filter(|&r| r != q && FULL[endpoint][r] != face[r])
                    .count();
                assert!(changed_survivors <= 1);
                full_face_edges += 1;
            }
        }
    }
    assert_eq!(states.len(), 48);
    println!("{{");
    println!("  \"kind\": \"fixed witness for necessary S4 and three-record-face relaxation\",");
    println!("  \"full_states\": 16,");
    println!("  \"three_record_states\": 32,");
    println!("  \"distinct_visible_arrays\": {},", states.len());
    println!("  \"directed_home_flip_checks\": {directed_flip_checks},");
    println!("  \"undirected_full_face_edges\": {full_face_edges},");
    println!("  \"supported_directed_delete_or_reinsert_transitions\": {},", 2 * full_face_edges);
    println!("  \"decoder_conflicts\": 0,");
    println!("  \"maximum_survivor_relocations\": 1,");
    println!("  \"duplicate_residue_states_checked\": false,");
    println!("  \"size_two_and_lower_closure_checked\": false,");
    println!("  \"full_model_decided\": false,");
    println!("  \"witness\": {{");
    println!("    \"h_encoding\": \"h = home0 + 2*home1 + 4*home2 + 8*home3\",");
    println!("    \"full_residue_to_position_by_h\": {FULL:?},");
    println!("    \"face_ordering\": \"outer index is missing q; inner index packs the other three home bits in increasing residue order\",");
    println!("    \"face_placeholder_to_position\": {FACE:?}");
    println!("  }},");
    println!("  \"all_assertions_passed\": true");
    println!("}}");
}

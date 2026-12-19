use super::*;

#[test]
fn idle_and_decay_use_the_same_24_bit_clock() {
    let initial = ((0x00ff_ffff - 59) << 8) | 5;
    assert_eq!(summary_at(initial, 0x00ff_ffff, 1), (59, 5));
    assert_eq!(summary_at(initial, 0, 1), (60, 4));
    assert_eq!(summary_at(initial, 0, 2), (60, 5));
    assert_eq!(summary_at(initial, 0, 0), (60, 5));
    assert_eq!(summary_at(initial, 240, 1), (300, 0));
}

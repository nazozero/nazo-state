#[test]
fn spans_follow_original_utf8_after_width_changes() {
    let values: Vec<_> = super::spans("‥北京‧上海ＡＢＣ".as_bytes()).collect();
    assert_eq!(
        values,
        vec![
            ("北京".as_bytes().to_vec(), 3..9),
            ("上海".as_bytes().to_vec(), 12..18),
            (b"abc".to_vec(), 18..27),
        ]
    );
}

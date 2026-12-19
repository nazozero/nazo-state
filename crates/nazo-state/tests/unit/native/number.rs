use super::format_float;

#[test]
fn double_notation_matches_reference_boundaries_and_round_trips() {
    for (value, expected) in [
        (f64::from_bits(1), "5e-324"),
        (0.00001, "0.00001"),
        (0.0000100001, "1.00001e-5"),
        (0.0000001, "1e-7"),
        (1e18, "1000000000000000000"),
        (9e18, "9e+18"),
        (-0.0, "-0"),
    ] {
        assert_eq!(format_float(value).as_str(), expected);
    }
    let mut bits = 0x7d83_22c9_17a5_5f01u64;
    for _ in 0..20_000 {
        bits ^= bits << 13;
        bits ^= bits >> 7;
        bits ^= bits << 17;
        let value = f64::from_bits(bits);
        if value.is_finite() {
            let text = format_float(value);
            assert_eq!(text.as_str().parse::<f64>().unwrap().to_bits(), bits);
        }
    }
}

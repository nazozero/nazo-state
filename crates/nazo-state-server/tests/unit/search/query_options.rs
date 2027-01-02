use super::{Cursor, options};
use crate::resp::Args;

#[test]
fn counted_options_preserve_field_order_and_deduplicate_keys() {
    let args = Args::from_spans(
        b"INFIELDS2bbINKEYS2aaNOCONTENT",
        &[
            (0, 8),
            (8, 9),
            (9, 10),
            (10, 11),
            (11, 17),
            (17, 18),
            (18, 19),
            (19, 20),
            (20, 29),
        ],
    );
    let parsed = options(&mut Cursor { a: args, i: 0 }, &Default::default()).unwrap();
    assert_eq!(parsed.in_fields.unwrap(), [b"b", b"b"]);
    assert_eq!(parsed.keys.unwrap().into_iter().collect::<Vec<_>>(), [b"a"]);
    assert!(parsed.no_content);
}

#[test]
fn counted_options_reject_truncated_lists() {
    for name in [b"INFIELDS".as_slice(), b"INKEYS"] {
        let mut bytes = name.to_vec();
        bytes.extend_from_slice(b"2x");
        let end = name.len();
        let spans = [(0, end), (end, end + 1), (end + 1, end + 2)];
        let args = Args::from_spans(&bytes, &spans);
        let error = options(&mut Cursor { a: args, i: 0 }, &Default::default())
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "ERR invalid argument count");
    }
}

#[test]
fn sort_key_bytes_match_expression_output_without_expanding_dual_values() {
    use nazo_state::native::search::expression::{DualValue, Value};
    use std::borrow::Cow;

    for value in [
        Value::Missing,
        Value::Null,
        Value::Number(-f64::NAN),
        Value::Number(-0.0),
        Value::Bytes(Cow::Borrowed(b"text")),
        Value::Array(Vec::new()),
        Value::Map(Vec::new()),
        Value::Dual(Box::new(DualValue {
            value: Value::Bytes(Cow::Borrowed(b"first")),
            rendered: Cow::Borrowed(br#"["first", "second"]"#),
            render_first: false,
        })),
    ] {
        let expected = value.clone().into_logical().output();
        assert_eq!(value.output_ref().as_deref(), expected.as_deref());
    }
}

#[test]
fn timeout_policy_maps_exhaustion_to_a_protocol_error_or_partial_result() {
    use crate::search::config::{Settings, TimeoutPolicy};
    let start = std::time::Instant::now();
    let settings = Settings::default();
    assert_eq!(settings.deadline(start, Some(0)), None);
    assert_eq!(
        settings.deadline(start, None),
        start.checked_add(std::time::Duration::from_millis(settings.timeout))
    );
    assert!(TimeoutPolicy::Return.exhausted().is_ok());
    assert!(TimeoutPolicy::ReturnStrict.exhausted().is_ok());
    let failure = TimeoutPolicy::Fail.exhausted().unwrap_err();
    assert_eq!(failure.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(
        failure.to_string(),
        "SEARCH_TIMEOUT Timeout limit was reached"
    );
}

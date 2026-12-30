use super::{Cursor, Row, Value};
use crate::resp::Args;
use nazo_state::native::search::expression::DualValue;
use std::borrow::Cow;

#[test]
fn aggregate_column_budget_is_inclusive_and_precedes_mutation() {
    let limit = 256 * 1024 * 1024;
    for name in [b"x".as_slice(), b"wide column name"] {
        let value = Value::Map(vec![(
            b"field".to_vec(),
            Value::Array(vec![Value::Bytes(Cow::Borrowed(b"nested"))]),
        )]);
        let cost = name.len() * 2 + value.size() + 96;
        let mut row = Row {
            values: vec![],
            visible: vec![],
            source: (),
        };
        row.insert(name, Value::Null, false);
        let mut charged = limit - cost + 1;
        let error = row
            .insert_charged(&mut charged, name, value.clone(), true)
            .unwrap_err();
        assert_eq!(error.to_string(), "ERR aggregation exceeds memory budget");
        assert!(row.visible.is_empty());
        assert!(matches!(row.get(name), Some(Value::Null)));
        charged = limit - cost;
        row.insert_charged(&mut charged, name, value, true).unwrap();
        assert_eq!(charged, limit);
        assert!(matches!(row.get(name), Some(Value::Map(_))));
        assert_eq!(row.visible, [name]);
    }
}

#[test]
fn loading_an_existing_json_projection_keeps_its_rendering_contract() {
    let schema = crate::search::definition::parse(
        b"i",
        Cursor {
            a: Args::from_spans(b"SCHEMAxTEXT", &[(0, 6), (6, 7), (7, 11)]),
            i: 0,
        },
    )
    .unwrap();
    let load = |value, rendered: &'static [u8], render_first| {
        let dual = Value::Dual(Box::new(DualValue {
            value,
            rendered: Cow::Borrowed(rendered),
            render_first,
        }));
        let row = Row {
            values: vec![(b"x".to_vec(), dual)],
            visible: vec![],
            source: (),
        };
        row.load_field(b"x", None, &schema, 3).unwrap().unwrap()
    };
    assert!(matches!(load(Value::Null, b"null", true), Value::Null));
    assert!(matches!(
        load(Value::Number(1.), b"[1,2]", true),
        Value::Bytes(bytes) if bytes.as_ref() == b"[1,2]"
    ));
    assert!(matches!(
        load(Value::Number(1.), b"[1,2]", false),
        Value::Dual(value) if value.value.number() == Some(1.) && value.rendered.as_ref() == b"[1,2]"
    ));
}

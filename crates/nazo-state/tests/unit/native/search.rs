use super::*;

#[test]
fn json_vector_path_validates_and_charges_every_non_null_row() {
    let v = VectorField {
        algorithm: Algorithm::Flat,
        metric: Metric::L2,
        precision: Precision::Float32,
        dim: 2,
        m: 16,
        ef_build: 200,
        ef_search: 10,
        training: None,
    };
    let one = serde_json::json!([1, 0]);
    let mut cost = 0;
    v.json_vectors(0, std::slice::from_ref(&one), &mut cost)
        .unwrap();
    let rows = [Value::Null, one.clone(), serde_json::json!([2, 0])];
    let mut used = 0;
    assert_eq!(
        v.json_vectors(0, &rows, &mut used).unwrap(),
        [1., 0., 2., 0.]
    );
    assert_eq!(used, cost * 2);
    let mut almost_full = INDEX_BUDGET - cost;
    assert!(v.json_vectors(0, &rows, &mut almost_full).is_err());
    assert_eq!(
        v.json_vectors(0, &[one, serde_json::json!([2, "x"])], &mut 0)
            .unwrap_err()
            .to_string(),
        "SEARCH_GENERIC Invalid vector element at index 1"
    );
}

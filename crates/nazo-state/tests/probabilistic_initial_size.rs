#![cfg(feature = "probabilistic")]

use nazo_state::native::probabilistic::{Bloom, Cuckoo, TopK, TopKMember};

#[test]
fn initial_sizes_match_native_layout_without_a_policy_specific_constructor() -> std::io::Result<()>
{
    for (capacity, error, expansion, scalable) in [
        (1, 0.01, 2, false),
        (127, 0.001, 2, true),
        (1024, 0.1, 0, true),
        (2047, 0.0001, 3, true),
    ] {
        let bytes = Bloom::initial_memory_usage(capacity, error, expansion, scalable)?;
        let value = Bloom::new(capacity, error, expansion, scalable)?;
        assert_eq!(bytes, value.info().bytes);
    }
    for (capacity, bucket, iterations, expansion) in
        [(32, 2, 20, 1), (1001, 4, 50, 3), (512, 8, 20, 0)]
    {
        let bytes = Cuckoo::initial_memory_usage(capacity, bucket, iterations, expansion)?;
        let value = Cuckoo::new(capacity, bucket, iterations, expansion)?;
        assert_eq!(bytes, value.info().bytes);
    }
    for (k, width, depth, decay) in [(1, 8, 7, 0.9), (16, 64, 8, 1.), (31, 127, 9, 0.5)] {
        let bytes = TopK::initial_memory_usage(k, width, depth, decay)?;
        let value = TopK::new(k, width, depth, decay)?;
        assert_eq!(
            bytes,
            value.counters().len()
                + value.members().len() * std::mem::size_of::<TopKMember<'_>>()
                + 34
        );
    }
    Ok(())
}

#[test]
fn initial_size_queries_preserve_native_validation_errors() {
    let bloom = Bloom::initial_memory_usage(0, 0.01, 2, true).unwrap_err();
    assert_eq!(
        bloom.to_string(),
        Bloom::new(0, 0.01, 2, true).err().unwrap().to_string()
    );
    let bloom = Bloom::initial_memory_usage(100, f64::NAN, 2, true).unwrap_err();
    assert_eq!(
        bloom.to_string(),
        Bloom::new(100, f64::NAN, 2, true)
            .err()
            .unwrap()
            .to_string()
    );
    let cuckoo = Cuckoo::initial_memory_usage(100, 0, 10, 1).unwrap_err();
    assert_eq!(
        cuckoo.to_string(),
        Cuckoo::new(100, 0, 10, 1).err().unwrap().to_string()
    );
    let topk = TopK::initial_memory_usage(0, 100, 5, 0.9).unwrap_err();
    assert_eq!(
        topk.to_string(),
        TopK::new(0, 100, 5, 0.9).err().unwrap().to_string()
    );
}

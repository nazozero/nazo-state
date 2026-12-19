#[cfg(not(feature = "replication"))]
use super::*;
#[cfg(not(feature = "replication"))]
#[test]
fn replication_option_admission_distinguishes_flags_from_values() {
    for name in [
        "--replicaof",
        "--replica-serve-stale-data",
        "--slave-serve-stale-data",
        "--replica-ignore-maxmemory",
        "--slave-ignore-maxmemory",
    ] {
        let values = ["--requirepass".into(), name.into()];
        assert!(validate_capability_options(&values).is_ok(), "{name}");
        let options = [name.into(), "yes".into()];
        assert_eq!(
            validate_capability_options(&options),
            Err("replication capability is disabled in this build")
        );
    }
    #[cfg(feature = "sentinel")]
    assert_eq!(
        validate_capability_options(&[
            "--sentinel".into(),
            "--replicaof".into(),
            "127.0.0.1".into(),
            "1".into()
        ]),
        Err("replication capability is disabled in this build")
    );
}

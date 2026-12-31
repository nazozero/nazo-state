use super::*;

#[test]
fn address_directory_and_limit_are_independently_optional() {
    assert_eq!(DEFAULT_ADDRESS.to_string(), "127.0.0.1:6379");
    for (args, address, directory, limit) in [
        ("", "127.0.0.1:6379", None, 10000),
        ("./data", "127.0.0.1:6379", Some("./data"), 10000),
        ("[::1]:0 ./123", "[::1]:0", Some("./123"), 10000),
        ("127.0.0.1:0 128 db", "127.0.0.1:0", Some("db"), 128),
        (
            "--listen 127.0.0.1:1 --wal-dir 123",
            "127.0.0.1:1",
            Some("123"),
            10000,
        ),
        (
            "--requirepass --wal-dir --maxclients 9",
            "127.0.0.1:6379",
            None,
            9,
        ),
    ] {
        let mut options = args
            .split_whitespace()
            .map(std::ffi::OsString::from)
            .collect();
        let launch = config::file::load(&mut options).unwrap();
        assert_eq!(
            launch.listen.unwrap_or(DEFAULT_ADDRESS).to_string(),
            address
        );
        assert_eq!(launch.wal_dir, directory.map(PathBuf::from));
        let mut initial = config::Initial::default();
        take_initial_options(&mut initial, &mut options).unwrap();
        assert_eq!(initial.max_clients, limit);
        assert!(options.is_empty());
    }
}

#[test]
fn malformed_addresses_do_not_become_wal_directories() {
    for args in [
        "127.0.0.1",
        "127.0.0.1:65536",
        "localhost:bad",
        "[::1]",
        "--listen path",
        "127.0.0.1:0 --listen 127.0.0.1:1",
        "db --wal-dir other",
        "db sync --appendfsync everysec",
        "db --appendfsync always sync",
        "db sync sync",
        "--wal-dir",
        "-x",
    ] {
        let mut options = args
            .split_whitespace()
            .map(std::ffi::OsString::from)
            .collect();
        assert!(config::file::load(&mut options).is_err(), "{args}");
    }
}

#[test]
fn initial_options_respect_units_and_value_boundaries() {
    for (name, min, max, invalid) in [
        ("maxclients", "1", "4294967295", "4294967296"),
        ("timeout", "0", "2147483647", "2147483648"),
        ("proto-max-bulk-len", "1mb", "2GB", "1m"),
        ("client-query-buffer-limit", "1048576", "2gb", "1023kb"),
        (
            "stream-node-max-bytes",
            "0",
            "9223372036854775807",
            "9223372036854775808",
        ),
        ("stream-node-max-entries", "0", "9223372036854775807", "2kb"),
        ("stream-idmp-duration", "1", "86400", "86401"),
        ("stream-idmp-maxsize", "1", "10000", "0"),
        ("array-slice-size", "256", "65536", "255"),
        ("array-sparse-kmax", "0", "256", "257"),
        ("array-sparse-kmin", "0", "256", "-1"),
        ("bitmap-default-roaring", "NO", "yes", "1"),
    ] {
        for value in [min, max, invalid] {
            let mut options = vec![format!("--{name}").into(), value.into()];
            let result = take_initial_options(&mut config::Initial::default(), &mut options);
            assert_eq!(result.is_ok(), value != invalid, "{name} {value}");
            if result.is_ok() {
                assert!(options.is_empty(), "{name} {value}");
            }
        }
    }
    for name in ["--proto-max-bulk-len", "--client-query-buffer-limit"] {
        let mut options = vec![name.into(), "4gb".into()];
        let result = take_initial_options(&mut config::Initial::default(), &mut options);
        assert_eq!(result.is_ok(), usize::BITS >= 64);
    }
}

#[test]
fn initial_options_skip_values_and_leave_other_parsers_their_arguments() {
    let mut initial = config::Initial::default();
    let mut options = [
        "--replicaof",
        "--timeout",
        "6379",
        "--sentinel",
        "--timeout",
        "42",
    ]
    .map(std::ffi::OsString::from)
    .to_vec();
    take_initial_options(&mut initial, &mut options).unwrap();
    assert_eq!(initial.timeout, 42);
    assert_eq!(options, ["--replicaof", "--timeout", "6379", "--sentinel"]);
    for mut options in [
        vec!["--timeout".into()],
        vec![
            "--timeout".into(),
            "1".into(),
            "--timeout".into(),
            "2".into(),
        ],
    ] {
        assert!(take_initial_options(&mut initial, &mut options).is_err());
    }
}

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

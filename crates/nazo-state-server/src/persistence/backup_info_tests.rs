use super::*;
use std::collections::BTreeMap;

fn info(owner: &Persistence) -> BTreeMap<String, String> {
    owner
        .info()
        .lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

#[test]
fn backup_info_runtime_tracks_started_streams_without_changing_configuration() {
    let owner = Persistence::default();
    for configured in [false, true] {
        owner.options.lock().unwrap().appendonly = configured;
        for phase in [
            "",
            "pending",
            "snapshotting",
            "incrementing",
            "sealed",
            "failed",
        ] {
            owner.state.lock().unwrap().backup.phase = phase;
            let fields = info(&owner);
            let running = configured || matches!(phase, "snapshotting" | "incrementing");
            assert_eq!(
                fields["aof_enabled"],
                if running { "1" } else { "0" },
                "{phase}"
            );
            assert_eq!(
                fields.contains_key("aof_current_size"),
                configured,
                "{phase}"
            );
            assert_eq!(owner.enabled(), configured);
            assert_eq!(owner.acknowledged(0), configured);
        }
    }
}

#[test]
fn backup_info_uses_the_staged_stop_before_its_writer_is_retired() {
    let owner = Arc::new(Persistence::default());
    owner.options.lock().unwrap().appendonly = false;
    owner.state.lock().unwrap().backup.phase = "incrementing";
    let pending = Pending::begin(&owner);
    let mut options = owner.options();
    // Repeating the configured "no" keeps the independent backup stream.
    assert!(pending::configure(&owner, &options));
    assert_eq!(info(&owner)["aof_enabled"], "1");
    assert!(!owner.enabled());
    options.appendonly = true;
    assert!(pending::configure(&owner, &options));
    assert_eq!(info(&owner)["aof_enabled"], "1");
    assert!(info(&owner).contains_key("aof_current_size"));
    options.appendonly = false;
    assert!(pending::configure(&owner, &options));
    assert_eq!(owner.state.lock().unwrap().backup.phase, "incrementing");
    assert_eq!(info(&owner)["aof_enabled"], "0");
    assert!(!info(&owner).contains_key("aof_current_size"));
    assert!(!owner.enabled());
    assert!(!owner.acknowledged(0));
    drop(pending);
    assert_eq!(info(&owner)["aof_enabled"], "1");
    assert!(!owner.enabled());
}

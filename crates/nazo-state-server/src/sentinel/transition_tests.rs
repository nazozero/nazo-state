//! Candidate-only checks of the production state transitions after snapshots become stale.
use super::*;

fn master(promoted: bool) -> Master {
    let mut m: Master = serde_json::from_value(serde_json::json!({
        "node": { "address": { "host": "127.0.0.1", "port": 10001 } },
        "quorum": 1,
        "down_after": 30000,
        "failover_timeout": 180000,
        "parallel_syncs": 1,
        "config_epoch": if promoted { 7 } else { 6 }
    }))
    .unwrap();
    let target = Address::new("127.0.0.1".into(), 10002).unwrap();
    m.replicas
        .insert(target.label(), Instance::new(target.clone()));
    m.promoted_address = promoted.then(|| target.clone());
    m.failover = Some(Failover {
        epoch: 7,
        target,
        started: Instant::now() - Duration::from_secs(2),
        forced: false,
        promoted,
        phase: if promoted {
            "reconf_slaves"
        } else {
            "wait_start"
        },
    });
    m
}

#[test]
fn stale_timeout_cannot_abort_a_later_election_or_phase() {
    let initial = master(false);
    let observed = initial.failover.clone().unwrap();
    for kind in ["new_epoch", "elected", "promoted"] {
        let mut current = initial.clone();
        let next = current.failover.as_mut().unwrap();
        match kind {
            "new_epoch" => next.epoch += 1,
            "elected" => next.phase = "send_slaveof_noone",
            "promoted" => {
                next.promoted = true;
                next.phase = "reconf_slaves";
                current.config_epoch = next.epoch;
                current.promoted_address = Some(next.target.clone());
            }
            _ => unreachable!(),
        }
        let expected = current.failover.clone().unwrap();
        assert!(!abort_observed_failover(&mut current, &observed), "{kind}");
        assert!(same_failover(&current, &expected), "{kind}");
    }
}

#[test]
fn stale_completion_cannot_replace_a_newer_master_or_decision() {
    let initial = master(true);
    let observed = initial.failover.clone().unwrap();
    for kind in ["new_epoch", "new_target", "new_config", "new_start"] {
        let mut current = initial.clone();
        match kind {
            "new_epoch" => current.failover.as_mut().unwrap().epoch += 1,
            "new_target" => {
                let target = Address::new("127.0.0.1".into(), 10003).unwrap();
                current.failover.as_mut().unwrap().target = target.clone();
                current.promoted_address = Some(target);
            }
            "new_config" => current.config_epoch += 1,
            "new_start" => current.failover.as_mut().unwrap().started = Instant::now(),
            _ => unreachable!(),
        }
        let before = serde_json::to_vec(&current).unwrap();
        let expected = current.failover.clone().unwrap();
        assert!(
            complete_observed_failover(&mut current, &observed).is_none(),
            "{kind}"
        );
        assert_eq!(serde_json::to_vec(&current).unwrap(), before, "{kind}");
        assert!(same_failover(&current, &expected), "{kind}");
    }
}

use super::*;
use crate::cluster::pending::prepare_config;

#[test]
fn lost_grant_can_only_be_replayed_by_the_same_source_for_the_same_transfer() {
    let path = std::env::temp_dir().join(format!("nazo-grant-{}", crate::identity::new()));
    let addr = SocketAddr::from(([127, 0, 0, 1], 6379));
    let mut state = State::restore(&path, addr, 16379).unwrap();
    let dest = State::restore(&path, SocketAddr::from(([127, 0, 0, 1], 6380)), 16380)
        .unwrap()
        .own;
    let task = Task {
        id: crate::identity::new(),
        source: state.own.id.clone(),
        dest: dest.id.clone(),
        ranges: vec![(1, 2), (5, 5)],
        peer: SocketAddr::new(dest.address.ip(), dest.bus),
        import: false,
        created: now(),
        progress: Mutex::default(),
    };
    state.nodes.insert(dest.id.clone(), dest);
    task.assign_destination(&mut state);
    assert!(!task.granted(&state));
    state.released_task = Some(task.id.clone());
    prepare_config(&path, &state)
        .unwrap()
        .publish_config()
        .unwrap();
    let mut restored = State::restore(&path, addr, 16379).unwrap();
    std::fs::remove_file(path).unwrap();
    restored.refresh();
    assert!(task.granted(&restored));
    restored.fenced = true;
    assert!(!task.granted(&restored));
    restored.fenced = false;
    restored.assign_slot(5, task.source.as_str().into());
    assert!(!task.granted(&restored));
    task.assign_destination(&mut restored);
    restored.released_task = Some(crate::identity::new());
    assert!(!task.granted(&restored));
}

#[test]
fn migration_ranges_require_disjoint_slots_even_after_sorting() {
    let mut ranges = [(16383, 16383), (0, 1), (2, 5)];
    check_ranges(&mut ranges).unwrap();
    assert_eq!(ranges, [(0, 1), (2, 5), (16383, 16383)]);
    assert!(check_ranges(&mut [(2, 3), (0, 2)]).is_err());
    assert!(check_ranges(&mut [(2, 1)]).is_err());
    assert!(check_ranges(&mut [(0, 16384)]).is_err());
}

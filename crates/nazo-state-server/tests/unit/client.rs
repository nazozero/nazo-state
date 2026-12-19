use super::*;

#[test]
fn client_verb_reuse_tracks_only_the_same_registered_command() {
    let record = Record::new(42);
    for (raw, expected) in [
        ("GET", "get"),
        ("gEt", "get"),
        ("GETDEL", "getdel"),
        ("GET", "get"),
        ("GET\0", "get"),
        ("EXPIREAT", "expireat"),
        ("expireat", "expireat"),
        ("CONFIG GET", "config|get"),
        ("CONFIG SET", "config|set"),
        ("MGET", "mget"),
    ] {
        let split = raw.find(' ').unwrap_or(raw.len());
        let spans = [(0, split), (split + 1, raw.len())];
        let args = Args::from_spans(
            raw.as_bytes(),
            &spans[..if split == raw.len() { 1 } else { 2 }],
        );
        record.note_command(args);
        assert!(
            record.description().contains(&format!(" cmd={expected} ")),
            "{raw:?}"
        );
    }
}

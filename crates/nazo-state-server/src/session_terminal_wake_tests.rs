//! Candidate-only direct control for the new terminal helper's writer error path.
use super::Wake;
use crate::admission::wake_pair;
use std::{
    io::{self, Write},
    net::Shutdown,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Mutex,
};

#[test]
fn ready_terminal_preserves_poison_with_a_shutdown_writer() {
    let (writer, reader) = wake_pair().unwrap();
    writer.set_nonblocking(true).unwrap();
    reader.set_nonblocking(true).unwrap();
    writer.shutdown(Shutdown::Write).unwrap();
    // Closing only a TCP peer can still allow a buffered write. Shut down this
    // writer and observe its real non-WouldBlock failure before invoking Wake.
    let error = loop {
        match (&writer).write(&[1]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break error,
            Ok(_) => panic!("test writer accepted data after write shutdown"),
        }
    };
    assert_ne!(error.kind(), io::ErrorKind::WouldBlock);
    let wake = Wake {
        writer,
        slots: Mutex::default(),
    };
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _slots = wake.slots.lock().unwrap();
            panic!("test-only poison before a closed terminal writer");
        }))
        .is_err()
    );
    wake.ready_terminal(7);
    assert!(wake.slots.is_poisoned());
    let slots = wake
        .slots
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    assert_eq!(slots.len(), 1);
    assert!(slots.contains(&7));
    drop(slots);
    drop(reader);
}

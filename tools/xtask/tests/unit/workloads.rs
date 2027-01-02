use super::*;
use nazo_state_server::resp_codec::{Limits, RespVersion, decode};
use std::cell::RefCell;
use std::io;
use std::rc::Rc;

#[test]
fn all_writers_submit_before_drain() {
    struct Stream {
        id: usize,
        events: Rc<RefCell<Vec<(usize, bool)>>>,
    }
    impl Write for Stream {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let mut remaining = data;
            for _ in 0..16 {
                let (_, len) = decode(remaining, RespVersion::Resp2, Limits::default())
                    .unwrap()
                    .unwrap();
                remaining = &remaining[len..];
            }
            assert!(remaining.is_empty());
            self.events.borrow_mut().push((self.id, true));
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Read for Stream {
        fn read(&mut self, mut buf: &mut [u8]) -> io::Result<usize> {
            self.events.borrow_mut().push((self.id, false));
            buf.write(&b"+OK\r\n".repeat(16))
        }
    }
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut clients = std::array::from_fn(|id| {
        Client::new(Stream {
            id,
            events: events.clone(),
        })
    });
    writers(clients.each_mut()).unwrap();
    let one_batch: Vec<_> = [true, false]
        .into_iter()
        .flat_map(|send| (0..4).map(move |i| (i, send)))
        .collect();
    assert_eq!(*events.borrow(), one_batch.repeat(24));
}

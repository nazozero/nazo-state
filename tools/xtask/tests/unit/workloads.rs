use super::*;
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
                next_frame(&mut remaining).unwrap();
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

#[test]
fn sweep_contains_complete_binary_safe_nonblocking_requests() {
    let mut corpus = include_bytes!("../../fixtures/sweep.resp").as_slice();
    let names = names(next_frame(&mut corpus).unwrap().0).unwrap();
    let mut roots = BTreeSet::new();
    let mut binary = false;
    while !corpus.is_empty() {
        let (Frame::Array(args), _) = next_frame(&mut corpus).unwrap() else {
            panic!("not an array")
        };
        assert!((1..=512).contains(&args.len()));
        let Frame::Bulk(name) = args[0] else {
            panic!("not a bulk string")
        };
        let root = std::str::from_utf8(name).unwrap().to_ascii_lowercase();
        assert!(names.contains(&root));
        roots.insert(root);
        for arg in args {
            let Frame::Bulk(bytes) = arg else {
                panic!("not a bulk string")
            };
            assert!(!bytes.eq_ignore_ascii_case(b"BLOCK"));
            binary |= std::str::from_utf8(bytes).is_err();
        }
    }
    for line in include_str!("../../fixtures/required.txt").lines() {
        roots.insert(
            line.split_ascii_whitespace()
                .next()
                .unwrap()
                .to_ascii_lowercase(),
        );
    }
    assert!(binary);
    assert!(names.is_subset(&roots));
}

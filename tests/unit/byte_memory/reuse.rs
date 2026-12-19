use super::*;
use crate::ByteStore;
#[test]
fn capacity_is_exact_bounded_and_drained() {
    std::thread::spawn(|| {
        let n = 512 * 1024;
        retire(vec![1; n]);
        assert!(take(n).is_none());
        ByteStore::maintain_buffers(false);
        for _ in 0..32 {
            retire(vec![7; n]);
        }
        assert!(take(n - 1).is_none());
        let retained = || BUFFERS.with(|s| s.borrow().as_ref().unwrap().bytes);
        assert_eq!(retained(), LOCAL);
        assert!(take(n).unwrap().is_empty());
        ByteStore::maintain_buffers(false);
        assert_eq!(retained(), LOCAL - 2 * n);
        ByteStore::maintain_buffers(true);
        assert_eq!(retained(), 0);
    })
    .join()
    .unwrap()
}

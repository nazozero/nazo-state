use super::*;

#[test]
fn layout_matches_linux_baseline() {
    use std::mem::{align_of, size_of};
    assert_eq!((size_of::<Lane>(), align_of::<Lane>()), (24, 8));
    assert_eq!((size_of::<Mailbox>(), align_of::<Mailbox>()), (56, 8));
    assert_eq!((size_of::<Sender>(), align_of::<Sender>()), (56, 8));
    assert_eq!((size_of::<Slot>(), align_of::<Slot>()), (56, 8));
    assert_eq!((size_of::<Frame>(), align_of::<Frame>()), (56, 8));
    assert_eq!((size_of::<Ingress>(), align_of::<Ingress>()), (256, 64));
}

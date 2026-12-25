use super::*;

#[test]
fn layout_matches_linux_baseline() {
    use std::mem::{align_of, size_of};
    assert_eq!((size_of::<State>(), align_of::<State>()), (144, 8));
    assert_eq!(
        (size_of::<Committer<true>>(), align_of::<Committer<true>>()),
        (448, 64)
    );
    assert_eq!(
        (
            size_of::<Committer<false>>(),
            align_of::<Committer<false>>()
        ),
        (448, 64)
    );
    assert_eq!((size_of::<Payload>(), align_of::<Payload>()), (32, 8));
}

use super::EmbeddedConnection;

pub(super) fn ask(c: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]], expected: &[u8]) {
    assert_eq!(c.command(args).unwrap(), expected, "{args:?}");
}

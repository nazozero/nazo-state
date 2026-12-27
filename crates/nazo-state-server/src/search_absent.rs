//! No query state, locks, allocation, or distributed coordinator in this build.
use crate::{engine::Engine, resp::Args, resp_codec::RespVersion};
use std::{io, marker::PhantomData};

#[derive(Default)]
pub(super) struct Catalog;
impl Catalog {
    #[inline]
    pub(super) fn scope(&self, _distributed: bool) -> Scope<'_> {
        Scope(PhantomData)
    }
    #[inline]
    pub(super) fn invalidate(&self) {}
}

pub(super) struct Scope<'a>(PhantomData<&'a ()>);
impl Scope<'_> {
    #[inline]
    pub(super) fn finish(&self, _db: &impl Engine) -> io::Result<()> {
        Ok(())
    }
    #[inline]
    pub(super) fn run(
        &self,
        _db: &impl Engine,
        _id: nazo_state::DatabaseId,
        _args: Args<'_>,
        _version: RespVersion,
        _out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        Ok(false)
    }
}
#[inline]
pub(super) fn is_command(_verb: &[u8]) -> bool {
    false
}
#[inline]
pub(super) fn canonical_command(name: &[u8]) -> &[u8] {
    name
}
#[inline]
pub(super) fn valid_queue_arity(_args: Args<'_>) -> bool {
    false
}
pub(super) fn wrong_arity(_args: Args<'_>, out: &mut Vec<u8>) {
    crate::resp::error(out, "-ERR unknown command");
}

//! Standalone code-generation evidence for the two certificate readers.
//! This is not the inlined whole-map benchmark or a retired-instruction count.
#![forbid(unsafe_code)]

#[path = "../prototype/src/certificate_cell.rs"]
mod certificate_cell;

pub use certificate_cell::CertificateCell;
use std::num::NonZeroU64;

#[inline(never)]
pub fn continuation_original(cell: &CertificateCell<NonZeroU64>) -> bool {
    cell.continuation()
}

#[inline(never)]
pub fn continuation_two_fields(cell: &CertificateCell<NonZeroU64>) -> bool {
    cell.continuation_two_fields()
}

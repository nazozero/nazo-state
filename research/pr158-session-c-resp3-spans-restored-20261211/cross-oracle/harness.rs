// Entire product modules below are copied byte for byte.
// This is a module correctness harness, not a full service or performance build.
const RETAIN_BUFFER: usize = 2 * 1024 * 1024;
mod limits;
mod resp;
mod resp_codec;
mod reference_codec;
mod cross_source_tests;

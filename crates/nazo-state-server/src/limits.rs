/// Largest RESP string accepted or returned by the loopback service.
pub const MAX_BULK: usize = 64 * 1024 * 1024;
/// Aggregate wire size, including command framing and key bytes.
pub const MAX_FRAME: usize = MAX_BULK + 64 * 1024;

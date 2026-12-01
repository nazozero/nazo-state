//! Experimental allocation policy. It never changes logical EOF or owns commit state.
use std::{fs::File, io, os::fd::AsRawFd};

pub(crate) struct Reservation(i64);

impl Reservation {
    pub(crate) fn from_env() -> io::Result<Self> {
        let Some(bytes) = std::env::var_os("NAZO_WAL_RESERVE_BYTES") else {
            return Ok(Self(0));
        };
        let bytes = bytes.to_str().and_then(|s| s.parse::<i64>().ok()).filter(|n| *n >= 0)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid reservation size"))?;
        Ok(Self(bytes))
    }

    pub(crate) fn apply(&self, file: &File) -> io::Result<()> {
        if self.0 == 0 {
            return Ok(());
        }
        let eof = file.metadata()?.len();
        if eof >= self.0 as u64 {
            return Ok(());
        }
        // SAFETY: fd is live; both ranges fit i64 and stay within the request.
        let ret = unsafe {
            libc::fallocate(file.as_raw_fd(), libc::FALLOC_FL_KEEP_SIZE, eof as i64, self.0 - eof as i64)
        };
        if ret != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

//! Preserve the binding thread's placement when a pinned reactor starts Lua.
use std::io;

#[derive(Clone, Copy)]
pub(super) struct Affinity {
    #[cfg(target_os = "linux")]
    pub(super) mask: libc::cpu_set_t,
}

impl Affinity {
    pub(super) fn capture() -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        let mask = {
            // cpu_set_t is an integer bitset; its zero representation is valid.
            let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
            if unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&mask), &mut mask) } != 0 {
                return Err(io::Error::last_os_error());
            }
            mask
        };
        Ok(Self {
            #[cfg(target_os = "linux")]
            mask,
        })
    }

    pub(super) fn apply(self) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            let current = Self::capture()?;
            if unsafe { libc::CPU_EQUAL(&self.mask, &current.mask) } {
                return Ok(());
            }
            // Change only the new Lua thread. Linux may intersect this mask
            // with a changed cpuset; genuine system-call errors still fail.
            if unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&self.mask), &self.mask) }
                != 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

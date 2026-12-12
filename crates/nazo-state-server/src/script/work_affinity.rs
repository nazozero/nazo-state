//! Preserve the binding thread's Linux CPU mask when a pinned reactor starts
//! the Lua owner later. Capture failure keeps the original eager inheritance.
use std::io;

#[derive(Clone, Copy)]
pub(super) struct Affinity {
    #[cfg(target_os = "linux")]
    pub(super) mask: libc::cpu_set_t,
}

impl Affinity {
    pub(super) fn capture() -> io::Result<Self> {
        #[cfg(all(test, target_os = "linux"))]
        if super::start_tests::take_capture_failure() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        #[cfg(target_os = "linux")]
        let mask = {
            // cpu_set_t is an integer bitset; its zero representation is valid.
            let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
            // pid 0 names this thread; the size and pointer cover its live mask.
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

    pub(super) fn apply(&self) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            let current = Self::capture()?;
            if unsafe { libc::CPU_EQUAL(&self.mask, &current.mask) } {
                return Ok(());
            }
            // Change only the newly created Lua thread, never its I/O parent.
            if unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&self.mask), &self.mask) }
                != 0
            {
                return Err(io::Error::last_os_error());
            }
            // Linux silently intersects the request with present/permitted
            // CPUs. Successful placement can therefore be a strict subset of
            // the binding mask after a CPU or cpuset change; it is not a
            // startup failure. Keep genuine set errors above unchanged.
        }
        Ok(())
    }
}

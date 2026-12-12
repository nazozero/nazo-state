//! Research-only native exit witness; not wired into the service.
//!
//! Capture in the worker before publishing it to its owner. Keep the witness
//! and the original, unconsumed JoinHandle together until standard join ends.
//! Native code must not detach the pthread, replace its exit protocol, or alter
//! the owned witness. An inconclusive probe is false, not permission to detach
//! or accumulate workers. Capture failure leaves rollback policy to the owner.
//!
//! This witnesses completion of the target's native exit path, not a realtime
//! bound on probing, joining, scheduling, or unrelated allocator contention.

use std::{
    io,
    thread::{JoinHandle, ThreadId},
};

#[derive(Debug)]
pub(crate) struct ExitWitness {
    thread: ThreadId,
    native: native::Witness,
}

impl ExitWitness {
    /// Must run in the worker whose JoinHandle will later be checked.
    pub(crate) fn capture() -> io::Result<Self> {
        Ok(Self {
            thread: std::thread::current().id(),
            native: native::Witness::capture()?,
        })
    }

    /// True permits the owner to consume the original handle with standard
    /// join. It never consumes that handle or substitutes for join's ordering.
    pub(crate) fn exited<T>(&self, handle: &JoinHandle<T>) -> bool {
        self.thread == handle.thread().id() && handle.is_finished() && self.native.exited(handle)
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod native {
    use super::*;
    use std::os::unix::thread::JoinHandleExt;

    #[derive(Debug)]
    pub(super) struct Witness;

    impl Witness {
        pub(super) fn capture() -> io::Result<Self> {
            // GNU's query borrows the original handle, so no per-worker file
            // or native reference needs to be acquired at capture.
            Ok(Self)
        }

        pub(super) fn exited<T>(&self, handle: &JoinHandle<T>) -> bool {
            let mut clock: libc::clockid_t = 0;
            // SAFETY: the unconsumed, joinable Rust handle retains the pthread
            // descriptor. No native detach/join is permitted by our contract.
            // glibc's ESRCH checks its cleared tid (2.17/2.39/2.41/2.42), or
            // cleared joinstate (audited master), after kernel child-tid clear.
            // This is an implementation-specific GNU witness, not a POSIX or
            // musl inference. Other results remain unknown, including success.
            unsafe {
                libc::pthread_getcpuclockid(handle.as_pthread_t() as libc::pthread_t, &mut clock)
                    == libc::ESRCH
            }
        }
    }
}

#[cfg(all(target_os = "linux", not(target_env = "gnu")))]
mod native {
    use super::*;
    use std::{fs::File, mem::MaybeUninit, os::fd::AsRawFd};

    #[derive(Debug)]
    pub(super) struct Witness {
        stat: File,
    }

    impl Witness {
        pub(super) fn capture() -> io::Result<Self> {
            // The opened inode retains this task's struct pid. Never reopen by
            // a numeric TID, even if the path or mount changes after capture.
            Self::from_file(File::open("/proc/thread-self/stat")?)
        }

        fn from_file(stat: File) -> io::Result<Self> {
            let mut filesystem = MaybeUninit::<libc::statfs>::uninit();
            // SAFETY: stat owns a live descriptor; libc supplies the platform
            // statfs layout, and fstatfs initializes it on success.
            if unsafe { libc::fstatfs(stat.as_raw_fd(), filesystem.as_mut_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: fstatfs succeeded above.
            let filesystem = unsafe { filesystem.assume_init() };
            if filesystem.f_type as u64 != libc::PROC_SUPER_MAGIC as u64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "thread exit witness requires a real procfs stat inode",
                ));
            }
            Ok(Self { stat })
        }

        pub(super) fn exited<T>(&self, _handle: &JoinHandle<T>) -> bool {
            exited_fd(self.stat.as_raw_fd())
        }
    }

    fn exited_fd(fd: libc::c_int) -> bool {
        let mut byte = 0_u8;
        // SAFETY: the one-byte output is writable. An invalid integer fd is a
        // syscall error, not a Rust borrowed/owned-descriptor construction.
        // A nonempty pread at zero resets seq_file's iterator and cached bytes.
        let result = unsafe { libc::pread(fd, (&mut byte as *mut u8).cast(), 1, 0) };
        result == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{
            fs::OpenOptions,
            sync::atomic::{AtomicU64, Ordering},
        };

        #[test]
        fn ordinary_files_and_unknown_descriptors_are_not_exit_evidence() {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "nazo-exit-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            let result = Witness::from_file(file);
            std::fs::remove_file(path).unwrap();
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
            assert!(!exited_fd(-1));
            let current = Witness::capture().unwrap();
            assert!(!exited_fd(current.stat.as_raw_fd()));
            assert!(!exited_fd(current.stat.as_raw_fd()));
        }

        #[test]
        fn dropping_the_witness_releases_its_descriptor() {
            let witness = Witness::capture().unwrap();
            let fd = witness.stat.as_raw_fd();
            let before = witness.stat.metadata().unwrap();
            drop(witness);
            let mut after = MaybeUninit::<libc::stat>::uninit();
            // SAFETY: valid output storage; a closed fd is an ordinary error.
            if unsafe { libc::fstat(fd, after.as_mut_ptr()) } == -1 {
                assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::EBADF));
            } else {
                // Another concurrent test may reuse the integer descriptor.
                use std::os::unix::fs::MetadataExt;
                // SAFETY: fstat succeeded.
                let after = unsafe { after.assume_init() };
                assert_ne!(
                    (before.dev(), before.ino()),
                    (after.st_dev as u64, after.st_ino as u64)
                );
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;

    const SEND: libc::c_uint = 1 << 16;
    const DEAD_NAME: libc::c_uint = 1 << 20;

    #[link(name = "System")]
    unsafe extern "C" {
        fn mach_port_type(
            task: libc::mach_port_t,
            name: libc::mach_port_t,
            kind: *mut libc::c_uint,
        ) -> libc::kern_return_t;
        fn mach_port_deallocate(
            task: libc::mach_port_t,
            name: libc::mach_port_t,
        ) -> libc::kern_return_t;
    }

    #[derive(Debug)]
    pub(super) struct Witness {
        task: libc::mach_port_t,
        port: libc::mach_port_t,
    }

    impl Witness {
        pub(super) fn capture() -> io::Result<Self> {
            // SAFETY: these return the current task name and a newly acquired
            // send uref. This is not a borrowed pthread port taken after exit.
            let task = unsafe { libc::mach_task_self() };
            let port = unsafe { libc::mach_thread_self() };
            if port == 0 || port == libc::mach_port_t::MAX {
                return Err(io::Error::other(
                    "mach_thread_self returned no live send right",
                ));
            }
            let witness = Self { task, port };
            if witness.port_type() != Some(SEND) {
                return Err(io::Error::other(
                    "thread exit witness did not acquire a send right",
                ));
            }
            // Both lookups occur in the still-running worker. This rejects a
            // substituted THREAD_KERNEL_PORT instead of observing its death.
            // The independent send uref above remains the resource we own.
            let pthread_port = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
            if port != pthread_port {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "thread-self is not the live pthread control port",
                ));
            }
            Ok(witness)
        }

        fn port_type(&self) -> Option<libc::c_uint> {
            let mut kind = 0;
            // SAFETY: we retain this send/dead-name uref in the same task, and
            // kind is writable. Query errors remain unknown.
            (unsafe { mach_port_type(self.task, self.port, &mut kind) } == libc::KERN_SUCCESS)
                .then_some(kind & (SEND | DEAD_NAME))
        }

        pub(super) fn exited<T>(&self, _handle: &JoinHandle<T>) -> bool {
            self.port_type() == Some(DEAD_NAME)
        }
    }

    impl Drop for Witness {
        fn drop(&mut self) {
            // SAFETY: capture acquired exactly our send uref. Death converts it
            // to a dead-name uref; neither query nor Rust join consumes it.
            let _ = unsafe { mach_port_deallocate(self.task, self.port) };
        }
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        ffi::c_void,
        os::windows::io::{AsHandle, AsRawHandle},
    };

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    }

    #[derive(Debug)]
    pub(super) struct Witness;
    impl Witness {
        pub(super) fn capture() -> io::Result<Self> {
            Ok(Self)
        }
        pub(super) fn exited<T>(&self, handle: &JoinHandle<T>) -> bool {
            // SAFETY: the actual JoinHandle keeps this borrowed HANDLE valid.
            // Zero timeout is a query; only WAIT_OBJECT_0 proves termination.
            unsafe { WaitForSingleObject(handle.as_handle().as_raw_handle(), 0) == 0 }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod native {
    use super::*;
    #[derive(Debug)]
    pub(super) struct Witness;
    impl Witness {
        pub(super) fn capture() -> io::Result<Self> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "native thread exit witness is not implemented for this platform",
            ))
        }
        pub(super) fn exited<T>(&self, _handle: &JoinHandle<T>) -> bool {
            false
        }
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
#[path = "thread_exit/tests.rs"]
mod tests;

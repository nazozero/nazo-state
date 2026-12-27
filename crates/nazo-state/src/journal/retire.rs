use std::fs::File;
const LARGE_FILE: u64 = 64 << 20;
// Bound time spent in a single kernel call before yielding to foreground work.
#[cfg(target_os = "linux")]
const RETIRE_CHUNK: usize = 8 << 20;

// Only the detached generation is eligible. A surviving hard link may
// still be in use, so leave its page cache alone. Advice never gates close.
#[cfg(target_os = "linux")]
fn retire_file(file: File, mut discard: impl FnMut(std::os::fd::BorrowedFd<'_>, u64, u64) -> bool) {
    use std::os::{fd::AsFd, unix::fs::MetadataExt};
    let Ok(meta) = file.metadata() else { return };
    if !meta.is_file() || meta.nlink() != 0 || meta.len() < LARGE_FILE {
        return;
    }
    for offset in (0..meta.len()).step_by(RETIRE_CHUNK) {
        let len = (meta.len() - offset).min(RETIRE_CHUNK as u64);
        let advised = discard(file.as_fd(), offset, len);
        #[cfg(test)]
        crate::journal::fixed::tests::at("discarding").unwrap();
        if !advised {
            break;
        }
        std::thread::yield_now();
    }
}

// Linux can spend hundreds of milliseconds reclaiming an unlinked WAL on
// final close. The replacement and its directory are already durable here.
// Bound outstanding disk space to one retired generation per process. Small files,
// simultaneous retirements and thread creation failures close on the caller.
pub(crate) fn retire_unlinked(files: [Option<File>; 2]) {
    use std::sync::atomic::{AtomicBool, Ordering};

    static BUSY: AtomicBool = AtomicBool::new(false);
    struct Permit;
    impl Drop for Permit {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }

    if !files
        .iter()
        .flatten()
        .any(|file| file.metadata().is_ok_and(|meta| meta.len() >= LARGE_FILE))
        || BUSY.swap(true, Ordering::Acquire)
    {
        return;
    }
    let permit = Permit;
    // A failed spawn drops the closure, including the files and permit.
    let _ = std::thread::Builder::new()
        .name("nazo-wal-close".into())
        .spawn(move || {
            #[cfg(test)]
            crate::journal::fixed::tests::before_close(&files);
            #[cfg(target_os = "linux")]
            nazo_linux_io::background_retirement();
            #[cfg(not(target_family = "wasm"))]
            for file in files.into_iter().flatten() {
                #[cfg(target_os = "linux")]
                retire_file(file, nazo_linux_io::discard_pages);
                #[cfg(not(target_os = "linux"))]
                drop(file);
            }
            drop(permit);
        });
}

#[cfg(all(test, target_os = "linux"))]
#[path = "../../tests/unit/retire.rs"]
mod retire_tests;

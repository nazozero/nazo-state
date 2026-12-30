use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) struct Directory(pub PathBuf, Option<&'static str>);

impl Directory {
    pub(super) fn new() -> Self {
        Self::in_root(std::env::temp_dir())
    }

    pub(super) fn in_root(root: PathBuf) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!("nazo-server-test-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path, None),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("temporary directory: {e}"),
            }
        }
    }

    // Each integration binary includes this file separately.
    #[allow(dead_code)]
    pub(super) fn retain_on_failure(mut self, label: &'static str) -> Self {
        self.1 = Some(label);
        self
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        if let Some(label) = self.1
            && std::thread::panicking()
        {
            eprintln!("retained {label} fixture: {}", self.0.display());
            return;
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

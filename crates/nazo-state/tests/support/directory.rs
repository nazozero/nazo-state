use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) struct Directory(pub PathBuf);

impl Directory {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = env!("CARGO_CRATE_NAME");
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(|| match name {
                "crash" => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/crash-tests"),
                _ => std::env::temp_dir(),
            });
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        Self(root.join(format!("nazo-{name}-{}-{id}", std::process::id())))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

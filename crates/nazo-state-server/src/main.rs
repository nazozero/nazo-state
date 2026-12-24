#[cfg(all(target_os = "linux", target_env = "gnu", feature = "server-jemalloc"))]
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Sparse worker arenas can fault in two huge pages each before serving
    // any clients. Keep this policy local to the standalone server.
    #[cfg(all(target_os = "linux", target_env = "gnu", feature = "server-jemalloc"))]
    // SAFETY: PR_SET_THP_DISABLE takes only integer arguments. Kernels or
    // sandboxes that reject the hint retain their existing page policy.
    unsafe {
        libc::prctl(libc::PR_SET_THP_DISABLE, 1usize, 0usize, 0usize, 0usize);
    }
    nazo_state_server::run()
}

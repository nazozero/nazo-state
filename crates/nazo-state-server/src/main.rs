#[cfg(all(target_os = "linux", target_env = "gnu", feature = "server-jemalloc"))]
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    nazo_state_server::run()
}

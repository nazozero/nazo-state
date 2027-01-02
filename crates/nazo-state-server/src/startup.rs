//! Standalone service configuration, capability checks and backend selection.
use super::*;
use engine::Persisted;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

fn cluster_configured() -> bool {
    #[cfg(feature = "cluster")]
    {
        cluster::CONFIG.get().is_some()
    }
    #[cfg(not(feature = "cluster"))]
    {
        false
    }
}

// File loading has expanded the positional arguments. Keep each flag with
// its own operands even if a path or replica host looks like another flag.
fn arguments(mut args: &[OsString]) -> impl Iterator<Item = (&str, &[OsString])> {
    std::iter::from_fn(move || {
        let (flag, rest) = args.split_first()?;
        let name = flag.to_str().and_then(|s| s.strip_prefix("--"));
        let width = name.map_or(0, |s| config::option_values(s.as_bytes()));
        let (values, remaining) = rest.split_at(width.min(rest.len()));
        args = remaining;
        Some((name.unwrap_or_default(), values))
    })
}

#[cfg(any(not(feature = "replication"), not(feature = "sentinel")))]
fn validate_capability_options(options: &[OsString]) -> Result<(), &'static str> {
    for (name, _) in arguments(options) {
        #[cfg(not(feature = "sentinel"))]
        if name.starts_with("sentinel") {
            return Err("Sentinel support is not compiled in");
        }
        #[cfg(not(feature = "replication"))]
        if matches!(
            name,
            "replicaof"
                | "replica-serve-stale-data"
                | "slave-serve-stale-data"
                | "replica-ignore-maxmemory"
                | "slave-ignore-maxmemory"
        ) {
            return Err("replication capability is disabled in this build");
        }
    }
    Ok(())
}

fn parse_options<'a>(
    args: &'a [OsString],
    initial: &mut config::Initial,
    diagnostics: &mut diagnostics::Options,
    memory: &mut memory_controls::Options,
    #[cfg(feature = "replication")] serve_stale: &mut bool,
) -> Result<BTreeMap<&'a str, &'a [OsString]>, String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut remaining = BTreeMap::new();
    for (name, values) in arguments(args) {
        let value = values.first().map(|arg| arg.as_encoded_bytes());
        // Repeated diagnostic and memory options are applied in input order.
        if let Some(value) = value
            && let Some(result) = diagnostics
                .set(name.as_bytes(), value)
                .or_else(|| memory.set(name.as_bytes(), value))
        {
            result?;
            continue;
        }
        #[cfg(feature = "replication")]
        if matches!(name, "replica-serve-stale-data" | "slave-serve-stale-data") {
            *serve_stale = match value {
                Some(v) if v.eq_ignore_ascii_case(b"yes") => true,
                Some(v) if v.eq_ignore_ascii_case(b"no") => false,
                _ => return Err("--replica-serve-stale-data requires yes|no".into()),
            };
            continue;
        }
        if let Some(result) = initial.set(name.as_bytes(), value.unwrap_or_default()) {
            value.ok_or("missing configuration option value")?;
            if result.is_err() && name == "bitmap-default-roaring" {
                return Err("bitmap-default-roaring must be 'yes' or 'no'".into());
            }
            result?;
            if !seen.insert(name) {
                return Err("duplicate server option".into());
            }
        } else if remaining.insert(name, values).is_some() {
            return Err("duplicate server option".into());
        }
    }
    Ok(remaining)
}

const DEFAULT_ADDRESS: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 6379);

/// Run the standalone TCP service using the process command-line arguments.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Register private expedited membarrier while the process is still
    // single-threaded so Linux skips multi-thread synchronize_rcu() on first command.
    client::pause::init_membarrier();
    let args = std::env::args_os().skip(1);
    #[cfg(feature = "tls")]
    let mut args = args.peekable();
    #[cfg(feature = "tls")]
    let require_tls = args.next_if_eq("--require-tls").is_some();
    let mut options = args.collect::<Vec<_>>();
    if options == ["--help"] || options == ["-h"] {
        println!(
            "Usage: nazo-state-server [IP:PORT] [CONNECTION_LIMIT] [WAL_DIRECTORY [sync]] [--config PATH]\n\
            Defaults: {DEFAULT_ADDRESS}, {} clients, memory only.\n\
            A WAL directory enables --appendfsync everysec --ack-after-write no.\n\
            Use --appendfsync always to wait for durable writes.\n\
            Options: --listen IP:PORT --maxclients COUNT --wal-dir PATH --databases COUNT|unlimited\n\
            --appendonly yes|no --appendfsync no|everysec|always --ack-after-write yes|no",
            config::Initial::default().max_clients
        );
        #[cfg(feature = "disk")]
        println!(
            "Disk storage: DIRECTORY disk or DIRECTORY tiered CACHE_BYTES (synchronous commits)."
        );
        return Ok(());
    }
    let config::file::Launch {
        auth,
        listen,
        wal_dir,
        #[cfg(feature = "disk")]
        disk_cache,
    } = config::file::load(&mut options)?;
    let address = listen.unwrap_or(DEFAULT_ADDRESS);
    #[cfg(any(not(feature = "replication"), not(feature = "sentinel")))]
    validate_capability_options(&options)?;
    #[cfg(feature = "tls")]
    {
        crate::tls::configure(&mut options)?;
        // The packaged entry and the provider read the file on opposite sides
        // of exec. A concurrent config replacement must never downgrade TLS.
        if require_tls && !crate::tls::enabled() {
            return Err("TLS configuration required by the package entry".into());
        }
    }
    let mut persistence_options = persistence::arguments(&mut options)?;
    let mut initial = config::Initial::default();
    let mut diagnostic_options = diagnostics::Options::default();
    let mut memory_options = memory_controls::Options::default();
    #[cfg(feature = "replication")]
    let mut serve_stale = true;
    let mut options = parse_options(
        &options,
        &mut initial,
        &mut diagnostic_options,
        &mut memory_options,
        #[cfg(feature = "replication")]
        &mut serve_stale,
    )?;
    #[cfg(feature = "sentinel")]
    if options.remove("sentinel").is_some() {
        let file = match options.remove("sentinel-config-file") {
            Some(values) => PathBuf::from(values.first().ok_or("missing Sentinel state path")?),
            None => PathBuf::from("sentinel-state.json"),
        };
        let mut deny_scripts = true;
        if let Some(values) = options.remove("sentinel-deny-scripts-reconfig") {
            deny_scripts = match values.first().and_then(|arg| arg.to_str()) {
                Some("yes") => true,
                Some("no") => false,
                _ => return Err("--sentinel-deny-scripts-reconfig requires yes|no".into()),
            };
        }
        sentinel::CONFIG
            .set(sentinel::Options { file, deny_scripts })
            .map_err(|_| "Sentinel already configured")?;
    }
    diagnostics::INITIAL
        .set(diagnostic_options)
        .map_err(|_| "diagnostics already configured")?;
    #[cfg(feature = "disk")]
    if disk_cache.is_some() {
        memory_options.validate_disk()?;
    }
    memory_controls::INITIAL
        .set(memory_options)
        .map_err(|_| "memory policy already configured")?;
    #[cfg(feature = "replication")]
    replication::follower::INITIAL_SERVE_STALE
        .set(serve_stale)
        .map_err(|_| "replica serving policy already configured")?;
    initial.array.validate()?;
    initial.stream.validate()?;
    let clients = initial.max_clients;
    config::INITIAL
        .set(initial)
        .map_err(|_| "server settings already configured")?;

    if auth.file.is_some() && !auth.users.is_empty() {
        return Err("cannot combine aclfile with inline users".into());
    }
    acl::OPTIONS
        .set(auth)
        .map_err(|_| "authentication already configured")?;
    if let Some(values) = options.remove("enable-debug-command") {
        let mode = match values.first().and_then(|value| value.to_str()) {
            Some("yes") => debug::Mode::Yes,
            Some("local") => debug::Mode::Local,
            Some("no") => debug::Mode::No,
            _ => return Err("--enable-debug-command requires yes|no|local".into()),
        };
        debug::MODE
            .set(mode)
            .map_err(|_| "debug mode already configured")?;
    }
    #[cfg(feature = "replication")]
    if let Some(values) = options.remove("replicaof") {
        use std::net::ToSocketAddrs;
        let addr = values
            .first()
            .and_then(|h| h.to_str())
            .zip(
                values
                    .get(1)
                    .and_then(|s| s.to_str())
                    .and_then(|p| p.parse::<u16>().ok()),
            )
            .ok_or("--replicaof HOST PORT")?;
        let endpoint = addr
            .to_socket_addrs()?
            .next()
            .ok_or("unresolved upstream")?;
        replication::follower::INITIAL
            .set(endpoint)
            .map_err(|_| "upstream already configured")?;
    }
    if let Some(values) = options.remove("cluster-enabled") {
        let enabled = match values.first().and_then(|value| value.to_str()) {
            Some("yes") => true,
            Some("no") => false,
            _ => return Err("--cluster-enabled requires yes|no".into()),
        };
        if enabled {
            #[cfg(not(feature = "cluster"))]
            return Err("cluster capability is disabled in this build".into());
            #[cfg(feature = "cluster")]
            {
                let mut cfg = cluster::Options {
                    bus_port: None,
                    protected: true,
                    file: PathBuf::from("nodes.conf"),
                    timeout: Duration::from_millis(15000),
                };
                let mut value = |name: &str| {
                    options
                        .remove(name)
                        .map(|args| args.first().ok_or("missing cluster option value"))
                        .transpose()
                };
                if let Some(port) = value("cluster-port")? {
                    cfg.bus_port = Some(port.to_str().ok_or("invalid cluster port")?.parse()?);
                }
                if let Some(path) = value("cluster-config-file")? {
                    cfg.file = path.into();
                }
                if let Some(timeout) = value("cluster-node-timeout")? {
                    cfg.timeout = Duration::from_millis(
                        timeout.to_str().ok_or("invalid cluster timeout")?.parse()?,
                    );
                }
                if let Some(protected) = value("cluster-bus-port-protected-mode")? {
                    cfg.protected = match protected.to_str() {
                        Some("yes") => true,
                        Some("no") => false,
                        _ => return Err("invalid cluster protected mode".into()),
                    };
                }
                cluster::CONFIG
                    .set(cfg)
                    .map_err(|_| "cluster already configured")?;
            }
        }
    }
    let limit = match options.remove("databases") {
        Some(values) => database::DatabaseLimit::from_option(
            values.first().ok_or("--databases requires a value")?,
        )?,
        None => database::DatabaseLimit::Redis(16),
    };
    database::DATABASES
        .set(if cluster_configured() {
            database::DatabaseLimit::Redis(1)
        } else {
            limit
        })
        .map_err(|_| "databases already configured")?;
    if !options.is_empty() {
        return Err("unknown server option".into());
    }
    #[cfg(feature = "sentinel")]
    let data_role = {
        #[cfg(feature = "replication")]
        {
            cluster_configured() || replication::follower::INITIAL.get().is_some()
        }
        #[cfg(not(feature = "replication"))]
        {
            cluster_configured()
        }
    };
    #[cfg(feature = "sentinel")]
    if sentinel::enabled() && data_role {
        return Err("Sentinel mode cannot be combined with a data-node role".into());
    }
    #[cfg(feature = "disk")]
    if disk_cache.is_some() {
        if cluster_configured() {
            return Err("disk storage requires a dedicated standalone directory".into());
        }
        #[cfg(feature = "replication")]
        if replication::follower::INITIAL.get().is_some() {
            return Err("disk storage does not support replica mode".into());
        }
        #[cfg(feature = "sentinel")]
        if sentinel::enabled() {
            return Err("disk storage cannot be combined with Sentinel".into());
        }
        persistence_options.disk = true;
    }
    let durable = persistence_options.resolve(wal_dir)?;
    persistence::INITIAL
        .set(persistence_options)
        .map_err(|_| "persistence already configured")?;
    let socket = TcpListener::bind(address)?;
    #[cfg(feature = "tls")]
    let plaintext = !crate::tls::enabled();
    #[cfg(not(feature = "tls"))]
    let plaintext = true;
    if plaintext && !address.ip().is_loopback() {
        eprintln!("warning: plaintext on {address}; restrict access or enable TLS");
    }
    match durable {
        Some((path, policy)) => {
            #[cfg(feature = "disk")]
            if let Some(budget) = disk_cache {
                let store = nazo_state::DiskStore::open_tiered(path, budget)?;
                admission::serve(socket, engine::Disk::new(store)?, clients)?;
                return Ok(());
            }
            serve_durable(socket, path, policy, clients)?;
        }
        None => admission::serve(socket, Memory::default(), clients)?,
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn serve_durable(
    socket: TcpListener,
    path: PathBuf,
    policy: persistence::Fsync,
    clients: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    match policy {
        persistence::Fsync::Always => {
            admission::serve(socket, Persisted::<true>::open(path)?, clients)?
        }
        persistence::Fsync::No | persistence::Fsync::Everysec => {
            admission::serve(socket, Persisted::<false>::open(path)?, clients)?
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/startup.rs"]
mod tests;

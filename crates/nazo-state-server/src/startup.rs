//! Standalone service configuration, capability checks and backend selection.
use super::*;
use engine::Persisted;
use std::net::SocketAddr;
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

#[cfg(any(not(feature = "replication"), not(feature = "sentinel")))]
fn validate_capability_options(options: &[std::ffi::OsString]) -> Result<(), &'static str> {
    // Inspect option positions only: an option-like password is a value.
    // Sentinel is a flag; a replica endpoint takes a host and a port.
    let mut remaining = options.iter();
    while let Some(option) = remaining.next() {
        let name = option.as_encoded_bytes();
        #[cfg(not(feature = "sentinel"))]
        if name.starts_with(b"--sentinel") {
            return Err("Sentinel support is not compiled in");
        }
        #[cfg(not(feature = "replication"))]
        if matches!(
            name,
            b"--replicaof"
                | b"--replica-serve-stale-data"
                | b"--slave-serve-stale-data"
                | b"--replica-ignore-maxmemory"
                | b"--slave-ignore-maxmemory"
        ) {
            return Err("replication capability is disabled in this build");
        }
        if let Some(name) = name.strip_prefix(b"--") {
            for _ in 0..config::option_values(name) {
                remaining.next();
            }
        }
    }
    Ok(())
}

fn take_initial_options(
    initial: &mut config::Initial,
    options: &mut Vec<std::ffi::OsString>,
) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 0;
    while index < options.len() {
        let Some(name) = options[index].as_encoded_bytes().strip_prefix(b"--") else {
            index += 1;
            continue;
        };
        let value = options.get(index + 1).map(|arg| arg.as_encoded_bytes());
        let Some(result) = initial.set(name, value.unwrap_or_default()) else {
            index += 1 + config::option_values(name);
            continue;
        };
        value.ok_or("missing configuration option value")?;
        if result.is_err() && name == b"bitmap-default-roaring" {
            return Err("bitmap-default-roaring must be 'yes' or 'no'".into());
        }
        result?;
        let flag = options.drain(index..index + 2).next().unwrap();
        if !seen.insert(flag) {
            return Err("duplicate server option".into());
        }
    }
    Ok(())
}

/// Run the standalone TCP service using the process command-line arguments.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Register private expedited membarrier while the process is still
    // single-threaded so Linux skips multi-thread synchronize_rcu() on first command.
    client::pause::init_membarrier();
    let mut args = std::env::args_os().skip(1).peekable();
    #[cfg(feature = "tls")]
    let require_tls = args.next_if_eq("--require-tls").is_some();
    let address: SocketAddr = args
        .next()
        .ok_or(
            "usage: nazo-state-server LOOPBACK:PORT CONNECTION_LIMIT [DURABLE_DIRECTORY [sync]] [--config PATH] [--appendonly yes|no] [--appendfsync no|everysec|always] [--ack-after-write yes|no] [--databases COUNT|unlimited]",
        )?
        .to_str()
        .ok_or("address encoding")?
        .parse()?;
    let mut options = args.collect::<Vec<_>>();
    let auth = config::file::load(&mut options)?;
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
    #[cfg(feature = "sentinel")]
    if let Some(index) = options.iter().position(|arg| arg == "--sentinel") {
        options.remove(index);
        let mut file = PathBuf::from("sentinel-state.json");
        let mut deny_scripts = true;
        if let Some(index) = options
            .iter()
            .position(|arg| arg == "--sentinel-config-file")
        {
            file = PathBuf::from(
                options
                    .get(index + 1)
                    .ok_or("missing Sentinel state path")?,
            );
            options.drain(index..index + 2);
        }
        if let Some(index) = options
            .iter()
            .position(|arg| arg == "--sentinel-deny-scripts-reconfig")
        {
            deny_scripts = match options.get(index + 1).and_then(|arg| arg.to_str()) {
                Some("yes") => true,
                Some("no") => false,
                _ => return Err("--sentinel-deny-scripts-reconfig requires yes|no".into()),
            };
            options.drain(index..index + 2);
        }
        sentinel::CONFIG
            .set(sentinel::Options { file, deny_scripts })
            .map_err(|_| "Sentinel already configured")?;
    }
    let mut initial = config::Initial::default();
    let mut diagnostic_options = diagnostics::Options::default();
    let mut diagnostic_index = 0;
    while diagnostic_index < options.len() {
        let Some(name) = options[diagnostic_index]
            .to_str()
            .and_then(|name| name.strip_prefix("--"))
        else {
            diagnostic_index += 1;
            continue;
        };
        let Some(value) = options.get(diagnostic_index + 1) else {
            diagnostic_index += 1;
            continue;
        };
        if let Some(result) = diagnostic_options.set(name.as_bytes(), value.as_encoded_bytes()) {
            result?;
            options.drain(diagnostic_index..diagnostic_index + 2);
        } else {
            diagnostic_index += 1;
        }
    }
    diagnostics::INITIAL
        .set(diagnostic_options)
        .map_err(|_| "diagnostics already configured")?;
    let mut memory_options = memory_controls::Options::default();
    let mut memory_index = 0;
    while memory_index < options.len() {
        let Some(name) = options[memory_index]
            .to_str()
            .and_then(|name| name.strip_prefix("--"))
        else {
            memory_index += 1;
            continue;
        };
        let Some(value) = options.get(memory_index + 1) else {
            memory_index += 1;
            continue;
        };
        if let Some(result) = memory_options.set(name.as_bytes(), value.as_encoded_bytes()) {
            result?;
            options.drain(memory_index..memory_index + 2);
        } else {
            memory_index += 1;
        }
    }
    memory_controls::INITIAL
        .set(memory_options)
        .map_err(|_| "memory policy already configured")?;
    #[cfg(feature = "replication")]
    let mut serve_stale = true;
    #[cfg(feature = "replication")]
    while let Some(index) = options
        .iter()
        .position(|arg| arg == "--replica-serve-stale-data" || arg == "--slave-serve-stale-data")
    {
        serve_stale = match options.get(index + 1).and_then(|arg| arg.to_str()) {
            Some(value) if value.eq_ignore_ascii_case("yes") => true,
            Some(value) if value.eq_ignore_ascii_case("no") => false,
            _ => return Err("--replica-serve-stale-data requires yes|no".into()),
        };
        options.drain(index..index + 2);
    }
    #[cfg(feature = "replication")]
    replication::follower::INITIAL_SERVE_STALE
        .set(serve_stale)
        .map_err(|_| "replica serving policy already configured")?;
    if options
        .first()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.bytes().all(|b| b.is_ascii_digit()) && !value.is_empty())
    {
        initial.max_clients = options
            .remove(0)
            .to_str()
            .ok_or("connection limit encoding")?
            .parse()?;
    }
    let address_allowed = address.ip().is_loopback();
    #[cfg(feature = "tls")]
    let address_allowed = address_allowed || crate::tls::mutual();
    if !address_allowed || initial.max_clients == 0 || initial.max_clients > u32::MAX as usize {
        #[cfg(feature = "tls")]
        if !address_allowed {
            return Err("non-loopback requires mutual TLS".into());
        }
        return Err("address must be loopback, connection limit 1..=4294967295".into());
    }
    take_initial_options(&mut initial, &mut options)?;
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
    if let Some(i) = options.iter().position(|a| a == "--enable-debug-command") {
        let mode = match options.get(i + 1).and_then(|value| value.to_str()) {
            Some("yes") => debug::Mode::Yes,
            Some("local") => debug::Mode::Local,
            Some("no") => debug::Mode::No,
            _ => return Err("--enable-debug-command requires yes|no|local".into()),
        };
        debug::MODE
            .set(mode)
            .map_err(|_| "debug mode already configured")?;
        options.drain(i..i + 2);
    }
    #[cfg(feature = "replication")]
    if let Some(i) = options.iter().position(|a| a == "--replicaof") {
        use std::net::ToSocketAddrs;
        let addr = options
            .get(i + 1)
            .and_then(|h| h.to_str())
            .zip(
                options
                    .get(i + 2)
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
        options.drain(i..i + 3);
    }
    if let Some(i) = options.iter().position(|a| a == "--cluster-enabled") {
        let enabled = options.get(i + 1).is_some_and(|a| a == "yes");
        if !enabled && !options.get(i + 1).is_some_and(|a| a == "no") {
            return Err("--cluster-enabled requires yes|no".into());
        }
        options.drain(i..i + 2);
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
                for name in [
                    "--cluster-port",
                    "--cluster-config-file",
                    "--cluster-node-timeout",
                    "--cluster-bus-port-protected-mode",
                ] {
                    if let Some(i) = options.iter().position(|a| a == name) {
                        let value = options.get(i + 1).ok_or("missing cluster option value")?;
                        match name {
                            "--cluster-port" => {
                                cfg.bus_port =
                                    Some(value.to_str().ok_or("invalid cluster port")?.parse()?)
                            }
                            "--cluster-config-file" => cfg.file = value.into(),
                            "--cluster-bus-port-protected-mode" => {
                                cfg.protected = match value.to_str() {
                                    Some("yes") => true,
                                    Some("no") => false,
                                    _ => return Err("invalid cluster protected mode".into()),
                                };
                            }
                            _ => {
                                cfg.timeout = Duration::from_millis(
                                    value.to_str().ok_or("invalid cluster timeout")?.parse()?,
                                )
                            }
                        }
                        options.drain(i..i + 2);
                    }
                }
                cluster::CONFIG
                    .set(cfg)
                    .map_err(|_| "cluster already configured")?;
            }
        }
    }
    let limit = match options.as_slice() {
        [.., flag, value] if flag == "--databases" => {
            let limit = database::DatabaseLimit::from_option(value)?;
            options.truncate(options.len() - 2);
            limit
        }
        [.., flag] if flag == "--databases" => return Err("--databases requires a value".into()),
        _ => database::DatabaseLimit::Redis(16),
    };
    database::DATABASES
        .set(if cluster_configured() {
            database::DatabaseLimit::Redis(1)
        } else {
            limit
        })
        .map_err(|_| "databases already configured")?;
    if options
        .first()
        .is_some_and(|arg| arg.as_encoded_bytes().starts_with(b"--"))
    {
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
    let mut positional = options.into_iter();
    let durable = positional.next().map(PathBuf::from);
    let policy = positional.next();
    if positional.next().is_some() {
        return Err("too many arguments".into());
    }
    let policy = policy
        .as_ref()
        .map(|p| p.to_str().ok_or("invalid persistence mode"))
        .transpose()?;
    let durable = persistence_options.resolve(durable, policy)?;
    let policy = persistence_options.appendfsync;
    persistence::INITIAL
        .set(persistence_options)
        .map_err(|_| "persistence already configured")?;
    let socket = TcpListener::bind(address)?;
    match durable {
        Some(path) => serve_durable(socket, path, policy.expect("resolved WAL policy"), clients)?,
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

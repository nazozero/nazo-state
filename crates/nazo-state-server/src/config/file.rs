//! File options precede explicit CLI overrides. Only CONFIG REWRITE writes to disk.
use super::*;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
};

struct Source {
    path: PathBuf,
    deferred: Vec<Vec<u8>>,
}
static SOURCE: OnceLock<Source> = OnceLock::new();

fn fields(line: &[u8]) -> io::Result<Vec<Vec<u8>>> {
    if line.trim_ascii_start().starts_with(b"#") {
        return Ok(Vec::new());
    }
    let mut words = resp::quoted_args(line)?;
    if let Some(name) = words.first_mut() {
        name.make_ascii_lowercase();
        if name.is_empty() || !name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-') {
            return Err(io::Error::other("invalid configuration directive"));
        }
    }
    Ok(words)
}

#[derive(Default)]
pub(crate) struct Launch {
    pub(crate) auth: crate::acl::Options,
    pub(crate) listen: Option<SocketAddr>,
    pub(crate) wal_dir: Option<PathBuf>,
    // Zero selects disk without a value cache. None keeps the resident store.
    #[cfg(feature = "disk")]
    pub(crate) disk_cache: Option<usize>,
}

impl Launch {
    fn set_endpoint(
        &mut self,
        name: &str,
        value: &OsStr,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if value.is_empty() || value.as_encoded_bytes().starts_with(b"--") {
            return Err(format!("missing value for {name}").into());
        }
        match name {
            "listen" => self.listen = Some(value.to_str().ok_or("address encoding")?.parse()?),
            "wal-dir" => self.wal_dir = Some(value.into()),
            _ => unreachable!(),
        }
        Ok(())
    }
}

#[cfg(feature = "disk")]
fn disk_mode(mode: &[u8], next: Option<&[u8]>) -> Result<(usize, usize), String> {
    // The mode consumes one word, plus a required cache budget for tiered.
    match mode {
        b"disk" => Ok((0, 1)),
        b"tiered" => {
            let bytes = next.ok_or("tiered requires CACHE_BYTES")?;
            Ok((integer(bytes, 1, usize::MAX as u64, true)? as usize, 2))
        }
        _ => Err("unknown persistence mode".into()),
    }
}

fn looks_like_address(value: &OsStr) -> bool {
    let bytes = value.as_encoded_bytes();
    !bytes.contains(&b'/')
        && !bytes.contains(&b'\\')
        && (bytes.contains(&b':')
            || value
                .to_str()
                .is_some_and(|s| s.parse::<Ipv4Addr>().is_ok()))
}

pub(crate) fn load(options: &mut Vec<OsString>) -> Result<Launch, Box<dyn std::error::Error>> {
    let mut launch = Launch::default();
    let mut flags = BTreeSet::new();
    let mut path = None;
    let mut mode_seen = false;
    let mut i = 0;
    while i < options.len() {
        match options[i].to_str() {
            // Consume credentials here so an option-like password cannot
            // become a flag in any subsequent startup parser.
            Some(
                flag @ ("--config" | "--requirepass" | "--aclfile" | "--listen" | "--wal-dir"),
            ) => {
                if !flags.insert(flag.as_bytes()[2..].to_vec()) {
                    return Err(format!("duplicate {flag}").into());
                }
                let value = options
                    .get(i + 1)
                    .ok_or_else(|| format!("missing value for {flag}"))?;
                match flag {
                    "--config" => path = Some(fs::canonicalize(value)?),
                    "--listen" | "--wal-dir" => launch.set_endpoint(&flag[2..], value)?,
                    "--requirepass" => {
                        launch.auth.override_password = true;
                        launch.auth.password = Some(value.as_encoded_bytes().to_vec());
                    }
                    _ => launch.auth.file = Some(PathBuf::from(value)),
                }
                options.drain(i..i + 2);
            }
            Some(flag) if flag.starts_with("--") => {
                let name = &flag.as_bytes()[2..];
                if !flags.insert(canonical(name).to_vec()) && name == b"appendfsync" {
                    return Err("specify only one of positional sync or --appendfsync".into());
                }
                i += 1 + option_values(name);
            }
            // Expand positional aliases at argument boundaries, before file
            // precedence is decided. The next iteration consumes the named option.
            _ if launch.wal_dir.is_none() => {
                let value = options[i].as_encoded_bytes();
                if value.is_empty() || value.starts_with(b"-") {
                    return Err("expected an address or WAL directory".into());
                }
                let has_limit = flags.contains(b"maxclients".as_slice());
                let flag = if looks_like_address(&options[i]) {
                    "--listen"
                } else if !has_limit && value.iter().all(u8::is_ascii_digit) {
                    "--maxclients"
                } else {
                    "--wal-dir"
                };
                options.insert(i, flag.into());
            }
            _ if mode_seen => return Err("duplicate persistence mode".into()),
            #[cfg(feature = "disk")]
            Some(mode @ ("disk" | "tiered")) => {
                mode_seen = true;
                let (budget, consumed) = disk_mode(
                    mode.as_bytes(),
                    options.get(i + 1).map(|s| s.as_encoded_bytes()),
                )?;
                launch.disk_cache = Some(budget);
                options.drain(i..i + consumed);
            }
            Some("sync") => {
                mode_seen = true;
                options[i] = "always".into();
                options.insert(i, "--appendfsync".into());
            }
            _ => return Err("unknown persistence mode".into()),
        }
    }
    #[cfg(all(nazo_tls_entry, not(feature = "tls")))]
    if flags.iter().any(|name| name.starts_with(b"tls-")) {
        return exec_tls();
    }
    let Some(path) = path else { return Ok(launch) };
    let mut directives = BTreeMap::new();
    for line in fs::read(&path)?.split(|b| *b == b'\n') {
        let mut words = fields(line)?;
        if words.is_empty() {
            continue;
        }
        let name = String::from_utf8(canonical(&words.remove(0)).to_vec())?;
        if name == "user" {
            launch.auth.users.extend_from_slice(line);
            launch.auth.users.push(b'\n');
            continue;
        }
        // A directory and its optional storage mode are one setting. A CLI
        // directory replaces the whole setting, as does a later file entry.
        #[cfg(feature = "disk")]
        if name == "wal-dir" {
            let cache = if let Some(mode) = words.get(1) {
                let (budget, consumed) = disk_mode(mode, words.get(2).map(Vec::as_slice))?;
                words.drain(1..=consumed);
                Some(budget)
            } else {
                None
            };
            if !flags.contains(name.as_bytes()) {
                launch.disk_cache = cache;
            }
        }
        if words.len() != option_values(name.as_bytes()) {
            return Err(format!("wrong number of arguments for {name}").into());
        }
        if !flags.contains(name.as_bytes()) {
            directives.insert(name, words);
        }
    }
    #[cfg(all(nazo_tls_entry, not(feature = "tls")))]
    if directives.keys().any(|name| name.starts_with("tls-")) {
        return exec_tls();
    }
    let mut deferred = Vec::new();
    for (name, mut words) in directives {
        if matches!(name.as_str(), "listen" | "wal-dir") {
            launch.set_endpoint(&name, OsStr::new(std::str::from_utf8(&words[0])?))?;
        } else if name == "requirepass" {
            launch.auth.password = words.pop();
        } else if name == "aclfile" {
            launch.auth.file = Some(PathBuf::from(String::from_utf8(words.remove(0))?));
        } else if name.starts_with("search-")
            || matches!(
                name.as_str(),
                "tracking-table-max-keys" | "vset-force-single-threaded-execution"
            )
            // Check ordinary snapshot names before opening the store. A name
            // like --timeout must stay literal when replayed through CONFIG SET.
            || (name == "dbfilename" && words[0].starts_with(b"--"))
        {
            deferred.push(name.into_bytes());
            deferred.extend(words);
        } else {
            if words.iter().any(|v| v.starts_with(b"--"))
                || matches!(name.as_str(), "sentinel" | "config")
            {
                return Err("invalid file option".into());
            }
            options.push(format!("--{name}").into());
            for word in words {
                options.push(String::from_utf8(word)?.into());
            }
        }
    }
    SOURCE
        .set(Source { path, deferred })
        .map_err(|_| "config already loaded")?;
    Ok(launch)
}

// Only native TLS packages have a companion. Forward the original argv,
// never expanded configuration (which can contain credentials).
#[cfg(all(nazo_tls_entry, not(feature = "tls")))]
fn exec_tls() -> Result<Launch, Box<dyn std::error::Error>> {
    use std::{env, os::unix::process::CommandExt, process::Command};

    let image = env::current_exe()?.with_file_name("nazo-state-server-tls");
    Err(Command::new(image)
        .arg("--require-tls")
        .args(env::args_os().skip(1))
        .exec()
        .into())
}

pub(super) fn initialize(db: &impl Engine, waiters: &Waiters) -> io::Result<()> {
    let Some(source) = SOURCE.get().filter(|s| !s.deferred.is_empty()) else {
        return Ok(());
    };
    let mut args = vec![b"CONFIG".as_slice(), b"SET"];
    args.extend(source.deferred.iter().map(Vec::as_slice));
    let mut out = Vec::new();
    waiters.config.command(
        db,
        waiters,
        Args::Borrowed(&args),
        RespVersion::Resp2,
        &mut out,
    )?;
    if out != resp::OK {
        return Err(io::Error::other(String::from_utf8_lossy(&out).into_owned()));
    }
    Ok(())
}

pub(super) fn rewrite(db: &impl Engine, waiters: &Waiters, out: &mut Vec<u8>) {
    let Some(source) = SOURCE.get() else {
        resp::error(out, "-ERR The server is running without a config file");
        return;
    };
    match save(source, db, waiters) {
        Ok(()) => out.extend_from_slice(resp::OK),
        Err(error) => resp::error(out, &format!("-ERR Rewriting config file: {error}")),
    }
}

fn save(source: &Source, db: &impl Engine, waiters: &Waiters) -> io::Result<()> {
    let values = waiters.config.values.lock().unwrap();
    let rows = waiters.config.rows(db, waiters, &values);
    let mut output = Vec::new();
    // Keep comments and startup-only directives. Replace mutable directives as
    // one snapshot, dropping previous duplicates and historical aliases.
    for line in fs::read(&source.path)?.split_inclusive(|b| *b == b'\n') {
        let words = fields(line)?;
        if let Some(name) = words.first()
            && (matches!(name.as_slice(), b"user" | b"replicaof")
                || rows
                    .iter()
                    .any(|(key, _)| *key == name.as_slice() && rewritten(key)))
        {
            continue;
        }
        output.extend_from_slice(line);
        if !line.ends_with(b"\n") {
            output.push(b'\n');
        }
    }
    for (key, value) in rows {
        if !rewritten(key)
            || canonical(key) != key
            || (matches!(key, b"requirepass" | b"aclfile") && value.is_empty())
        {
            continue;
        }
        if key == b"aclfile" && std::str::from_utf8(&value).is_err() {
            return Err(io::Error::other("cannot represent ACL path in config file"));
        }
        output.extend_from_slice(key);
        output.push(b' ');
        if key != b"requirepass"
            && !value.is_empty()
            && value
                .iter()
                .all(|b| b.is_ascii_graphic() && !matches!(*b, b'"' | b'\'' | b'\\'))
        {
            output.extend_from_slice(&value);
        } else {
            crate::client::monitor::quoted(&mut output, &value);
        }
        output.push(b'\n');
    }
    #[cfg(feature = "replication")]
    if !waiters.cluster_mode()
        && let Some(addr) = waiters.follower.role_view().upstream()
    {
        output.extend_from_slice(format!("replicaof {} {}\n", addr.ip(), addr.port()).as_bytes());
    }
    if !crate::acl::OPTIONS.get().is_some_and(|o| o.file.is_some()) {
        waiters
            .acl
            .write_users(&mut output, Some(&values.password))?;
    }
    crate::persistence::atomic_write(&source.path, &output)
}

fn rewritten(name: &[u8]) -> bool {
    !matches!(
        name,
        b"databases"
            | b"cluster-enabled"
            | b"appendonly"
            | b"appendfsync"
            | b"ack-after-write"
            | b"enable-module-command"
            | b"backupdirname"
            | b"search-workers"
    )
}

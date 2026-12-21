//! File options precede explicit CLI overrides. Only CONFIG REWRITE writes to disk.
use super::*;
use std::{collections::BTreeMap, ffi::OsString, fs, path::PathBuf};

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

pub(crate) fn load(
    options: &mut Vec<OsString>,
) -> Result<crate::acl::Options, Box<dyn std::error::Error>> {
    let mut auth = crate::acl::Options::default();
    let mut flags = BTreeSet::new();
    let mut path = None;
    let mut i = 0;
    while i < options.len() {
        match options[i].to_str() {
            // Consume credentials here so an option-like password cannot
            // become a flag in any subsequent startup parser.
            Some(flag @ ("--config" | "--requirepass" | "--aclfile")) => {
                if !flags.insert(flag.as_bytes()[2..].to_vec()) {
                    return Err(format!("duplicate {flag}").into());
                }
                let value = options
                    .get(i + 1)
                    .ok_or_else(|| format!("missing value for {flag}"))?;
                match flag {
                    "--config" => path = Some(fs::canonicalize(value)?),
                    "--requirepass" => {
                        auth.override_password = true;
                        auth.password = Some(value.as_encoded_bytes().to_vec());
                    }
                    _ => auth.file = Some(PathBuf::from(value)),
                }
                options.drain(i..i + 2);
            }
            Some(flag) if flag.starts_with("--") => {
                flags.insert(canonical(&flag.as_bytes()[2..]).to_vec());
                i += match flag {
                    "--sentinel" => 1,
                    "--replicaof" => 3,
                    _ => 2,
                };
            }
            _ => i += 1,
        }
    }
    #[cfg(all(nazo_tls_entry, not(feature = "tls")))]
    if flags.iter().any(|name| name.starts_with(b"tls-")) {
        return exec_tls();
    }
    let Some(path) = path else { return Ok(auth) };
    let mut directives = BTreeMap::new();
    for line in fs::read(&path)?.split(|b| *b == b'\n') {
        let mut words = fields(line)?;
        if words.is_empty() {
            continue;
        }
        let name = String::from_utf8(canonical(&words.remove(0)).to_vec())?;
        if name == "user" {
            auth.users.extend_from_slice(line);
            auth.users.push(b'\n');
            continue;
        }
        let arity = if name == "replicaof" { 2 } else { 1 };
        if words.len() != arity {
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
        if name == "requirepass" {
            auth.password = words.pop();
        } else if name == "aclfile" {
            auth.file = Some(PathBuf::from(String::from_utf8(words.remove(0))?));
        } else if name.starts_with("search-")
            || matches!(
                name.as_str(),
                "tracking-table-max-keys" | "vset-force-single-threaded-execution" | "dbfilename"
            )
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
    Ok(auth)
}

// Only native TLS packages have a companion. Forward the original argv,
// never expanded configuration (which can contain credentials).
#[cfg(all(nazo_tls_entry, not(feature = "tls")))]
fn exec_tls() -> Result<crate::acl::Options, Box<dyn std::error::Error>> {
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

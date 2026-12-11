//! Script capabilities are parsed once and applied at both entry and each
//! Redis call. Legacy EVAL retains its documented per-command write admission.
#[derive(Clone, Copy, Default)]
pub(super) struct Flags(u8);
impl Flags {
    const NO_WRITES: u8 = 1;
    const ALLOW_OOM: u8 = 2;
    const ALLOW_STALE: u8 = 4;
    const NO_CLUSTER: u8 = 8;
    const CROSS_SLOT: u8 = 16;
    const LEGACY: u8 = 32;
    fn insert(&mut self, name: &[u8]) -> Result<(), String> {
        self.0 |= match name {
            b"no-writes" => Self::NO_WRITES,
            b"allow-oom" => Self::ALLOW_OOM,
            b"allow-stale" => Self::ALLOW_STALE,
            b"no-cluster" => Self::NO_CLUSTER,
            b"allow-cross-slot-keys" => Self::CROSS_SLOT,
            _ => {
                return Err(format!(
                    "Unexpected flag in script shebang: {}",
                    String::from_utf8_lossy(name)
                ));
            }
        };
        Ok(())
    }
    pub fn function(names: &[String]) -> Option<Self> {
        let mut flags = Self::default();
        for name in names {
            flags.insert(name.as_bytes()).ok()?;
        }
        Some(flags)
    }
    pub fn header(source: &[u8]) -> Result<(&[u8], Self), String> {
        if !source.starts_with(b"#!") {
            return Ok((source, Self(Self::LEGACY)));
        }
        let end = source
            .iter()
            .position(|&byte| byte == b'\n')
            .ok_or("Invalid script shebang")?;
        let mut words = source[..end]
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty());
        let engine = words.next().unwrap_or_default();
        if engine != b"#!lua" {
            return Err(format!(
                "Unexpected engine in script shebang: {}",
                String::from_utf8_lossy(engine)
            ));
        }
        let mut flags = Self::default();
        for word in words {
            let list = word.strip_prefix(b"flags=").ok_or_else(|| {
                format!(
                    "Unknown lua shebang option: {}",
                    String::from_utf8_lossy(word)
                )
            })?;
            if !list.is_empty() {
                for name in list.split(|&byte| byte == b',') {
                    flags.insert(name)?;
                }
            }
        }
        // Keep the newline so script errors continue to use source line numbers.
        Ok((&source[end..], flags))
    }
    pub fn readonly(self) -> bool {
        self.0 & Self::NO_WRITES != 0
    }
    pub fn legacy(self) -> bool {
        self.0 & Self::LEGACY != 0
    }
    pub fn allow_oom(self) -> bool {
        self.0 & (Self::ALLOW_OOM | Self::NO_WRITES) != 0
    }
    #[cfg(feature = "cluster")]
    pub fn cross_slot(self) -> bool {
        self.0 & (Self::CROSS_SLOT | Self::LEGACY) != 0
    }
    #[cfg(feature = "cluster")]
    pub fn route(
        self,
        args: crate::resp::Args<'_>,
        context: Option<super::Context<'_, '_>>,
        admission: super::Admission,
        script_slot: &std::cell::Cell<Option<u16>>,
        db: &impl crate::engine::Engine,
        out: &mut Vec<u8>,
    ) -> std::io::Result<bool> {
        let Some(cluster) = context.and_then(|context| context.waiters.cluster.as_ref()) else {
            return Ok(true);
        };
        let keys = crate::commands::key_arguments(args, 0).unwrap_or_default();
        if let Some((first, _)) = keys.first() {
            let slot = crate::hash_slot::slot(first);
            if keys
                .iter()
                .any(|(key, _)| crate::hash_slot::slot(key) != slot)
            {
                crate::resp::error(
                    out,
                    &format!(
                        "-ERR Command '{}' in script attempted to access keys that don't hash to the same slot",
                        String::from_utf8_lossy(args.at(0)).to_ascii_lowercase()
                    ),
                );
                return Ok(false);
            }
            if !self.cross_slot() {
                if script_slot.get().is_some_and(|previous| previous != slot) {
                    crate::resp::error(
                        out,
                        "-ERR Script attempted to access keys that do not hash to the same slot",
                    );
                    return Ok(false);
                }
                script_slot.set(Some(slot));
            }
        }
        match cluster.route_scoped(
            args,
            admission.asking,
            admission.cluster_readonly,
            crate::cluster::RouteKeys::command(args),
            out,
        ) {
            crate::cluster::Route::Local => {}
            crate::cluster::Route::Migration(migration) => {
                let at = std::time::Instant::now();
                migration.resolve(
                    |key| db.routing_entry(key, at, |entry| entry.is_some()),
                    out,
                )?;
            }
        }
        if out.starts_with(b"-MOVED ") || out.starts_with(b"-ASK ") {
            out.clear();
            crate::resp::error(
                out,
                "-ERR Script attempted to access a non local key in a cluster node",
            );
        }
        Ok(out.is_empty())
    }
    pub fn admit(
        self,
        readonly_command: bool,
        cluster: bool,
        #[cfg(feature = "replication")] replica: bool,
        #[cfg(feature = "replication")] stale: bool,
        oom: bool,
    ) -> Result<(), &'static str> {
        #[cfg(feature = "replication")]
        if !self.legacy() && !self.readonly() && replica {
            return Err("-READONLY You can't write against a read only replica.");
        }
        if !self.legacy() && !self.allow_oom() && oom {
            return Err("-OOM command not allowed when used memory > 'maxmemory'.");
        }
        #[cfg(feature = "replication")]
        if stale && self.0 & Self::ALLOW_STALE == 0 {
            return Err(crate::replication::follower::STALE_ERROR);
        }
        if cluster && self.0 & Self::NO_CLUSTER != 0 {
            return Err("-ERR Can not run script on cluster, 'no-cluster' flag is set.");
        }
        if readonly_command && !self.legacy() && !self.readonly() {
            return Err("-ERR Can not execute a script with write flag using *_ro command.");
        }
        Ok(())
    }
}

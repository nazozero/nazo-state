//! Users, selectors and authentication shared by TCP and embedded sessions.
mod rules;
use crate::{
    commands,
    resp::{self, Args},
    resp_codec::RespVersion,
};
use rules::{Selector, Settings};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, RwLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};
#[derive(Default)]
pub(crate) struct Options {
    pub users: Vec<u8>,
    pub override_password: bool,
    pub password: Option<Vec<u8>>,
    pub file: Option<PathBuf>,
}
pub(crate) static OPTIONS: OnceLock<Options> = OnceLock::new();
pub(crate) struct User {
    name: Vec<u8>,
    settings: RwLock<Settings>,
    unrestricted: AtomicBool,
    deleted: AtomicBool,
}
impl User {
    fn new(name: Vec<u8>, settings: Settings) -> Self {
        Self {
            unrestricted: AtomicBool::new(settings.unrestricted()),
            name,
            settings: RwLock::new(settings),
            deleted: AtomicBool::new(false),
        }
    }
    fn replace(&self, settings: Settings) {
        self.unrestricted.store(false, Ordering::Release);
        let unrestricted = settings.unrestricted();
        *self.settings.write().unwrap() = settings;
        self.unrestricted.store(unrestricted, Ordering::Release);
    }
    fn check(&self, args: Args<'_>) -> Result<(), Denied> {
        if self.deleted.load(Ordering::Acquire) {
            return Err(Denied::Authentication);
        }
        if self.unrestricted.load(Ordering::Acquire) {
            return Ok(());
        }
        self.settings.read().unwrap().check(args)
    }
}
pub(crate) struct Acl {
    users: RwLock<BTreeMap<Vec<u8>, Arc<User>>>,
    log: Mutex<VecDeque<Log>>,
    modes: OnceLock<crate::modes::Modes>,
}
impl Default for Acl {
    fn default() -> Self {
        let user = Arc::new(User::new(b"default".to_vec(), Settings::default_user()));
        Self {
            users: RwLock::new(BTreeMap::from([(user.name.clone(), user)])),
            log: Mutex::default(),
            modes: OnceLock::new(),
        }
    }
}
#[derive(Clone, Default)]
pub(crate) struct Auth {
    user: Option<Arc<User>>,
    authenticated: bool,
    internal: bool,
    client_id: i64,
    client: Weak<crate::client::Record>,
}
pub(crate) enum Denied {
    Authentication,
    Command(Vec<u8>),
    Key(Vec<u8>),
    Channel(Vec<u8>),
}
impl Denied {
    fn reason(&self) -> &'static str {
        match self {
            Self::Authentication => "auth",
            Self::Command(_) => "command",
            Self::Key(_) => "key",
            Self::Channel(_) => "channel",
        }
    }
    fn object(&self) -> &[u8] {
        match self {
            Self::Authentication => b"AUTH",
            Self::Command(v) | Self::Key(v) | Self::Channel(v) => v,
        }
    }
    fn reply(&self, user: &[u8], out: &mut Vec<u8>) {
        if matches!(self, Self::Authentication) {
            resp::error(out, "-NOAUTH Authentication required.");
            return;
        }
        let user = String::from_utf8_lossy(user);
        let message = match self {
            Self::Command(command) => format!(
                "-NOPERM User {user} has no permissions to run the '{}' command",
                String::from_utf8_lossy(command)
            ),
            Self::Key(_) => "-NOPERM No permissions to access a key".into(),
            Self::Channel(_) => "-NOPERM No permissions to access a channel".into(),
            Self::Authentication => unreachable!(),
        };
        resp::error(out, &message);
    }
    fn dryrun(&self, user: &[u8]) -> String {
        format!(
            "User {} has no permissions to {} the '{}' {}",
            String::from_utf8_lossy(user),
            if matches!(self, Self::Command(_)) {
                "run"
            } else {
                "access"
            },
            String::from_utf8_lossy(self.object()),
            self.reason()
        )
    }
}
struct Log {
    count: u64,
    reason: String,
    object: Vec<u8>,
    username: Vec<u8>,
    at: Instant,
    wall: u128,
    updated: u128,
    id: u64,
    client_info: String,
}
fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
fn hex(bytes: &[u8]) -> Vec<u8> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| [DIGITS[(b >> 4) as usize], DIGITS[(b & 15) as usize]])
        .collect()
}
fn unhex(bytes: &[u8]) -> Option<[u8; 32]> {
    if bytes.len() != 64
        || bytes
            .iter()
            .any(|b| !b.is_ascii_digit() && !(b'a'..=b'f').contains(b))
    {
        return None;
    }
    let mut result = [0; 32];
    for (output, pair) in result.iter_mut().zip(bytes.as_chunks::<2>().0) {
        let digit = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
        *output = digit(pair[0]) * 16 + digit(pair[1]);
    }
    Some(result)
}
use crate::resp::array;
fn map(out: &mut Vec<u8>, n: usize, version: RespVersion) {
    out.extend_from_slice(resp::numeric_line(
        &mut [0; 24],
        if version == RespVersion::Resp3 {
            b'%'
        } else {
            b'*'
        },
        if version == RespVersion::Resp3 {
            n
        } else {
            n * 2
        } as i64,
    ));
}
fn bulk(out: &mut Vec<u8>, bytes: &[u8]) {
    resp::bulk(out, Some(bytes));
}
fn selector(out: &mut Vec<u8>, rules: &Selector, version: RespVersion) {
    map(out, 3, version);
    selector_fields(out, rules);
}
fn selector_fields(out: &mut Vec<u8>, rules: &Selector) {
    bulk(out, b"commands");
    bulk(out, &rules.command_text());
    bulk(out, b"keys");
    bulk(out, &rules.keys_text());
    bulk(out, b"channels");
    bulk(out, &rules.channels_text());
}
fn flags(settings: &Settings) -> Vec<&'static [u8]> {
    let mut flags = vec![if settings.enabled {
        b"on".as_slice()
    } else {
        b"off"
    }];
    if settings.nopass {
        flags.push(b"nopass");
    }
    flags.push(if settings.sanitize {
        b"sanitize-payload"
    } else {
        b"skip-sanitize-payload"
    });
    flags
}
fn selector_text(rules: &Selector) -> Vec<u8> {
    let channels = rules.channels_text();
    let mut pieces = vec![rules.keys_text()];
    if channels != b"&*" {
        pieces.push(b"resetchannels".to_vec());
    }
    pieces.push(channels);
    pieces.push(rules.command_text());
    pieces
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(&b' ')
}
fn user_text(user: &User) -> Vec<u8> {
    let settings = user.settings.read().unwrap();
    settings_text(&user.name, &settings)
}
fn settings_text(name: &[u8], settings: &Settings) -> Vec<u8> {
    let mut pieces = vec![b"user".to_vec(), name.to_vec()];
    pieces.extend(flags(settings).into_iter().map(<[u8]>::to_vec));
    pieces.extend(settings.passwords.iter().map(|hash| {
        let mut text = vec![b'#'];
        text.extend(hex(hash));
        text
    }));
    pieces.push(selector_text(&settings.root));
    for rules in &settings.selectors {
        let mut text = vec![b'('];
        text.extend(selector_text(rules));
        text.push(b')');
        pieces.push(text);
    }
    pieces
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(&b' ')
}

impl Auth {
    pub(crate) fn new(client: &Arc<crate::client::Record>) -> Self {
        Self {
            client_id: client.id,
            client: Arc::downgrade(client),
            ..Self::default()
        }
    }
    fn client_info(&self) -> String {
        self.client.upgrade().map_or_else(
            || format!("id={}", self.client_id),
            |record| record.description(),
        )
    }
    pub(crate) fn set_client_id(&mut self, id: i64) {
        self.client_id = id;
    }
    pub(crate) fn initialize(&mut self, acl: &Acl) {
        if self.user.is_some() || self.internal {
            return;
        }
        let user = acl
            .users
            .read()
            .unwrap()
            .get(b"default".as_slice())
            .unwrap()
            .clone();
        let settings = user.settings.read().unwrap();
        self.authenticated = settings.enabled && settings.nopass;
        drop(settings);
        self.user = Some(user);
    }
    pub(crate) fn reset(&mut self, acl: &Acl) {
        self.user = None;
        self.authenticated = false;
        self.internal = false;
        self.initialize(acl);
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn authenticate_internal(&mut self) {
        self.user = None;
        self.authenticated = true;
        self.internal = true;
    }
    pub(crate) fn authenticate(&mut self, acl: &Acl, username: &[u8], password: &[u8]) -> bool {
        let user = acl.users.read().unwrap().get(username).cloned();
        let hash = digest(password);
        let accepted = user.as_ref().is_some_and(|user| {
            let settings = user.settings.read().unwrap();
            settings.enabled
                && (settings.nopass
                    || settings.passwords.iter().any(|candidate| {
                        candidate
                            .iter()
                            .zip(hash)
                            .fold(0_u8, |difference, (a, b)| difference | (a ^ b))
                            == 0
                    }))
        });
        if accepted {
            self.user = user;
            self.authenticated = true;
            self.internal = false;
        } else {
            acl.record(username, &Denied::Authentication, self.client_info());
        }
        accepted
    }
    pub(crate) fn authorize(&mut self, acl: &Acl, args: Args<'_>, out: &mut Vec<u8>) -> bool {
        self.initialize(acl);
        if self.unrestricted() {
            return true;
        }
        let Some((_, metadata)) = commands::metadata::resolve(args) else {
            return true;
        };
        let arity = metadata.arity;
        if args.len() < arity.unsigned_abs() as usize || arity > 0 && args.len() != arity as usize {
            return true;
        }
        if metadata.no_auth {
            return true;
        }
        let user = self.user.as_ref().unwrap();
        let allowed = if self.authenticated {
            user.check(args)
        } else {
            Err(Denied::Authentication)
        };
        if let Err(error) = allowed {
            acl.record(&user.name, &error, self.client_info());
            error.reply(&user.name, out);
            return false;
        }
        true
    }
    pub(crate) fn name(&self) -> &[u8] {
        if self.internal {
            return b"(superuser)";
        }
        self.user
            .as_ref()
            .map_or(b"default", |user| user.name.as_slice())
    }
    pub(crate) fn authenticated(&self) -> bool {
        self.authenticated
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn internal(&self) -> bool {
        self.internal
    }
    pub(crate) fn unrestricted(&self) -> bool {
        self.internal
            || self.authenticated
                && self.user.as_ref().is_some_and(|user| {
                    user.unrestricted.load(Ordering::Acquire)
                        && !user.deleted.load(Ordering::Acquire)
                })
    }
    pub(crate) fn enter(&self) -> Option<Current> {
        if self.unrestricted() {
            // AUTH/HELLO may switch user between EXEC children. An unrestricted
            // child must not inherit the previous user's enclosing TLS scope.
            return CURRENT
                .with(|slot| slot.borrow().is_some())
                .then(|| Current(CURRENT.with(|slot| slot.replace(None))));
        }
        Some(Current(
            CURRENT.with(|slot| slot.replace(self.user.clone())),
        ))
    }
}
thread_local! { static CURRENT: RefCell<Option<Arc<User>>> = const { RefCell::new(None) }; }
pub(crate) struct Current(Option<Arc<User>>);
impl Drop for Current {
    fn drop(&mut self) {
        CURRENT.with(|slot| {
            slot.replace(self.0.take());
        });
    }
}

pub(crate) fn unrestricted_keys(args: Args<'_>, access: u8) -> bool {
    CURRENT.with(|current| {
        current.borrow().as_ref().is_none_or(|user| {
            user.settings
                .read()
                .unwrap()
                .unrestricted_keys(args, access)
        })
    })
}
#[cfg(feature = "timeseries")]
pub(crate) fn current_key_allowed(args: Args<'_>, key: &[u8], access: u8) -> bool {
    CURRENT.with(|current| {
        current.borrow().as_ref().is_none_or(|user| {
            !user.deleted.load(Ordering::Acquire)
                && user.settings.read().unwrap().key_allowed(args, key, access)
        })
    })
}
/// Search operates on an index's complete prefix domain. A matching literal
/// key grant is insufficient: the grant must also admit every suffix.
#[cfg(feature = "search")]
pub(crate) fn current_prefixes_allowed(prefixes: &[Vec<u8>], access: u8) -> bool {
    CURRENT.with(|current| {
        current.borrow().as_ref().is_none_or(|user| {
            if user.deleted.load(Ordering::Acquire) {
                return false;
            }
            let settings = user.settings.read().unwrap();
            prefixes.iter().all(|prefix| {
                std::iter::once(&settings.root)
                    .chain(&settings.selectors)
                    .any(|selector| {
                        selector.keys.iter().any(|(granted, pattern)| {
                            granted & access == access
                                && pattern.last() == Some(&b'*')
                                && pattern[..pattern.len() - 1]
                                    .iter()
                                    .rev()
                                    .take_while(|&&byte| byte == b'\\')
                                    .count()
                                    % 2
                                    == 0
                                && commands::scan::binary_matches(pattern, prefix)
                        })
                    })
            })
        })
    })
}
pub(crate) fn current_allowed(args: Args<'_>) -> bool {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .is_none_or(|user| user.check(args).is_ok())
    })
}
pub(crate) fn current_multi(args: Args<'_>, out: &mut Vec<u8>) -> bool {
    CURRENT.with(|current| {
        if let Some(user) = current.borrow().as_ref() && let Err(error) = user.check(args) {
            let reason = match error {
                Denied::Command(_) => "no permission to execute the command or subcommand",
                Denied::Key(_) => "no permission to touch the specified keys",
                Denied::Channel(_) => "no permission to access one of the channels used as arguments",
                Denied::Authentication => "no permission",
            };
            resp::error(out, &format!("-NOPERM ACLs rules changed between the moment the transaction was accumulated and the EXEC call. This command is no longer allowed for the following reason: {reason}"));
            false
        } else { true }
    })
}

impl Acl {
    pub(crate) fn bind_modes(&self, modes: &crate::modes::Modes) {
        let _ = self.modes.set(modes.clone());
    }
    fn mark_restricted(&self) {
        if let Some(modes) = self.modes.get() {
            modes.set(crate::modes::ACL_RESTRICTED, Ordering::Release);
        }
    }
    pub(crate) fn set_password(&self, password: &[u8]) {
        self.mark_restricted();
        let user = self.users.read().unwrap()[b"default".as_slice()].clone();
        let mut settings = user.settings.read().unwrap().clone();
        settings.passwords.clear();
        settings.nopass = password.is_empty();
        if !password.is_empty() {
            settings.passwords.insert(digest(password));
        }
        user.replace(settings);
    }
    pub(crate) fn default_nopass(&self) -> bool {
        self.users.read().unwrap()[b"default".as_slice()]
            .settings
            .read()
            .unwrap()
            .nopass
    }
    pub(crate) fn configure(&self) -> io::Result<()> {
        if let Some(options) = OPTIONS.get() {
            if let Some(path) = &options.file {
                self.load(path)?;
            } else {
                let inline_default =
                    !options.users.is_empty() && self.load_users(&options.users)?;
                if let Some(password) = &options.password
                    && (options.override_password || !inline_default)
                {
                    self.set_password(password);
                }
            }
        }
        Ok(())
    }
    fn record(&self, username: &[u8], denied: &Denied, client_info: String) {
        let mut records = self.log.lock().unwrap();
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        if let Some(last) = records.front_mut()
            && last.username == username
            && last.reason == denied.reason()
            && last.object == denied.object()
        {
            last.count += 1;
            last.at = Instant::now();
            last.updated = wall;
            return;
        }
        let id = records.front().map_or(0, |row| row.id + 1);
        records.push_front(Log {
            count: 1,
            reason: denied.reason().into(),
            object: denied.object().to_vec(),
            username: username.to_vec(),
            at: Instant::now(),
            wall,
            updated: wall,
            id,
            client_info,
        });
        records.truncate(128);
    }
    fn load(&self, path: &std::path::Path) -> io::Result<()> {
        self.load_users(&std::fs::read(path)?).map(|_| ())
    }
    fn load_users(&self, text: &[u8]) -> io::Result<bool> {
        self.mark_restricted();
        let mut loaded = BTreeMap::new();
        for raw in text.split(|b| *b == b'\n') {
            let raw = raw.trim_ascii();
            if raw.is_empty() || raw.starts_with(b"#") {
                continue;
            }
            let (name, settings) = Self::parse_user(raw)?;
            loaded.insert(name, settings);
        }
        let inline_default = loaded.contains_key(b"default".as_slice());
        loaded
            .entry(b"default".to_vec())
            .or_insert_with(Settings::default_user);
        let mut users = self.users.write().unwrap();
        users.retain(|name, user| {
            let keep = loaded.contains_key(name);
            if !keep {
                user.deleted.store(true, Ordering::Release);
            }
            keep
        });
        for (name, settings) in loaded {
            if let Some(user) = users.get(&name) {
                user.replace(settings);
            } else {
                users.insert(name.clone(), Arc::new(User::new(name, settings)));
            }
        }
        Ok(inline_default)
    }
    fn parse_user(raw: &[u8]) -> io::Result<(Vec<u8>, Settings)> {
        let mut line = raw.to_vec();
        line.extend_from_slice(b"\r\n");
        let mut decoder = resp::Decoder::default();
        if !matches!(decoder.parse(&line), Ok(Some(resp::Frame::Inline(_)))) {
            return Err(io::Error::other("invalid ACL file line"));
        }
        let args = decoder.inline_command();
        if args.len() < 2 || !args.at(0).eq_ignore_ascii_case(b"user") {
            return Err(io::Error::other("invalid ACL file user"));
        }
        let mut settings = Settings::default();
        settings
            .apply(&args.tail(2).collect::<Vec<_>>())
            .map_err(|(rule, reason)| {
                io::Error::other(format!(
                    "ACL modifier {}: {reason}",
                    String::from_utf8_lossy(&rule)
                ))
            })?;
        Ok((args.at(1).to_vec(), settings))
    }
    pub(crate) fn config_users(&self, output: &mut Vec<u8>, password: &[u8]) -> io::Result<()> {
        let users = self.users.read().unwrap();
        for user in users.values() {
            let settings = user.settings.read().unwrap();
            if user.name == b"default" {
                let mut expected = Settings::default_user();
                if !password.is_empty() {
                    expected.nopass = false;
                    expected.passwords.insert(digest(password));
                }
                if expected == *settings {
                    continue;
                }
            }
            let line = settings_text(&user.name, &settings);
            // Reject any ambiguous ACL serialization before publishing it.
            if line.contains(&b'\n')
                || !Self::parse_user(&line)
                    .is_ok_and(|(name, restored)| name == user.name && restored == *settings)
            {
                return Err(io::Error::other("cannot represent ACL in config file"));
            }
            output.extend_from_slice(&line);
            output.push(b'\n');
        }
        Ok(())
    }
    fn save(&self, path: &std::path::Path) -> io::Result<()> {
        let mut temp = path.to_path_buf();
        temp.set_extension("tmp");
        let mut output = std::fs::File::create(&temp)?;
        for user in self.users.read().unwrap().values() {
            output.write_all(&user_text(user))?;
            output.write_all(b"\n")?;
        }
        output.sync_all()?;
        drop(output);
        std::fs::rename(&temp, path)?;
        #[cfg(unix)]
        std::fs::File::open(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new(".")),
        )?
        .sync_all()?;
        Ok(())
    }
    pub(crate) fn command(
        &self,
        auth: &Auth,
        args: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> bool {
        if !args.at(0).eq_ignore_ascii_case(b"ACL") {
            return false;
        }
        if args.len() < 2 {
            resp::wrong_arity(out, b"acl");
            return true;
        }
        let sub = args.at(1).to_ascii_lowercase();
        let arity: i64 = match sub.as_slice() {
            b"cat" | b"genpass" | b"log" => -2,
            b"deluser" | b"setuser" => -3,
            b"dryrun" => -4,
            b"getuser" => 3,
            b"help" | b"list" | b"load" | b"save" | b"users" | b"whoami" => 2,
            _ => {
                resp::unknown_command(out, args);
                return true;
            }
        };
        if args.len() < arity.unsigned_abs() as usize || arity > 0 && args.len() != arity as usize {
            let mut name = b"acl|".to_vec();
            name.extend(&sub);
            resp::wrong_arity(out, &name);
            return true;
        }
        match sub.as_slice() {
            b"whoami" => bulk(out, auth.name()),
            b"users" | b"list" => {
                let users = self.users.read().unwrap();
                array(out, users.len());
                for user in users.values() {
                    bulk(
                        out,
                        &if sub == b"users" {
                            user.name.clone()
                        } else {
                            user_text(user)
                        },
                    );
                }
            }
            b"setuser" => {
                let name = args.at(2);
                if name.iter().any(|b| b.is_ascii_whitespace() || *b == 0) {
                    resp::error(
                        out,
                        "-ERR Usernames can't contain spaces or null characters",
                    );
                    return true;
                }
                let mut users = self.users.write().unwrap();
                let mut settings = users.get(name).map_or_else(Settings::default, |user| {
                    user.settings.read().unwrap().clone()
                });
                match settings.apply(&args.tail(3).collect::<Vec<_>>()) {
                    Err((rule, reason)) => resp::error(
                        out,
                        &format!(
                            "-ERR Error in ACL SETUSER modifier '{}': {reason}",
                            String::from_utf8_lossy(&rule)
                        ),
                    ),
                    Ok(()) => {
                        self.mark_restricted();
                        if let Some(user) = users.get(name) {
                            user.replace(settings);
                        } else {
                            users.insert(
                                name.to_vec(),
                                Arc::new(User::new(name.to_vec(), settings)),
                            );
                        }
                        out.extend_from_slice(resp::OK);
                    }
                }
            }
            b"getuser" => {
                let users = self.users.read().unwrap();
                if let Some(user) = users.get(args.at(2)) {
                    let settings = user.settings.read().unwrap();
                    map(out, 6, version);
                    bulk(out, b"flags");
                    let flags = flags(&settings);
                    out.extend_from_slice(resp::numeric_line(
                        &mut [0; 24],
                        if version == RespVersion::Resp3 {
                            b'~'
                        } else {
                            b'*'
                        },
                        flags.len() as i64,
                    ));
                    for flag in flags {
                        bulk(out, flag);
                    }
                    bulk(out, b"passwords");
                    array(out, settings.passwords.len());
                    for hash in &settings.passwords {
                        bulk(out, &hex(hash));
                    }
                    selector_fields(out, &settings.root);
                    bulk(out, b"selectors");
                    array(out, settings.selectors.len());
                    for rules in &settings.selectors {
                        selector(out, rules, version);
                    }
                } else {
                    out.extend_from_slice(resp::nil(version));
                }
            }
            b"deluser" => {
                if args.tail(2).any(|name| name == b"default") {
                    resp::error(out, "-ERR The 'default' user cannot be removed");
                    return true;
                }
                let mut users = self.users.write().unwrap();
                let mut count = 0;
                for name in args.tail(2) {
                    if let Some(user) = users.remove(name) {
                        self.mark_restricted();
                        user.deleted.store(true, Ordering::Release);
                        count += 1;
                    }
                }
                resp::int(out, count);
            }
            b"cat" => {
                if args.len() > 3 {
                    resp::error(out, "-ERR syntax error");
                    return true;
                }
                let categories: BTreeSet<_> = commands::metadata::names()
                    .iter()
                    .flat_map(|row| row.details().categories().iter().copied())
                    .collect();
                if args.len() == 2 {
                    array(out, categories.len());
                    for name in categories {
                        bulk(out, &name.as_bytes()[1..]);
                    }
                } else {
                    let mut category = vec![b'@'];
                    category.extend_from_slice(args.at(2));
                    if !categories.iter().any(|name| name.as_bytes() == category) {
                        resp::error(
                            out,
                            &format!(
                                "-ERR Unknown category '{}'",
                                String::from_utf8_lossy(args.at(2))
                            ),
                        );
                        return true;
                    }
                    let names: Vec<_> = commands::metadata::names()
                        .iter()
                        .filter(|row| {
                            row.details()
                                .categories()
                                .iter()
                                .any(|tag| tag.as_bytes() == category)
                        })
                        .map(|row| row.lookup)
                        .collect();
                    array(out, names.len());
                    for name in names {
                        bulk(out, name.as_bytes());
                    }
                }
            }
            b"dryrun" => {
                let users = self.users.read().unwrap();
                if let Some(user) = users.get(args.at(2)) {
                    let words = args.tail(3).collect::<Vec<_>>();
                    let mut data = Vec::new();
                    let mut spans = Vec::new();
                    for word in words {
                        let start = data.len();
                        data.extend_from_slice(word);
                        spans.push((start, data.len()));
                    }
                    let command = Args::from_spans(&data, &spans);
                    if commands::acl_metadata(command).is_none() {
                        resp::error(
                            out,
                            &format!(
                                "-ERR Command '{}' not found",
                                String::from_utf8_lossy(command.at(0))
                            ),
                        );
                    } else if let Err(error) = user.check(command) {
                        bulk(out, error.dryrun(&user.name).as_bytes());
                    } else {
                        out.extend_from_slice(resp::OK);
                    }
                } else {
                    resp::error(
                        out,
                        &format!(
                            "-ERR User '{}' not found",
                            String::from_utf8_lossy(args.at(2))
                        ),
                    );
                }
            }
            b"genpass" => {
                let bits = if args.len() == 2 {
                    Some(256)
                } else if args.len() == 3 {
                    std::str::from_utf8(args.at(2))
                        .ok()
                        .and_then(|s| s.parse::<usize>().ok())
                        .filter(|n| (1..=4096).contains(n))
                } else {
                    None
                };
                if let Some(bits) = bits {
                    let mut bytes = vec![0; bits.div_ceil(8)];
                    if getrandom::fill(&mut bytes).is_ok() {
                        bulk(out, &hex(&bytes)[..bits.div_ceil(4)]);
                    } else {
                        resp::error(out, "-ERR unable to obtain random bytes");
                    }
                } else {
                    resp::error(
                        out,
                        "-ERR ACL GENPASS argument must be the number of bits for the output password, a positive number up to 4096",
                    );
                }
            }
            b"load" | b"save" => {
                if let Some(path) = OPTIONS.get().and_then(|options| options.file.as_ref()) {
                    let result = if sub == b"load" {
                        self.load(path)
                    } else {
                        self.save(path)
                    };
                    match result {
                        Ok(()) => out.extend_from_slice(resp::OK),
                        Err(error) => resp::error(out, &format!("-ERR {error}")),
                    }
                } else {
                    resp::error(
                        out,
                        "-ERR This Redis instance is not configured to use an ACL file. You may want to specify users via the ACL SETUSER command and then issue a CONFIG REWRITE (assuming you have a Redis configuration file set) in order to store users in the Redis configuration.",
                    );
                }
            }
            b"log" => {
                if args.len() == 3 && args.at(2).eq_ignore_ascii_case(b"RESET") {
                    self.log.lock().unwrap().clear();
                    out.extend_from_slice(resp::OK);
                } else {
                    let count = if args.len() == 2 {
                        Some(10)
                    } else if args.len() == 3 {
                        std::str::from_utf8(args.at(2))
                            .ok()
                            .and_then(|s| s.parse::<usize>().ok())
                    } else {
                        None
                    };
                    if let Some(count) = count {
                        self.logs(out, count, version);
                    } else {
                        resp::error(out, "-ERR value is not an integer or out of range");
                    }
                }
            }
            b"help" => {
                let help = [
                    "ACL <subcommand> [<arg> [value] [opt] ...]. Available forms:",
                    "CAT [<category>]",
                    "    Inspect commands in <category> or list the available categories",
                    "    by omitting the category name.",
                    "DELUSER <username> [<username> ...]",
                    "    Remove the named accounts.",
                    "DRYRUN <username> <command> [<arg> ...]",
                    "    Test a user's permission without running the command.",
                    "GETUSER <username>",
                    "    Inspect one account's rules.",
                    "GENPASS [<bits>]",
                    "    Generate a random password using 256 bits by default.",
                    "    Supply a bit count to change its size.",
                    "LIST",
                    "    Print account rules in configuration syntax.",
                    "LOAD",
                    "    Read account definitions from the ACL file.",
                    "LOG [<count> | RESET]",
                    "    Inspect recorded access violations.",
                    "SAVE",
                    "    Persist current rules in the ACL file.",
                    "SETUSER <username> <attribute> [<attribute> ...]",
                    "    Define an account or change its rules.",
                    "USERS",
                    "    List account names.",
                    "WHOAMI",
                    "    Identify the account used by this session.",
                    "HELP",
                    "    Show available subcommands.",
                ];
                array(out, help.len());
                for line in help {
                    out.push(b'+');
                    out.extend_from_slice(line.as_bytes());
                    out.extend_from_slice(b"\r\n");
                }
            }
            _ => unreachable!(),
        }
        true
    }
    fn logs(&self, out: &mut Vec<u8>, count: usize, version: RespVersion) {
        let records = self.log.lock().unwrap();
        array(out, count.min(records.len()));
        for row in records.iter().take(count) {
            map(out, 10, version);
            bulk(out, b"count");
            resp::int(out, row.count as i64);
            bulk(out, b"reason");
            bulk(out, row.reason.as_bytes());
            bulk(out, b"context");
            bulk(out, b"toplevel");
            bulk(out, b"object");
            bulk(out, &row.object);
            bulk(out, b"username");
            bulk(out, &row.username);
            bulk(out, b"age-seconds");
            bulk(
                out,
                format!("{:.3}", row.at.elapsed().as_secs_f64()).as_bytes(),
            );
            bulk(out, b"client-info");
            bulk(out, row.client_info.as_bytes());
            bulk(out, b"entry-id");
            resp::int(out, row.id as i64);
            bulk(out, b"timestamp-created");
            resp::int(out, row.wall as i64);
            bulk(out, b"timestamp-last-updated");
            resp::int(out, row.updated as i64);
        }
    }
}

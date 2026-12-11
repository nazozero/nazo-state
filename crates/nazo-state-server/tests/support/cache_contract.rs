//! Public cache oracle shared verbatim by the embedded and TCP adapters.
//!
//! The reference keeps logical timestamps and chooses the least timestamp by
//! scanning a sorted map. It has no production cache types, digest layout,
//! recency queue, executor hooks or allocation assumptions.
use nazo_state_server::resp_codec::{Frame, Limits, RespVersion, decode};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 500;
const NOSCRIPT: &[u8] = b"-NOSCRIPT No matching script. Please use EVAL.\r\n";
const DATA: &[u8] = b"cache-contract:data";
const PREFIX: &[u8] = b"cache-contract:before-error";
const FUNCTION_DATA: &[u8] = b"cache-contract:function-data";
const EFFECT: &[u8] = b"return redis.call('INCR',KEYS[1])";
const FAILURE: &[u8] = b"redis.call('INCR',KEYS[1]);error('cache-contract-runtime')";
const LIBRARY: &[u8] = b"#!lua name=cache_contract\nredis.register_function('cache_counter',function(keys,args) return redis.call('INCR',keys[1]) end)";

fn digest(source: &[u8]) -> String {
    format!("{:x}", Sha1::digest(source))
}

fn bulk(value: &[u8]) -> Vec<u8> {
    let mut reply = format!("${}\r\n", value.len()).into_bytes();
    reply.extend_from_slice(value);
    reply.extend_from_slice(b"\r\n");
    reply
}

#[derive(Default)]
struct Reference {
    // None means explicitly pinned. Some(t) is an evictable last access.
    entries: BTreeMap<String, Option<u64>>,
    clock: u64,
}

impl Reference {
    fn eval(&mut self, hash: &str) {
        self.clock += 1;
        if self.entries.get(hash) != Some(&None) {
            self.entries.insert(hash.to_owned(), Some(self.clock));
        }
        if self.evictable() > LIMIT {
            let victim = self.oldest();
            self.entries.remove(&victim);
        }
    }

    fn hit(&mut self, hash: &str) {
        assert!(self.entries.contains_key(hash), "reference cache miss");
        self.eval(hash);
    }

    fn pin(&mut self, hash: &str) {
        self.entries.insert(hash.to_owned(), None);
    }

    fn contains(&self, raw: &[u8]) -> bool {
        std::str::from_utf8(raw).is_ok_and(|hash| self.entries.contains_key(hash))
    }

    fn evictable(&self) -> usize {
        self.entries
            .values()
            .filter(|stamp| stamp.is_some())
            .count()
    }

    fn oldest(&self) -> String {
        self.entries
            .iter()
            .filter_map(|(hash, stamp)| stamp.map(|stamp| (stamp, hash)))
            .min_by_key(|(stamp, _)| *stamp)
            .expect("at least one evictable entry")
            .1
            .clone()
    }
}

struct Script {
    source: String,
    hash: String,
    reply: Vec<u8>,
}

impl Script {
    fn new(number: usize) -> Self {
        let source = format!("return {number} -- cache-contract:{number}");
        let hash = digest(source.as_bytes());
        // The case-sensitive EXISTS probes must actually change the digest.
        assert_ne!(hash, hash.to_ascii_uppercase());
        Self {
            source,
            hash,
            reply: format!(":{number}\r\n").into_bytes(),
        }
    }
}

struct Oracle<'a, F> {
    command: &'a mut F,
    model: Reference,
    known: BTreeSet<String>,
    version: RespVersion,
}

impl<F: FnMut(usize, &[&[u8]]) -> Vec<u8>> Oracle<'_, F> {
    fn expect(&mut self, client: usize, args: &[&[u8]], expected: &[u8]) {
        let actual = (self.command)(client, args);
        assert_eq!(actual, expected, "client {client}, command {args:?}");
    }

    fn remember(&mut self, hash: &str) {
        self.known.insert(hash.to_owned());
        self.model.eval(hash);
    }

    fn eval(&mut self, client: usize, script: &Script) {
        self.expect(
            client,
            &[b"EVAL", script.source.as_bytes(), b"0"],
            &script.reply,
        );
        self.remember(&script.hash);
    }

    fn hit(&mut self, client: usize, script: &Script, upper: bool, readonly: bool) {
        let hash = if upper {
            script.hash.to_ascii_uppercase()
        } else {
            script.hash.clone()
        };
        let verb = if readonly {
            b"EVALSHA_RO".as_slice()
        } else {
            b"EVALSHA".as_slice()
        };
        self.expect(client, &[verb, hash.as_bytes(), b"0"], &script.reply);
        self.model.hit(&script.hash);
    }

    fn pin(&mut self, client: usize, script: &Script) {
        self.expect(
            client,
            &[b"SCRIPT", b"LOAD", script.source.as_bytes()],
            &bulk(script.hash.as_bytes()),
        );
        self.known.insert(script.hash.clone());
        self.model.pin(&script.hash);
    }

    fn exists(&mut self, client: usize, hashes: &[&[u8]]) {
        let mut args = vec![b"SCRIPT".as_slice(), b"EXISTS"];
        args.extend_from_slice(hashes);
        let mut expected = format!("*{}\r\n", hashes.len()).into_bytes();
        for hash in hashes {
            expected.extend_from_slice(if self.model.contains(hash) {
                b":1\r\n"
            } else {
                b":0\r\n"
            });
        }
        self.expect(client, &args, &expected);
    }

    fn presence(&mut self) {
        let known: Vec<_> = self.known.iter().cloned().collect();
        for (index, hashes) in known.chunks(64).enumerate() {
            let args: Vec<_> = hashes.iter().map(|hash| hash.as_bytes()).collect();
            self.exists(index % 2, &args);
        }
    }

    fn flush(&mut self, mode: &[u8]) {
        self.expect(1, &[b"SCRIPT", b"FLUSH", mode], b"+OK\r\n");
        self.model.entries.clear();
        self.presence();
    }

    fn error(&mut self, client: usize, args: &[&[u8]], prefix: &[u8]) -> Vec<u8> {
        let reply = (self.command)(client, args);
        let (frame, consumed) = decode(&reply, self.version, Limits::default())
            .unwrap()
            .expect("one complete error reply");
        assert_eq!(consumed, reply.len(), "exactly one response");
        assert!(matches!(frame, Frame::Error(_)), "{frame:?}");
        assert!(reply.starts_with(prefix), "{reply:?}");
        reply
    }

    fn runtime_error(&mut self, client: usize, verb: &[u8], script: &[u8]) -> Vec<u8> {
        let reply = self.error(client, &[verb, script, b"1", PREFIX], b"-ERR ");
        let text = std::str::from_utf8(&reply).unwrap();
        assert!(text.contains("cache-contract-runtime"), "{text}");
        assert!(text.ends_with(&format!(
            " script: {}, on @user_script:1.\r\n",
            digest(FAILURE)
        )));
        reply
    }
}

/// The same trace is executed through two clients of one runtime (0 and 1)
/// and one client of an independent live runtime (2).
pub fn exercise<F: FnMut(usize, &[&[u8]]) -> Vec<u8>>(
    command: &mut F,
    version: RespVersion,
) -> ReopenState {
    let mut oracle = Oracle {
        command,
        model: Reference::default(),
        known: BTreeSet::new(),
        version,
    };
    let scripts: Vec<_> = (0..506).map(Script::new).collect();
    let pinned = Script::new(9000);
    let isolated = Script::new(9001);
    oracle.expect(0, &[b"PING"], b"+PONG\r\n");

    // The exact 499 -> 500 -> 501 boundary, with oldest, newest and middle
    // cache hits before the first overflow. Cross-client hits share one order.
    for (index, script) in scripts.iter().take(499).enumerate() {
        oracle.eval(index % 2, script);
    }
    assert_eq!(oracle.model.evictable(), 499);
    oracle.presence();
    oracle.eval(1, &scripts[499]);
    assert_eq!(oracle.model.evictable(), LIMIT);
    oracle.presence();
    oracle.hit(0, &scripts[499], false, false);
    oracle.hit(1, &scripts[0], true, false);
    oracle.hit(1, &scripts[250], false, true);
    oracle.eval(0, &scripts[10]);
    assert_eq!(oracle.model.oldest(), scripts[1].hash);

    // EXISTS uses the exact supplied spelling and never promotes. Malformed
    // SHA requests must neither alias a valid prefix nor alter the next victim.
    let upper = scripts[1].hash.to_ascii_uppercase();
    let mut long = scripts[1].hash.as_bytes().to_vec();
    long.push(b'0');
    let mut nonhex = scripts[1].hash.as_bytes().to_vec();
    nonhex[0] = b'g';
    let mut binary = scripts[1].hash.as_bytes().to_vec();
    binary[0] = 0xff;
    let bad = [
        Vec::new(),
        scripts[1].hash.as_bytes()[..39].to_vec(),
        long,
        nonhex,
        binary,
    ];
    oracle.exists(0, &[scripts[1].hash.as_bytes(), upper.as_bytes()]);
    for hash in &bad {
        oracle.exists(1, &[hash]);
        for verb in [b"EVALSHA".as_slice(), b"EVALSHA_RO"] {
            oracle.expect(1, &[verb, hash, b"0"], NOSCRIPT);
        }
    }
    oracle.presence();
    oracle.eval(0, &scripts[500]);
    assert_eq!(oracle.model.evictable(), LIMIT);
    assert!(!oracle.model.contains(scripts[1].hash.as_bytes()));
    oracle.expect(1, &[b"EVALSHA", scripts[1].hash.as_bytes(), b"0"], NOSCRIPT);
    oracle.presence();
    oracle.eval(1, &scripts[501]);
    oracle.presence();

    // A separate runtime cannot see either EVAL or SCRIPT LOAD state. Its
    // FLUSH cannot reset this runtime, and the converse is checked below.
    oracle.expect(
        2,
        &[b"SCRIPT", b"EXISTS", scripts[0].hash.as_bytes()],
        b"*1\r\n:0\r\n",
    );
    oracle.expect(2, &[b"EVALSHA", scripts[0].hash.as_bytes(), b"0"], NOSCRIPT);
    oracle.expect(2, &[b"SCRIPT", b"FLUSH", b"SYNC"], b"+OK\r\n");
    oracle.presence();
    oracle.expect(
        2,
        &[b"SCRIPT", b"LOAD", isolated.source.as_bytes()],
        &bulk(isolated.hash.as_bytes()),
    );
    oracle.known.insert(isolated.hash.clone());
    oracle.exists(0, &[isolated.hash.as_bytes()]);

    // Pin a new source, then the oldest, newest and middle evictable entries.
    // Duplicate LOAD and later EVAL must not consume eviction capacity again.
    oracle.pin(0, &pinned);
    oracle.pin(1, &pinned);
    for index in [3, 501, 251] {
        oracle.pin(1, &scripts[index]);
        oracle.pin(0, &scripts[index]);
        oracle.eval(1, &scripts[index]);
    }
    oracle.expect(
        2,
        &[b"SCRIPT", b"EXISTS", pinned.hash.as_bytes()],
        b"*1\r\n:0\r\n",
    );
    oracle.expect(2, &[b"EVALSHA", pinned.hash.as_bytes(), b"0"], NOSCRIPT);
    assert_eq!(oracle.model.evictable(), 497);
    oracle.presence();
    for (index, script) in scripts.iter().enumerate().take(505).skip(502) {
        oracle.eval(index % 2, script);
    }
    assert_eq!(oracle.model.evictable(), LIMIT);
    oracle.presence();
    oracle.eval(1, &scripts[505]);
    oracle.presence();
    for number in 1000..1500 {
        oracle.eval(number % 2, &Script::new(number));
    }
    // A wrongly reinserted pin is now old enough to have been evicted.
    oracle.presence();
    for script in [&pinned, &scripts[3], &scripts[501], &scripts[251]] {
        oracle.hit(0, script, true, false);
    }

    // Both admission paths compile before caching. Failed compilation must
    // not consume a slot or disturb the oldest existing entry.
    let invalid = b"return )";
    let invalid_hash = digest(invalid);
    oracle.known.insert(invalid_hash.clone());
    let oldest = oracle.model.oldest();
    let eval_error = oracle.error(
        0,
        &[b"EVAL", invalid, b"0"],
        b"-ERR Error compiling script (new function): ",
    );
    oracle.exists(1, &[invalid_hash.as_bytes()]);
    let load_error = oracle.error(
        1,
        &[b"SCRIPT", b"LOAD", invalid],
        b"-ERR Error compiling script (new function): ",
    );
    assert_eq!(eval_error, load_error);
    oracle.exists(0, &[invalid_hash.as_bytes()]);
    oracle.expect(1, &[b"EVALSHA", invalid_hash.as_bytes(), b"0"], NOSCRIPT);
    oracle.eval(0, &Script::new(1500));
    assert!(!oracle.model.contains(oldest.as_bytes()));
    oracle.presence();

    // Runtime failure occurs after compilation and after a real native write.
    // Its cached source and already acknowledged write prefix both survive.
    let error_hash = digest(FAILURE);
    let runtime_error = oracle.runtime_error(0, b"EVAL", FAILURE);
    oracle.remember(&error_hash);
    oracle.exists(1, &[error_hash.as_bytes()]);
    for (client, hash) in [
        (1, error_hash.clone()),
        (0, error_hash.to_ascii_uppercase()),
    ] {
        assert_eq!(
            oracle.runtime_error(client, b"EVALSHA", hash.as_bytes()),
            runtime_error
        );
        oracle.model.hit(&error_hash);
    }
    oracle.expect(1, &[b"GET", PREFIX], &bulk(b"3"));
    oracle.expect(0, &[b"PING"], b"+PONG\r\n");
    oracle.presence();

    let effect_hash = digest(EFFECT);
    oracle.expect(0, &[b"EVAL", EFFECT, b"1", DATA], b":1\r\n");
    oracle.remember(&effect_hash);
    oracle.expect(
        1,
        &[b"EVALSHA", effect_hash.as_bytes(), b"1", DATA],
        b":2\r\n",
    );
    oracle.model.hit(&effect_hash);
    oracle.expect(
        0,
        &[b"FUNCTION", b"LOAD", LIBRARY],
        &bulk(b"cache_contract"),
    );
    oracle.expect(
        1,
        &[b"FCALL", b"cache_counter", b"1", FUNCTION_DATA],
        b":1\r\n",
    );
    oracle.presence();

    for (index, mode) in [b"SYNC".as_slice(), b"ASYNC"].into_iter().enumerate() {
        oracle.flush(mode);
        for hash in [&pinned.hash, &error_hash, &effect_hash] {
            oracle.expect(0, &[b"EVALSHA", hash.as_bytes(), b"0"], NOSCRIPT);
            oracle.expect(
                1,
                &[b"EVALSHA", hash.to_ascii_uppercase().as_bytes(), b"0"],
                NOSCRIPT,
            );
        }
        oracle.expect(0, &[b"GET", DATA], &bulk(b"2"));
        oracle.expect(1, &[b"GET", PREFIX], &bulk(b"3"));
        oracle.expect(
            0,
            &[b"FCALL", b"cache_counter", b"1", FUNCTION_DATA],
            format!(":{}\r\n", index + 2).as_bytes(),
        );
        oracle.expect(
            2,
            &[b"EVALSHA", isolated.hash.as_bytes(), b"0"],
            &isolated.reply,
        );
        oracle.pin(0, &pinned);
        oracle.eval(1, &scripts[0]);
        oracle.hit(0, &scripts[0], true, true);
        oracle.presence();
    }

    // A flushed cache must accept a complete fresh 500-entry working set;
    // stale recency records or a stale occupancy count cannot steal capacity.
    for (index, script) in scripts.iter().enumerate().take(500).skip(1) {
        oracle.eval(index % 2, script);
    }
    assert_eq!(oracle.model.evictable(), LIMIT);
    oracle.presence();
    oracle.eval(0, &scripts[500]);
    oracle.presence();
    oracle.expect(1, &[b"EVAL", EFFECT, b"1", DATA], b":3\r\n");
    oracle.remember(&effect_hash);
    assert_eq!(oracle.runtime_error(0, b"EVAL", FAILURE), runtime_error);
    oracle.remember(&error_hash);
    oracle.expect(1, &[b"GET", PREFIX], &bulk(b"4"));
    oracle.presence();
    oracle.expect(0, &[b"PING"], b"+PONG\r\n");

    ReopenState {
        active_hashes: oracle.model.entries.into_keys().collect(),
        probes: [pinned.hash, effect_hash, error_hash],
    }
}

pub struct ReopenState {
    active_hashes: Vec<String>,
    probes: [String; 3],
}

/// Retaining/reopening the native store preserves its data and functions, but
/// creating a new runtime always discards the script cache. A new memory store
/// is deliberately empty; it is not treated as a persistence guarantee.
pub fn reopened<F: FnMut(usize, &[&[u8]]) -> Vec<u8>>(
    command: &mut F,
    version: RespVersion,
    previous: &ReopenState,
    native_retained: bool,
) {
    let mut oracle = Oracle {
        command,
        model: Reference::default(),
        known: previous.active_hashes.iter().cloned().collect(),
        version,
    };
    oracle.presence();
    for hash in &previous.probes {
        oracle.expect(0, &[b"EVALSHA", hash.as_bytes(), b"0"], NOSCRIPT);
        oracle.expect(
            1,
            &[b"EVALSHA", hash.to_ascii_uppercase().as_bytes(), b"0"],
            NOSCRIPT,
        );
    }
    if native_retained {
        oracle.expect(0, &[b"GET", DATA], &bulk(b"3"));
        oracle.expect(1, &[b"GET", PREFIX], &bulk(b"4"));
        oracle.expect(0, &[b"GET", FUNCTION_DATA], &bulk(b"3"));
        oracle.expect(
            1,
            &[b"FCALL", b"cache_counter", b"1", FUNCTION_DATA],
            b":4\r\n",
        );
        oracle.expect(0, &[b"EVAL", EFFECT, b"1", DATA], b":4\r\n");
        oracle.remember(&digest(EFFECT));
        oracle.presence();
        oracle.expect(1, &[b"GET", DATA], &bulk(b"4"));
        oracle.expect(0, &[b"GET", PREFIX], &bulk(b"4"));
        oracle.expect(1, &[b"GET", FUNCTION_DATA], &bulk(b"4"));
    } else {
        let null = match version {
            RespVersion::Resp2 => b"$-1\r\n".as_slice(),
            RespVersion::Resp3 => b"_\r\n".as_slice(),
        };
        for key in [DATA, PREFIX, FUNCTION_DATA] {
            oracle.expect(0, &[b"GET", key], null);
        }
        oracle.expect(
            1,
            &[b"FCALL", b"cache_counter", b"1", FUNCTION_DATA],
            b"-ERR Function not found\r\n",
        );
    }
    oracle.expect(0, &[b"PING"], b"+PONG\r\n");
    oracle.expect(1, &[b"PING"], b"+PONG\r\n");
}

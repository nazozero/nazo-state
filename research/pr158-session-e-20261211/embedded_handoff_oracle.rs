//! Research-only, real-process full -> reduced -> full persistence handoff.
//!
//! Build this identical source twice, with exactly one of:
//!   --cfg handoff_full    (core JSON/Search and service JSON/Search enabled)
//!   --cfg handoff_reduced (both core and service JSON/Search disabled)
//! Both dependency closures require persistence/fixed-clock. Record their actual
//! Cargo features, source/rlib/ELF SHA256 externally; the cfg flag is not proof
//! of dependency features. Link std, serde_json, nazo_state, nazo_state_server.
//!
//! CLI: phase(seed|reduced|verify) mode(write|sync) store_dir evidence_dir
//! For each mode, run seed/full, reduced/reduced, verify/full as three separate
//! processes on the same directory. Each successful phase checkpoints, writes
//! an immutable manifest, emits phase_ack, then waits for one stdin newline.
//! After newline it drops the runtime/store, emits done, and exits normally.
//! The external runner must wait for exit before opening the next process.
//!
//! This is a normal checkpoint/process handoff, not a crash/power-loss test.
//! RESP2 only; one fixed small fixture, not a feature/protocol matrix. Every
//! command records full argument/request/response hex and its exact expectation.
//! Raw snapshots precede any query on reopen and include every physical row,
//! including the real FT catalog and FD/FC metadata created by public commands.
//! No raw writes, catalog fabrication, tolerance, or remaining-TTL comparison.
//! Failed checks and I/O failures leave the store and all receipts in place.

#[cfg(any(
    all(handoff_full, handoff_reduced),
    not(any(handoff_full, handoff_reduced))
))]
compile_error!("select exactly one of --cfg handoff_full and --cfg handoff_reduced");

use nazo_state::{
    AccessNoTouch, FixedClock, Keyspace, PersistentStore,
    native::{NativeBackend, catalog},
};
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use serde_json::{Value, json};
#[cfg(handoff_full)]
use std::collections::BTreeSet;
use std::{
    fmt::Debug,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const SCHEMA: &str = "pr158-session-e-real-capability-handoff-v1";
const SHARDS: usize = 4;
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
const DEADLINE_AHEAD_MS: u64 = 48 * 60 * 60 * 1000;
const HASH_INDEX: &[u8] = b"e:idx:h";
#[cfg(handoff_full)]
const JSON_INDEX: &[u8] = b"e:idx:j";
const H_FIRST: &[u8] = b"e:h:z";
const H_SECOND: &[u8] = b"e:h:a";
const J_FIRST: &[u8] = b"e:j:z";
const J_SECOND: &[u8] = b"e:j:a";
const ORDINARY: &[u8] = b"e:ordinary";
#[cfg(handoff_full)]
const ORIGINAL: &[u8] = b"ordinary-original";
#[cfg(handoff_reduced)]
const NATIVE_VALUE: &[u8] = b"ordinary-native";
const REDUCED_VALUE: &[u8] = b"ordinary-reduced";
#[cfg(handoff_full)]
const JSON_FIRST: &[u8] = br#"{"title":"alpha","id":3,"nested":[{"n":1},{"n":2}]}"#;
#[cfg(handoff_full)]
const JSON_SECOND: &[u8] = br#"{"title":"beta","id":4,"nested":[{"n":3}]}"#;
const DOCUMENTS: [&[u8]; 4] = [H_FIRST, H_SECOND, J_FIRST, J_SECOND];
#[cfg(handoff_reduced)]
const MISSING_SEARCH: &str =
    "search capability required to mutate a document while a persisted index catalog is present";

fn invalid(detail: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail.to_string())
}

fn now_ms() -> io::Result<u64> {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(invalid)?;
    u64::try_from(since.as_millis()).map_err(invalid)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 15)] as char);
    }
    out
}

fn identity(bytes: &[u8]) -> String {
    // Non-cryptographic receipt identity only. All verification uses full bytes.
    let mut hash = 0xcbf29ce484222325u64;
    for &byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn emit(value: &Value) -> io::Result<()> {
    let mut output = io::stdout().lock();
    writeln!(output, "{value}")?;
    output.flush()
}

struct Log {
    file: File,
    phase: String,
    mode: String,
    next: u64,
}

impl Log {
    fn open(directory: &Path, phase: &str, mode: &str) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join(format!("{phase}.jsonl")))?;
        Ok(Self {
            file,
            phase: phase.into(),
            mode: mode.into(),
            next: 0,
        })
    }

    fn record(&mut self, mut value: Value) -> io::Result<()> {
        let object = value
            .as_object_mut()
            .ok_or_else(|| invalid("receipt must be an object"))?;
        object.insert("phase".into(), json!(self.phase));
        object.insert("mode".into(), json!(self.mode));
        object.insert("sequence".into(), json!(self.next));
        object.insert("pid".into(), json!(std::process::id()));
        object.insert("unix_ms".into(), json!(now_ms()?));
        self.next += 1;
        writeln!(self.file, "{value}")?;
        self.file.flush()?;
        emit(&value)
    }

    fn check(&mut self, label: &str, passed: bool, detail: Value) -> io::Result<()> {
        self.record(json!({
            "event": "check", "label": label, "verified": passed, "detail": detail,
        }))?;
        if passed {
            Ok(())
        } else {
            Err(invalid(format!(
                "check failed: {label}; see preceding raw receipt"
            )))
        }
    }
}

fn request(args: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", args.len()).into_bytes();
    for arg in args {
        out.extend_from_slice(format!("{}{}\r\n", '$', arg.len()).as_bytes());
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn bulk(bytes: &[u8]) -> Vec<u8> {
    let mut out = format!("{}{}\r\n", '$', bytes.len()).into_bytes();
    out.extend_from_slice(bytes);
    out.extend_from_slice(b"\r\n");
    out
}

fn integer(value: u64) -> Vec<u8> {
    format!(":{value}\r\n").into_bytes()
}

#[cfg(handoff_full)]
fn search_reply(keys: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n:{}\r\n", keys.len() + 1, keys.len()).into_bytes();
    for key in keys {
        out.extend_from_slice(&bulk(key));
    }
    out
}

fn ask(
    log: &mut Log,
    client: &mut EmbeddedConnection<'_, '_>,
    label: &str,
    args: &[&[u8]],
    expected: &[u8],
) -> io::Result<()> {
    let request = request(args);
    // Use the public command API. The recorded RESP frame is independently
    // encoded from the same binary-safe arguments for external review.
    match client.command(args) {
        Ok(actual) => {
            let passed = actual == expected;
            log.record(json!({
                "event": "command", "label": label,
                "arguments_hex": args.iter().map(|arg| hex(arg)).collect::<Vec<_>>(),
                "request_hex": hex(&request), "response_hex": hex(&actual),
                "expected_response_hex": hex(expected), "comparison": "exact bytes",
                "verified": passed,
            }))?;
            if passed {
                Ok(())
            } else {
                Err(invalid(format!("response mismatch: {label}")))
            }
        }
        Err(error) => {
            log.record(json!({
                "event": "command", "label": label, "request_hex": hex(&request),
                "expected_response_hex": hex(expected), "verified": false,
                "io_error_kind": format!("{:?}", error.kind()), "io_error": error.to_string(),
            }))?;
            Err(error)
        }
    }
}

fn native_ok<T: Debug + PartialEq>(
    log: &mut Log,
    label: &str,
    actual: io::Result<T>,
    expected: T,
) -> io::Result<()> {
    match actual {
        Ok(actual) => log.check(
            label,
            actual == expected,
            json!({"surface": "native", "actual": format!("{actual:?}"),
                   "expected": format!("{expected:?}")}),
        ),
        Err(error) => {
            log.record(json!({
                "event": "native", "label": label, "verified": false,
                "io_error_kind": format!("{:?}", error.kind()), "io_error": error.to_string(),
                "expected": format!("{expected:?}"),
            }))?;
            Err(error)
        }
    }
}

#[cfg(handoff_reduced)]
fn native_rejected<T: Debug>(log: &mut Log, label: &str, actual: io::Result<T>) -> io::Result<()> {
    match actual {
        Err(error) => log.check(
            label,
            error.kind() == io::ErrorKind::Unsupported && error.to_string() == MISSING_SEARCH,
            json!({"surface": "native", "io_error_kind": format!("{:?}", error.kind()),
                   "io_error": error.to_string(),
                   "expected_kind": "Unsupported", "expected_error": MISSING_SEARCH}),
        ),
        Ok(actual) => log.check(
            label,
            false,
            json!({"surface": "native", "unexpected_success": format!("{actual:?}")}),
        ),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    key_hex: String,
    value_hex: String,
    no_evict: bool,
    expires_at_unix_ns: Option<String>,
    search_metadata: bool,
}

impl Row {
    fn value(&self) -> Value {
        json!({
            "key_hex": self.key_hex, "value_hex": self.value_hex, "no_evict": self.no_evict,
            "expires_at_unix_ns": self.expires_at_unix_ns,
            "search_metadata": self.search_metadata,
        })
    }

    fn parse(value: &Value) -> io::Result<Self> {
        let string = |field: &str| {
            value[field]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid(format!("manifest row lacks string {field}")))
        };
        let boolean = |field: &str| {
            value[field]
                .as_bool()
                .ok_or_else(|| invalid(format!("manifest row lacks bool {field}")))
        };
        let expires_at_unix_ns = if value["expires_at_unix_ns"].is_null() {
            None
        } else {
            let text = string("expires_at_unix_ns")?;
            text.parse::<u128>().map_err(invalid)?;
            Some(text)
        };
        Ok(Self {
            key_hex: string("key_hex")?,
            value_hex: string("value_hex")?,
            no_evict: boolean("no_evict")?,
            expires_at_unix_ns,
            search_metadata: boolean("search_metadata")?,
        })
    }
}

fn capture<const SYNC: bool>(
    log: &mut Log,
    label: &str,
    store: &PersistentStore<SYNC>,
) -> io::Result<Vec<Row>> {
    let _no_touch = AccessNoTouch::enter();
    // Do not recursively acquire a shard from its visit callback.
    let mut keys = Vec::new();
    store.visit_live_rows(|key, _| {
        keys.push(key.to_vec());
        Ok(())
    })?;
    keys.sort();
    let mut rows = Vec::with_capacity(keys.len());
    for key in keys {
        let row = store.native_entry(&key, |row| {
            let row =
                row.ok_or_else(|| invalid("row disappeared during single-thread snapshot"))?;
            let expires_at_unix_ns = row
                .expires_at
                .map(|instant| {
                    // The normal store and embedded runtime use this process's
                    // real wall/monotonic correspondence. It is not a frozen clock.
                    let wall = FixedClock::shared()
                        .to_wall(instant)
                        .ok_or_else(|| invalid("native expiry has no exact wall representation"))?;
                    Ok::<_, io::Error>(
                        wall.duration_since(UNIX_EPOCH)
                            .map_err(invalid)?
                            .as_nanos()
                            .to_string(),
                    )
                })
                .transpose()?;
            Ok::<_, io::Error>(Row {
                key_hex: hex(&key),
                value_hex: hex(row.value),
                no_evict: row.no_evict,
                expires_at_unix_ns,
                search_metadata: catalog::search_metadata(&key),
            })
        })??;
        rows.push(row);
    }
    log.record(json!({
        "event": "snapshot", "label": label, "comparison": "complete physical values and metadata",
        "rows": rows.iter().map(Row::value).collect::<Vec<_>>(),
        "row_count": rows.len(),
        "search_metadata_rows": rows.iter().filter(|row| row.search_metadata).count(),
        "access_metadata_scope": "no_evict and absolute expiry; LRU/LFU accounting is not asserted",
    }))?;
    Ok(rows)
}

fn same_rows(log: &mut Log, label: &str, actual: &[Row], expected: &[Row]) -> io::Result<()> {
    let differences: Vec<_> = actual
        .iter()
        .zip(expected)
        .enumerate()
        .filter(|(_, (actual, expected))| actual != expected)
        .map(|(index, (actual, expected))| {
            json!({"index": index, "actual": actual.value(), "expected": expected.value()})
        })
        .collect();
    log.check(
        label,
        actual == expected,
        json!({"actual_rows": actual.len(), "expected_rows": expected.len(),
               "differences": differences,
               "comparison": "exact native bytes, key set, no_evict and Unix nanosecond expiry"}),
    )
}

fn row_mut<'a>(rows: &'a mut [Row], key: &[u8]) -> io::Result<&'a mut Row> {
    rows.iter_mut()
        .find(|row| row.key_hex == hex(key))
        .ok_or_else(|| invalid(format!("missing required native row: {}", hex(key))))
}

#[cfg(handoff_full)]
fn row<'a>(rows: &'a [Row], key: &[u8]) -> io::Result<&'a Row> {
    rows.iter()
        .find(|row| row.key_hex == hex(key))
        .ok_or_else(|| invalid(format!("missing required native row: {}", hex(key))))
}

fn expected_reduced(seed: &[Row]) -> io::Result<Vec<Row>> {
    let mut expected = seed.to_vec();
    row_mut(&mut expected, ORDINARY)?.value_hex = hex(REDUCED_VALUE);
    for key in [H_FIRST, J_FIRST] {
        row_mut(&mut expected, key)?.no_evict = true;
    }
    Ok(expected)
}

#[cfg(handoff_full)]
fn fixture(log: &mut Log, rows: &[Row], deadline: u64) -> io::Result<()> {
    let catalog = row(rows, catalog::SEARCH)?;
    log.check(
        "real-catalog-and-projection-rows-exist",
        !catalog.value_hex.is_empty()
            && rows
                .iter()
                .any(|row| row.search_metadata && row.key_hex.starts_with("ff4644"))
            && rows
                .iter()
                .any(|row| row.search_metadata && row.key_hex.starts_with("ff4643")),
        json!({"catalog": catalog.value(),
               "require": "real catalog plus at least one FD document and FC counter bucket"}),
    )?;
    let expected_expiry = (u128::from(deadline) * 1_000_000).to_string();
    for key in DOCUMENTS {
        let actual = row(rows, key)?;
        log.check(
            "seed-native-absolute-expiry",
            actual.expires_at_unix_ns.as_ref() == Some(&expected_expiry)
                && actual.no_evict == (key == H_SECOND),
            json!({"key_hex": hex(key), "actual": actual.value(),
                   "expected_unix_ns": expected_expiry, "expected_no_evict": key == H_SECOND}),
        )?;
    }
    let ordinary = row(rows, ORDINARY)?;
    log.check(
        "seed-ordinary-native-row",
        ordinary.value_hex == hex(ORIGINAL)
            && !ordinary.no_evict
            && ordinary.expires_at_unix_ns.is_none(),
        ordinary.value(),
    )
}

struct Manifest {
    phase: String,
    mode: String,
    deadline: u64,
    rows: Vec<Row>,
}

impl Manifest {
    fn value(&self) -> Value {
        json!({
            "schema": SCHEMA, "phase": self.phase, "mode": self.mode,
            "deadline_unix_ms": self.deadline, "shards": SHARDS, "protocol": "RESP2",
            "rows": self.rows.iter().map(Row::value).collect::<Vec<_>>(),
            "scope": "normal checkpoint + clean process handoff; no crash or power-loss claim",
        })
    }

    fn read(directory: &Path, phase: &str, mode: &str) -> io::Result<Self> {
        let path = directory.join(format!("{phase}.manifest.json"));
        let mut bytes = Vec::new();
        File::open(&path)?
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(invalid("manifest exceeds the fixed receipt bound"));
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(invalid)?;
        if value["schema"] != SCHEMA
            || value["phase"] != phase
            || value["mode"] != mode
            || value["shards"] != SHARDS
        {
            return Err(invalid(format!(
                "incompatible manifest: {}",
                path.display()
            )));
        }
        let deadline = value["deadline_unix_ms"]
            .as_u64()
            .ok_or_else(|| invalid("manifest lacks absolute deadline"))?;
        let rows = value["rows"]
            .as_array()
            .ok_or_else(|| invalid("manifest lacks rows"))?
            .iter()
            .map(Row::parse)
            .collect::<io::Result<Vec<_>>>()?;
        if rows
            .windows(2)
            .any(|pair| pair[0].key_hex >= pair[1].key_hex)
        {
            return Err(invalid("manifest rows are not strictly key-ordered"));
        }
        Ok(Self {
            phase: phase.into(),
            mode: mode.into(),
            deadline,
            rows,
        })
    }

    fn write(&self, directory: &Path) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join(format!("{}.manifest.json", self.phase)))?;
        serde_json::to_writer_pretty(&mut file, &self.value()).map_err(invalid)?;
        file.write_all(b"\n")?;
        file.sync_all()
    }
}

fn expiry_contract(
    log: &mut Log,
    client: &mut EmbeddedConnection<'_, '_>,
    deadline: u64,
) -> io::Result<()> {
    for key in DOCUMENTS {
        ask(
            log,
            client,
            "exact-PEXPIRETIME",
            &[b"PEXPIRETIME", key],
            &integer(deadline),
        )?;
    }
    ask(
        log,
        client,
        "ordinary-is-permanent",
        &[b"PEXPIRETIME", ORDINARY],
        b":-1\r\n",
    )
}

#[cfg(handoff_full)]
fn full_queries(
    log: &mut Log,
    client: &mut EmbeddedConnection<'_, '_>,
    updated: bool,
) -> io::Result<()> {
    for (index, first, second) in [
        (HASH_INDEX, H_FIRST, H_SECOND),
        (JSON_INDEX, J_FIRST, J_SECOND),
    ] {
        ask(
            log,
            client,
            "full-index-all-documents",
            &[
                b"FT.SEARCH",
                index,
                b"*",
                b"NOCONTENT",
                b"SORTBY",
                b"id",
                b"ASC",
                b"LIMIT",
                b"0",
                b"10",
            ],
            &search_reply(&[first, second]),
        )?;
        let singleton = [first];
        let alpha = if updated { &[][..] } else { &singleton[..] };
        let gamma = if updated { &singleton[..] } else { &[][..] };
        ask(
            log,
            client,
            "full-index-alpha",
            &[
                b"FT.SEARCH",
                index,
                b"alpha",
                b"NOCONTENT",
                b"SORTBY",
                b"id",
                b"ASC",
            ],
            &search_reply(alpha),
        )?;
        ask(
            log,
            client,
            "full-index-gamma",
            &[
                b"FT.SEARCH",
                index,
                b"gamma",
                b"NOCONTENT",
                b"SORTBY",
                b"id",
                b"ASC",
            ],
            &search_reply(gamma),
        )?;
    }
    ask(
        log,
        client,
        "json-wildcard-content",
        &[b"JSON.GET", J_FIRST, b"$.nested[*].n"],
        &bulk(b"[1,2]"),
    )?;
    ask(
        log,
        client,
        "json-title-content",
        &[b"JSON.GET", J_FIRST, b"$.title"],
        &bulk(if updated {
            br#"["gamma"]"#
        } else {
            br#"["alpha"]"#
        }),
    )?;
    let first_document: &[u8] = if updated {
        br#"{"title":"gamma","id":3,"nested":[{"n":1},{"n":2}]}"#
    } else {
        JSON_FIRST
    };
    ask(
        log,
        client,
        "json-first-complete-document",
        &[b"JSON.GET", J_FIRST, b"$"],
        &bulk(&[b"[".as_slice(), first_document, b"]"].concat()),
    )?;
    ask(
        log,
        client,
        "json-second-complete-document",
        &[b"JSON.GET", J_SECOND, b"$"],
        &bulk(&[b"[".as_slice(), JSON_SECOND, b"]"].concat()),
    )
}

#[cfg(handoff_full)]
fn seed<const SYNC: bool>(
    log: &mut Log,
    store: &PersistentStore<SYNC>,
    runtime: &EmbeddedCommands<'_>,
    deadline: u64,
) -> io::Result<Vec<Row>> {
    let before = capture(log, "seed-empty-store", store)?;
    log.check(
        "fresh-empty-store",
        before.is_empty(),
        json!({"rows": before.len()}),
    )?;
    let mut client = runtime.connect(RespVersion::Resp2);
    ask(
        log,
        &mut client,
        "create-real-hash-index",
        &[
            b"FT.CREATE",
            HASH_INDEX,
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"e:h:",
            b"SCHEMA",
            b"title",
            b"TEXT",
            b"id",
            b"NUMERIC",
            b"SORTABLE",
        ],
        b"+OK\r\n",
    )?;
    ask(
        log,
        &mut client,
        "create-real-json-index",
        &[
            b"FT.CREATE",
            JSON_INDEX,
            b"ON",
            b"JSON",
            b"PREFIX",
            b"1",
            b"e:j:",
            b"SCHEMA",
            b"$.title",
            b"AS",
            b"title",
            b"TEXT",
            b"$.id",
            b"AS",
            b"id",
            b"NUMERIC",
            b"SORTABLE",
        ],
        b"+OK\r\n",
    )?;
    for (key, title, id) in [
        (H_FIRST, b"alpha".as_slice(), b"1".as_slice()),
        (H_SECOND, b"beta", b"2"),
    ] {
        ask(
            log,
            &mut client,
            "seed-hash-document",
            &[b"HSET", key, b"title", title, b"id", id],
            b":2\r\n",
        )?;
    }
    for (key, document) in [(J_FIRST, JSON_FIRST), (J_SECOND, JSON_SECOND)] {
        ask(
            log,
            &mut client,
            "seed-json-document",
            &[b"JSON.SET", key, b"$", document],
            b"+OK\r\n",
        )?;
    }
    ask(
        log,
        &mut client,
        "seed-ordinary",
        &[b"SET", ORDINARY, ORIGINAL],
        b"+OK\r\n",
    )?;
    let absolute = deadline.to_string();
    for key in DOCUMENTS {
        ask(
            log,
            &mut client,
            "seed-absolute-expiry",
            &[b"PEXPIREAT", key, absolute.as_bytes()],
            b":1\r\n",
        )?;
    }
    ask(
        log,
        &mut client,
        "seed-eviction-protection",
        &[b"BLESS", b"SET", H_SECOND, b"NO-EVICT"],
        b":1\r\n",
    )?;
    // Capture the real persisted projection before any FT.SEARCH can rebuild it.
    let baseline = capture(log, "seed-raw-before-first-query", store)?;
    fixture(log, &baseline, deadline)?;
    full_queries(log, &mut client, false)?;
    expiry_contract(log, &mut client, deadline)?;
    let native = Keyspace::select(store, 0);
    native_ok(
        log,
        "native-json-wildcard",
        native.json_get_paths_raw(J_FIRST, &[b"$.nested[*].n"]),
        Some(b"[1,2]".to_vec()),
    )?;
    let after = capture(log, "seed-raw-after-queries", store)?;
    same_rows(
        log,
        "seed-queries-did-not-rewrite-native-state",
        &after,
        &baseline,
    )?;
    Ok(baseline)
}

#[cfg(handoff_reduced)]
fn unknown(args: &[&[u8]]) -> io::Result<Vec<u8>> {
    // These fixed arguments are short printable ASCII. Freeze the established
    // exact error, without truncation or accepting an arbitrary error prefix.
    if args.len() < 2
        || args
            .iter()
            .any(|arg| arg.iter().any(|byte| !byte.is_ascii_graphic()))
        || args[1..].iter().map(|arg| arg.len() + 3).sum::<usize>() >= 128
    {
        return Err(invalid(
            "unknown-command fixture exceeded its exact formatting domain",
        ));
    }
    let mut out = b"-ERR unknown command '".to_vec();
    out.extend_from_slice(args[0]);
    out.extend_from_slice(b"', with args beginning with: ");
    for arg in &args[1..] {
        out.push(b'\'');
        out.extend_from_slice(arg);
        out.extend_from_slice(b"' ");
    }
    out.extend_from_slice(b"\r\n");
    Ok(out)
}

#[cfg(handoff_reduced)]
fn reduced<const SYNC: bool>(
    log: &mut Log,
    store: &PersistentStore<SYNC>,
    runtime: &EmbeddedCommands<'_>,
    original: &Manifest,
) -> io::Result<Vec<Row>> {
    // The first operation on the reopened store is a raw snapshot.
    let restored = capture(log, "reduced-raw-first-on-reopen", store)?;
    same_rows(
        log,
        "full-to-reduced-exact-native-state",
        &restored,
        &original.rows,
    )?;
    let mut client = runtime.connect(RespVersion::Resp2);
    let unavailable: &[&[&[u8]]] = &[
        &[b"JSON.GET", J_FIRST, b"$"],
        &[b"JSON.SET", J_FIRST, b"$", b"42"],
        &[b"FT.SEARCH", HASH_INDEX, b"*"],
        &[
            b"FT.CREATE",
            b"forbidden-index",
            b"SCHEMA",
            b"n",
            b"NUMERIC",
        ],
    ];
    for args in unavailable {
        ask(
            log,
            &mut client,
            "public-capability-unavailable",
            args,
            &unknown(args)?,
        )?;
        let after = capture(log, "after-unavailable-command", store)?;
        same_rows(log, "unavailable-command-is-no-op", &after, &original.rows)?;
    }
    let rejected = format!("-ERR {MISSING_SEARCH}\r\n");
    let writes: &[&[&[u8]]] = &[
        &[b"HSET", H_FIRST, b"title", b"forbidden"],
        &[b"HSET", b"e:new-hash", b"title", b"forbidden"],
        &[b"SET", J_FIRST, b"forbidden"],
        &[b"DEL", H_FIRST],
        &[b"MSET", ORDINARY, b"partial", H_FIRST, b"forbidden"],
    ];
    for args in writes {
        ask(
            log,
            &mut client,
            "protected-embedded-write-rejected",
            args,
            rejected.as_bytes(),
        )?;
        let after = capture(log, "after-rejected-embedded-write", store)?;
        same_rows(
            log,
            "rejected-write-publishes-no-partial-state",
            &after,
            &original.rows,
        )?;
    }
    ask(
        log,
        &mut client,
        "HSETNX-condition-miss",
        &[b"HSETNX", H_FIRST, b"title", b"unused"],
        b":0\r\n",
    )?;
    ask(
        log,
        &mut client,
        "MSETEX-condition-miss",
        &[b"MSETEX", b"1", H_FIRST, b"unused", b"NX"],
        b":0\r\n",
    )?;
    let native = Keyspace::select(store, 0);
    native_rejected(
        log,
        "protected-native-write-rejected",
        native.hset(H_FIRST, b"title", b"forbidden"),
    )?;
    native_ok(
        log,
        "native-HSETNX-condition-miss",
        native.hset_nx(H_FIRST, b"title", b"unused"),
        false,
    )?;
    let after = capture(log, "after-native-rejection-and-condition-misses", store)?;
    same_rows(
        log,
        "native-rejection-and-no-op-preserve-every-row",
        &after,
        &original.rows,
    )?;
    expiry_contract(log, &mut client, original.deadline)?;
    native_ok(
        log,
        "ordinary-native-write-allowed",
        native.set(ORDINARY, NATIVE_VALUE),
        (),
    )?;
    ask(
        log,
        &mut client,
        "ordinary-native-write-visible",
        &[b"GET", ORDINARY],
        &bulk(NATIVE_VALUE),
    )?;
    ask(
        log,
        &mut client,
        "ordinary-embedded-write-allowed",
        &[b"SET", ORDINARY, REDUCED_VALUE],
        b"+OK\r\n",
    )?;
    native_ok(
        log,
        "ordinary-embedded-write-visible",
        native.get(ORDINARY),
        Some(REDUCED_VALUE.to_vec()),
    )?;
    native_ok(
        log,
        "native-no-evict-update-allowed",
        native.set_no_evict(H_FIRST, true),
        Some(true),
    )?;
    ask(
        log,
        &mut client,
        "embedded-no-evict-update-allowed",
        &[b"BLESS", b"SET", J_FIRST, b"NO-EVICT"],
        b":1\r\n",
    )?;
    let absolute = original.deadline.to_string();
    for key in [H_FIRST, J_FIRST] {
        ask(
            log,
            &mut client,
            "reapply-identical-absolute-deadline",
            &[b"PEXPIREAT", key, absolute.as_bytes()],
            b":1\r\n",
        )?;
    }
    expiry_contract(log, &mut client, original.deadline)?;
    let expected = expected_reduced(&original.rows)?;
    let after = capture(log, "reduced-final-state-before-checkpoint", store)?;
    same_rows(
        log,
        "only-permitted-ordinary-and-metadata-edits",
        &after,
        &expected,
    )?;
    Ok(expected)
}

#[cfg(handoff_full)]
fn verify<const SYNC: bool>(
    log: &mut Log,
    store: &PersistentStore<SYNC>,
    runtime: &EmbeddedCommands<'_>,
    original: &Manifest,
    reduced: &Manifest,
) -> io::Result<Vec<Row>> {
    let restored = capture(log, "full-raw-first-on-reopen", store)?;
    let expected = expected_reduced(&original.rows)?;
    same_rows(
        log,
        "reduced-manifest-matches-independent-permitted-edits",
        &reduced.rows,
        &expected,
    )?;
    same_rows(
        log,
        "reduced-to-full-exact-native-state",
        &restored,
        &expected,
    )?;
    let mut client = runtime.connect(RespVersion::Resp2);
    expiry_contract(log, &mut client, original.deadline)?;
    ask(
        log,
        &mut client,
        "recovered-ordinary-write",
        &[b"GET", ORDINARY],
        &bulk(REDUCED_VALUE),
    )?;
    full_queries(log, &mut client, false)?;
    let after_queries = capture(log, "full-state-after-restored-queries", store)?;
    same_rows(
        log,
        "restored-queries-did-not-repair-native-bytes",
        &after_queries,
        &expected,
    )?;
    // Opaque preservation alone is insufficient: make real indexed updates.
    ask(
        log,
        &mut client,
        "recovered-hash-index-update",
        &[b"HSET", H_FIRST, b"title", b"gamma"],
        b":0\r\n",
    )?;
    ask(
        log,
        &mut client,
        "recovered-json-index-update",
        &[b"JSON.SET", J_FIRST, b"$.title", br#""gamma""#],
        b"+OK\r\n",
    )?;
    full_queries(log, &mut client, true)?;
    expiry_contract(log, &mut client, original.deadline)?;
    let native = Keyspace::select(store, 0);
    native_ok(
        log,
        "updated-native-hash",
        native.hget(H_FIRST, b"title"),
        Some(b"gamma".to_vec()),
    )?;
    native_ok(
        log,
        "updated-native-json",
        native.json_get_paths_raw(J_FIRST, &[b"$.title"]),
        Some(br#"["gamma"]"#.to_vec()),
    )?;
    for key in DOCUMENTS {
        native_ok(
            log,
            "updated-native-no-evict-preserved",
            native.no_evict(key),
            Some(key != J_SECOND),
        )?;
    }
    let final_rows = capture(log, "full-after-real-indexed-updates", store)?;
    for key in DOCUMENTS {
        let actual = row(&final_rows, key)?;
        let previous = row(&expected, key)?;
        log.check(
            "indexed-update-keeps-exact-native-metadata",
            actual.no_evict == previous.no_evict
                && actual.expires_at_unix_ns == previous.expires_at_unix_ns,
            json!({"key_hex": hex(key), "actual": actual.value(), "expected_metadata": previous.value()}),
        )?;
    }
    log.check(
        "both-document-native-values-changed",
        row(&final_rows, H_FIRST)?.value_hex != row(&expected, H_FIRST)?.value_hex
            && row(&final_rows, J_FIRST)?.value_hex != row(&expected, J_FIRST)?.value_hex,
        json!({"keys": [hex(H_FIRST), hex(J_FIRST)]}),
    )?;
    let final_keys: BTreeSet<_> = final_rows.iter().map(|row| &row.key_hex).collect();
    let previous_keys: BTreeSet<_> = expected.iter().map(|row| &row.key_hex).collect();
    log.check(
        "updates-keep-physical-key-set",
        final_keys == previous_keys,
        json!({"before": previous_keys, "after": final_keys}),
    )?;
    Ok(final_rows)
}

struct Args {
    phase: String,
    mode: String,
    store: PathBuf,
    evidence: PathBuf,
}

fn arguments() -> io::Result<Args> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 5 {
        return Err(invalid(
            "usage: embedded_handoff_oracle seed|reduced|verify write|sync store_dir evidence_dir",
        ));
    }
    let phase = args[1].as_str();
    #[cfg(handoff_full)]
    let accepted = matches!(phase, "seed" | "verify");
    #[cfg(handoff_reduced)]
    let accepted = phase == "reduced";
    if !accepted || !matches!(args[2].as_str(), "write" | "sync") {
        return Err(invalid(
            "phase does not match this build or mode is not write/sync",
        ));
    }
    Ok(Args {
        phase: phase.into(),
        mode: args[2].clone(),
        store: PathBuf::from(&args[3]),
        evidence: PathBuf::from(&args[4]),
    })
}

fn newline() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut byte = [0u8; 1];
    input.read_exact(&mut byte)?;
    if byte[0] == b'\r' {
        input.read_exact(&mut byte)?;
    }
    if byte[0] != b'\n' {
        return Err(invalid(
            "phase_ack requires one newline before normal shutdown",
        ));
    }
    Ok(())
}

fn exercise<const SYNC: bool>(
    args: &Args,
    log: &mut Log,
    store: &PersistentStore<SYNC>,
    runtime: &EmbeddedCommands<'_>,
    original: Option<&Manifest>,
    deadline: u64,
) -> io::Result<()> {
    #[cfg(handoff_full)]
    let expected = if args.phase == "seed" {
        seed(log, store, runtime, deadline)?
    } else {
        let original = original.ok_or_else(|| invalid("verify lacks seed manifest"))?;
        let reduced = Manifest::read(&args.evidence, "reduced", &args.mode)?;
        log.check("phase-deadline-identity", reduced.deadline == deadline,
            json!({"seed_deadline_unix_ms": deadline, "reduced_deadline_unix_ms": reduced.deadline}))?;
        verify(log, store, runtime, original, &reduced)?
    };
    #[cfg(handoff_reduced)]
    let expected = reduced(
        log,
        store,
        runtime,
        original.ok_or_else(|| invalid("reduced lacks seed manifest"))?,
    )?;
    log.record(json!({"event": "checkpoint-start", "scope": "normal-process handoff"}))?;
    store.checkpoint()?;
    log.record(json!({"event": "checkpoint-complete", "verified": true}))?;
    let checkpointed = capture(log, "raw-after-checkpoint", store)?;
    same_rows(
        log,
        "checkpoint-keeps-exact-native-state",
        &checkpointed,
        &expected,
    )?;
    Manifest {
        phase: args.phase.clone(),
        mode: args.mode.clone(),
        deadline,
        rows: checkpointed,
    }
    .write(&args.evidence)?;
    log.file.sync_all()?;
    log.record(json!({
        "event": "phase_ack", "verified": true, "checkpoint_complete": true,
        "manifest": args.evidence.join(format!("{}.manifest.json", args.phase)),
        "deadline_unix_ms": deadline,
        "next": "send newline, wait for done and successful process exit, then reopen in next build",
        "scope": "clean process handoff, not power loss; same host with independent process clock anchors",
    }))?;
    newline()
}

fn run(args: &Args, log: &mut Log) -> io::Result<()> {
    let flavor = if cfg!(handoff_full) {
        "full"
    } else {
        "reduced"
    };
    log.record(json!({
        "event": "started", "schema": SCHEMA, "flavor": flavor, "protocol": "RESP2",
        "store": args.store, "evidence": args.evidence,
        "executable": std::env::current_exe()?,
        "source_fnv64": identity(include_bytes!("embedded_handoff_oracle.rs")),
        "identity_scope": "external runner must additionally retain actual source/rlib/ELF SHA256 and Cargo features",
        "dependency_contract": if cfg!(handoff_full) {
            "core and service JSON/Search enabled; core fixed-clock/persistence"
        } else {
            "both core and service JSON/Search disabled; core fixed-clock/persistence"
        },
        "clock": "normal shared clock correspondence in each process; no injected/frozen clock",
        "durability": if args.mode == "sync" {
            "PersistentStore<true> + EmbeddedCommands::sync; explicit checkpoint before handoff"
        } else {
            "PersistentStore<false> + EmbeddedCommands::write; explicit checkpoint before handoff"
        },
    }))?;
    let original = if args.phase == "seed" {
        if args.store.exists() && fs::read_dir(&args.store)?.next().transpose()?.is_some() {
            return Err(invalid("seed refuses a nonempty existing store directory"));
        }
        None
    } else {
        if !args.store.is_dir() {
            return Err(invalid("handoff requires the existing store directory"));
        }
        Some(Manifest::read(&args.evidence, "seed", &args.mode)?)
    };
    let deadline = match &original {
        Some(manifest) => manifest.deadline,
        None => now_ms()?
            .checked_add(DEADLINE_AHEAD_MS)
            .ok_or_else(|| invalid("absolute fixture deadline overflow"))?,
    };
    log.check(
        "fixture-deadline-has-not-elapsed",
        now_ms()? < deadline,
        json!({"deadline_unix_ms": deadline, "comparison": "strict, zero tolerance"}),
    )?;
    // All store/runtime resources survive phase_ack/newline. The external
    // runner is responsible for waiting for exit before starting the next phase.
    if args.mode == "write" {
        let store = PersistentStore::<false>::open_with_shards(&args.store, SHARDS)?;
        let runtime = EmbeddedCommands::write(&store);
        let result = exercise(args, log, &store, &runtime, original.as_ref(), deadline);
        if result.is_err() {
            let _ = capture(log, "failure-state-before-normal-store-drop", &store);
        }
        drop(runtime);
        drop(store);
        result?;
    } else {
        let store = PersistentStore::<true>::open_with_shards(&args.store, SHARDS)?;
        let runtime = EmbeddedCommands::sync(&store);
        let result = exercise(args, log, &store, &runtime, original.as_ref(), deadline);
        if result.is_err() {
            let _ = capture(log, "failure-state-before-normal-store-drop", &store);
        }
        drop(runtime);
        drop(store);
        result?;
    }
    log.record(json!({"event": "done", "verified": true, "store_closed": true}))?;
    log.file.sync_all()
}

fn main() {
    let result = arguments().and_then(|args| {
        let mut log = Log::open(&args.evidence, &args.phase, &args.mode)?;
        let result = run(&args, &mut log);
        if let Err(error) = &result {
            let _ = log.record(json!({
                "event": "error", "verified": false,
                "io_error_kind": format!("{:?}", error.kind()), "io_error": error.to_string(),
                "artifacts_preserved": true,
            }));
            let _ = log.file.sync_all();
        }
        result
    });
    if let Err(error) = result {
        let value = json!({
            "event": "failed", "verified": false,
            "io_error_kind": format!("{:?}", error.kind()), "io_error": error.to_string(),
            "artifacts_preserved": true,
        });
        let _ = emit(&value);
        eprintln!("{value}");
        std::process::exit(1);
    }
}

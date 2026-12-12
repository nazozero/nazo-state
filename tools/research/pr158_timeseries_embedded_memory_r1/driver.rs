//! Fixed remote Memory TimeSeries contract through public embedded APIs.
//! The harness uses std; its engine and RESP codec are the original product crates.
use nazo_state::ByteStore;
use nazo_state_server::{
    EmbeddedCommands, EmbeddedConnection,
    resp_codec::{self, Frame, Limits, RespVersion},
};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CALLS: usize = 1024;
const SERIES: usize = 128;
const SAMPLES: usize = 128;
const PASSWORD: &[u8] = b"timeseries-diagnostic-transport";
const QUERY: &[&[u8]] = &[
    b"TS.MRANGE",
    b"-",
    b"+",
    b"COUNT",
    b"128",
    b"WITHLABELS",
    b"FILTER",
    b"suite=fair",
];

#[derive(Clone, Copy)]
enum Api {
    Command,
    Request,
}

impl Api {
    fn name(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Request => "request",
        }
    }
    fn invoke(
        self,
        connection: &mut EmbeddedConnection<'_, '_>,
        argv: &[&[u8]],
        encoded: &[u8],
    ) -> io::Result<Vec<u8>> {
        match self {
            Self::Command => connection.command(argv),
            Self::Request => connection.request(encoded),
        }
    }
    fn setup(
        self,
        connection: &mut EmbeddedConnection<'_, '_>,
        argv: &[&[u8]],
    ) -> io::Result<Vec<u8>> {
        self.invoke(connection, argv, &encode(argv))
    }
}

fn require(condition: bool, message: &str) -> io::Result<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

fn ns(origin: Instant) -> u64 {
    u64::try_from(origin.elapsed().as_nanos()).expect("300 second interval fits u64")
}

fn deadline(origin: Instant) -> io::Result<()> {
    require(
        origin.elapsed() < Duration::from_secs(300),
        "fixed 300 second cell deadline exceeded",
    )
}

fn encode(argv: &[&[u8]]) -> Vec<u8> {
    let mut wire = format!("*{}\r\n", argv.len()).into_bytes();
    for part in argv {
        write!(&mut wire, "${}\r\n", part.len()).expect("Vec write");
        wire.extend_from_slice(part);
        wire.extend_from_slice(b"\r\n");
    }
    wire
}

fn decoded(wire: &[u8]) -> io::Result<Frame<'_>> {
    let (frame, consumed) = resp_codec::decode(wire, RespVersion::Resp2, Limits::default())
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::other("incomplete RESP reply"))?;
    require(consumed == wire.len(), "extra bytes after one reply")?;
    Ok(frame)
}

fn array<'a, 'b>(frame: &'a Frame<'b>) -> io::Result<&'a [Frame<'b>]> {
    match frame {
        Frame::Array(items) => Ok(items),
        _ => Err(io::Error::other("expected RESP2 array")),
    }
}

fn bulk<'a>(frame: &Frame<'a>) -> io::Result<&'a [u8]> {
    match frame {
        Frame::Bulk(value) => Ok(value),
        _ => Err(io::Error::other("expected RESP2 bulk")),
    }
}

struct Wire(TcpStream);

impl Wire {
    fn connect(port: u16) -> io::Result<Self> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        Ok(Self(stream))
    }
    fn request(&mut self, argv: &[&[u8]]) -> io::Result<Vec<u8>> {
        self.0.write_all(&encode(argv))?;
        let mut wire = Vec::new();
        let mut decoder = resp_codec::Decoder::default();
        loop {
            let complete = decoder
                .decode(&wire, RespVersion::Resp2, Limits::default())
                .map_err(io::Error::other)?
                .map(|(_, count)| count);
            if let Some(count) = complete {
                require(
                    count == wire.len(),
                    "peer returned unexpected trailing frame",
                )?;
                return Ok(wire);
            }
            let mut buffer = [0; 65536];
            let count = self.0.read(&mut buffer)?;
            require(count > 0, "peer closed before a complete reply")?;
            wire.extend_from_slice(&buffer[..count]);
            require(
                wire.len() <= Limits::default().max_frame,
                "peer reply exceeds normal RESP limit",
            )?;
        }
    }
    fn exact(&mut self, argv: &[&[u8]], expected: &[u8]) -> io::Result<()> {
        require(
            self.request(argv)? == expected,
            "peer setup/final exact response",
        )
    }
}

fn topology<'a>(own: &'a [u8], address: &'a [u8]) -> Vec<&'a [u8]> {
    vec![
        b"TIMESERIES.CLUSTERSET",
        b"HASHFUNC",
        b"CRC16",
        b"NUMSLOTS",
        b"16384",
        b"MYID",
        own,
        b"RANGES",
        b"2",
        b"SHARD",
        b"a",
        b"SLOTRANGE",
        b"0",
        b"8191",
        b"ADDR",
        address,
        b"MASTER",
        b"SHARD",
        b"b",
        b"SLOTRANGE",
        b"8192",
        b"16383",
        b"ADDR",
        address,
        b"MASTER",
    ]
}

fn keys() -> io::Result<Vec<Vec<u8>>> {
    let keys: Vec<_> = include_str!("fixture-keys.txt")
        .lines()
        .map(|line| line.as_bytes().to_vec())
        .collect();
    require(
        keys.len() == SERIES && keys.windows(2).all(|pair| pair[0] < pair[1]),
        "fixed unique fixture key roster",
    )?;
    Ok(keys)
}

fn query_exact(wire: &[u8], keys: &[Vec<u8>], values: &[Vec<u8>]) -> io::Result<()> {
    let frame = decoded(wire)?;
    let rows = array(&frame)?;
    require(rows.len() == SERIES, "query series count")?;
    let mut seen = [false; SERIES];
    for frame in rows {
        let row = array(frame)?;
        require(row.len() == 3, "query row shape")?;
        let key = bulk(&row[0])?;
        let index = keys
            .binary_search_by(|expected| expected.as_slice().cmp(key))
            .map_err(|_| io::Error::other("unexpected TS key"))?;
        require(!seen[index], "duplicate TS row")?;
        seen[index] = true;
        let labels = array(&row[1])?;
        require(labels.len() == 1, "exact TS label count")?;
        let label = array(&labels[0])?;
        require(
            label.len() == 2 && bulk(&label[0])? == b"suite" && bulk(&label[1])? == b"fair",
            "exact TS label",
        )?;
        let samples = array(&row[2])?;
        require(samples.len() == SAMPLES, "exact TS sample count")?;
        for (number, frame) in samples.iter().enumerate() {
            let sample = array(frame)?;
            require(sample.len() == 2, "TS sample shape")?;
            require(
                sample[0] == Frame::Integer((1000 + number) as i64),
                "exact integer timestamp",
            )?;
            require(
                sample[1] == Frame::Simple(&values[number]),
                "exact RESP2 numeric value",
            )?;
        }
    }
    require(seen.into_iter().all(|present| present), "missing TS row")
}

fn fixture(
    peer: &mut Wire,
    keys: &[Vec<u8>],
    values: &[Vec<u8>],
    output: &Path,
    origin: Instant,
) -> io::Result<Vec<Vec<u8>>> {
    for key in keys {
        deadline(origin)?;
        peer.exact(
            &[b"TS.CREATE", key, b"LABELS", b"suite", b"fair"],
            b"+OK\r\n",
        )?;
        let mut args = vec![b"TS.MADD".to_vec()];
        for (number, value) in values.iter().enumerate() {
            args.extend([
                key.clone(),
                (1000 + number).to_string().into_bytes(),
                value.clone(),
            ]);
        }
        let refs: Vec<_> = args.iter().map(Vec::as_slice).collect();
        let reply = peer.request(&refs)?;
        let frame = decoded(&reply)?;
        let times = array(&frame)?;
        require(
            times.len() == SAMPLES
                && times
                    .iter()
                    .enumerate()
                    .all(|(n, value)| *value == Frame::Integer((1000 + n) as i64)),
            "TS.MADD timestamps",
        )?;
        peer.exact(&[b"PEXPIRE", key, b"600000"], b":1\r\n")?;
    }
    for n in 0..64 {
        peer.exact(
            &[b"SET", format!("fair:kv:{n:03}").as_bytes(), &[b'0'; 32]],
            b"+OK\r\n",
        )?;
    }
    peer.exact(&[b"SET", b"fair:pulse", b"0"], b"+OK\r\n")?;
    let local = peer.request(QUERY)?;
    fs::write(output.join("peer-local-preflight.resp"), &local)?;
    query_exact(&local, keys, values)?;
    let mut dumps = Vec::with_capacity(SERIES);
    for (n, key) in keys.iter().enumerate() {
        deadline(origin)?;
        let reply = peer.request(&[b"DUMP", key])?;
        require(!bulk(&decoded(&reply)?)?.is_empty(), "nonempty source DUMP")?;
        fs::write(output.join(format!("before-{n:03}.dump.resp")), &reply)?;
        dumps.push(reply);
    }
    peer.exact(&[b"CONFIG", b"SET", b"requirepass", PASSWORD], b"+OK\r\n")?;
    peer.exact(&[b"AUTH", PASSWORD], b"+OK\r\n")?;
    peer.exact(&[b"SELECT", b"0"], b"+OK\r\n")?;
    Ok(dumps)
}

fn barrier(name: &str, api: Api, origin: Instant) -> io::Result<()> {
    deadline(origin)?;
    println!(
        "{{\"phase\":\"{name}\",\"api\":\"{}\",\"elapsed_ns\":{},\"pid\":{}}}",
        api.name(),
        ns(origin),
        std::process::id()
    );
    io::stdout().flush()?;
    let mut line = String::new();
    require(
        io::stdin().read_line(&mut line)? > 0,
        "observer closed before barrier release",
    )?;
    deadline(origin)
}

struct Sample {
    sequence: usize,
    begin: u64,
    returned: u64,
    verified: u64,
    bytes: usize,
    exact: bool,
}

fn write_samples(output: &Path, rows: &[Sample]) -> io::Result<()> {
    let mut file = BufWriter::new(File::create(output.join("calls.csv"))?);
    writeln!(
        file,
        "sequence,begin_ns,api_return_ns,verified_ns,reply_bytes,exact"
    )?;
    for row in rows {
        writeln!(
            file,
            "{},{},{},{},{},{}",
            row.sequence,
            row.begin,
            row.returned,
            row.verified,
            row.bytes,
            u8::from(row.exact)
        )?;
    }
    file.flush()
}

fn workload(api: Api, port: u16, output: &Path, origin: Instant) -> io::Result<()> {
    require(
        !cfg!(debug_assertions),
        "driver must use the normal release link flags",
    )?;
    let keys = keys()?;
    let values: Vec<_> = (1..=SAMPLES).map(|n| n.to_string().into_bytes()).collect();
    let mut peer = Wire::connect(port)?;
    let dumps = fixture(&mut peer, &keys, &values, output, origin)?;
    let address = format!(
        "{}@127.0.0.1:{port}",
        std::str::from_utf8(PASSWORD).expect("ASCII fixture password")
    );
    peer.exact(&topology(b"b", address.as_bytes()), b"+OK\r\n")?;
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    for argv in [
        vec![b"CONFIG".as_slice(), b"SET", b"requirepass", PASSWORD],
        vec![b"AUTH".as_slice(), PASSWORD],
        vec![b"SELECT".as_slice(), b"0"],
    ] {
        require(
            api.setup(&mut connection, &argv)? == b"+OK\r\n",
            "embedded setup exact reply",
        )?;
    }
    require(
        api.setup(&mut connection, QUERY)? == b"*0\r\n",
        "embedded local TS starts empty",
    )?;
    require(
        api.setup(&mut connection, &topology(b"a", address.as_bytes()))? == b"+OK\r\n",
        "embedded explicit topology",
    )?;
    let query_wire = encode(QUERY);
    let preflight = api.invoke(&mut connection, QUERY, &query_wire)?;
    fs::write(output.join("embedded-preflight.resp"), &preflight)?;
    query_exact(&preflight, &keys, &values)?;
    drop(preflight);
    let mut samples = Vec::with_capacity(CALLS);
    barrier("ready", api, origin)?;
    let measured_begin = ns(origin);
    let result = (|| -> io::Result<()> {
        for sequence in 0..CALLS {
            deadline(origin)?;
            let begin = ns(origin);
            let reply = api.invoke(&mut connection, QUERY, &query_wire);
            let returned = ns(origin);
            match reply {
                Ok(reply) => {
                    let checked = query_exact(&reply, &keys, &values);
                    let bytes = reply.len();
                    if checked.is_err() {
                        fs::write(output.join("failed-query.resp"), &reply)?;
                    }
                    drop(reply);
                    samples.push(Sample {
                        sequence,
                        begin,
                        returned,
                        verified: ns(origin),
                        bytes,
                        exact: checked.is_ok(),
                    });
                    checked?;
                }
                Err(error) => {
                    samples.push(Sample {
                        sequence,
                        begin,
                        returned,
                        verified: ns(origin),
                        bytes: 0,
                        exact: false,
                    });
                    return Err(error);
                }
            }
            deadline(origin)?;
        }
        Ok(())
    })();
    let measured_end = ns(origin);
    write_samples(output, &samples)?;
    fs::write(
        output.join("measurement.json"),
        format!(
            "{{\"api\":\"{}\",\"calls_expected\":1024,\"calls_recorded\":{},\"begin_ns\":{measured_begin},\"end_ns\":{measured_end},\"all_exact\":{},\"debug_assertions\":false}}\n",
            api.name(),
            samples.len(),
            samples.len() == CALLS && samples.iter().all(|row| row.exact)
        ),
    )?;
    result?;
    require(
        samples.len() == CALLS && samples.iter().all(|row| row.exact),
        "1024 complete exact calls required",
    )?;
    barrier("measured", api, origin)?;
    let mut ttls = BufWriter::new(File::create(output.join("final-pttl.csv"))?);
    writeln!(ttls, "key_index,pttl_ms")?;
    for (n, key) in keys.iter().enumerate() {
        deadline(origin)?;
        let reply = peer.request(&[b"DUMP", key])?;
        fs::write(output.join(format!("after-{n:03}.dump.resp")), &reply)?;
        require(reply == dumps[n], "query changed source DUMP")?;
        let ttl = peer.request(&[b"PTTL", key])?;
        let Frame::Integer(ttl) = decoded(&ttl)? else {
            return Err(io::Error::other("PTTL integer reply"));
        };
        require(
            ttl > 0 && ttl <= 600000,
            "original long fixture TTL remains valid",
        )?;
        writeln!(ttls, "{n},{ttl}")?;
    }
    ttls.flush()?;
    for n in 0..64 {
        let reply = peer.request(&[b"GET", format!("fair:kv:{n:03}").as_bytes()])?;
        require(
            bulk(&decoded(&reply)?)? == [b'0'; 32],
            "unchanged peer KV fixture",
        )?;
    }
    peer.exact(&[b"GET", b"fair:pulse"], b"$1\r\n0\r\n")?;
    peer.exact(&[b"PING"], b"+PONG\r\n")?;
    require(
        api.setup(&mut connection, &[b"DBSIZE"])? == b":0\r\n",
        "embedded coordinator remains empty",
    )?;
    require(
        api.setup(&mut connection, &[b"PING"])? == b"+PONG\r\n",
        "embedded final PING",
    )?;
    drop(connection);
    drop(runtime);
    drop(store);
    drop(peer);
    deadline(origin)?;
    fs::write(
        output.join("complete.json"),
        format!(
            "{{\"complete\":true,\"api\":\"{}\",\"calls\":1024,\"series\":128,\"samples_per_series\":128,\"final_state_verified\":true,\"runtime_dropped\":true,\"elapsed_ns\":{}}}\n",
            api.name(),
            ns(origin)
        ),
    )?;
    println!(
        "{{\"phase\":\"finished\",\"complete\":true,\"api\":\"{}\",\"calls\":1024}}",
        api.name()
    );
    io::stdout().flush()
}

fn main() -> io::Result<()> {
    let origin = Instant::now();
    let args: Vec<_> = std::env::args().collect();
    require(
        args.len() == 4,
        "usage: embedded-ts-driver command|request OWNED_PEER_PORT FRESH_OUTPUT",
    )?;
    let api = match args[1].as_str() {
        "command" => Api::Command,
        "request" => Api::Request,
        _ => {
            return Err(io::Error::other(
                "only public command/request are supported",
            ));
        }
    };
    let port: u16 = args[2].parse().map_err(io::Error::other)?;
    require(port != 0, "owned peer port must be nonzero")?;
    let output = PathBuf::from(&args[3]);
    fs::create_dir(&output)?;
    fs::write(
        output.join("started.json"),
        format!(
            "{{\"pid\":{},\"api\":\"{}\",\"peer_port\":{port},\"start_unix_ns\":{},\"cell_deadline_seconds\":300,\"calls\":1024,\"database\":0,\"store_shards\":4}}\n",
            std::process::id(),
            api.name(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos()
        ),
    )?;
    let result = workload(api, port, &output, origin);
    if let Err(error) = &result {
        fs::write(output.join("failure.txt"), format!("{error:?}\n"))?;
    }
    result
}

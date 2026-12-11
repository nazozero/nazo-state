//! JSON selection, complete Native reads, and an unchanged mutation-path control.
//! Expected selections and update targets come from the fixture construction,
//! never from a JSONPath evaluation. Verification remains inside each timing.
use nazo_state::{
    ByteStore,
    native::{DocumentPath, JsonSetMode, Native},
};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};

const KEY: &[u8] = b"json-driver-document";

fn mismatch(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn barrier(value: Value) -> io::Result<()> {
    println!("{value}");
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

struct Histogram {
    bins: Vec<u64>,
    count: u64,
}

impl Histogram {
    fn new() -> Self {
        let mut bins = vec![0; 64 * 1024];
        // Touch the fixed histogram before the external memory/CPU baseline.
        for bin in &mut bins {
            *bin = std::hint::black_box(0);
        }
        Self { bins, count: 0 }
    }

    fn add(&mut self, ns: u64) {
        let shift = (u64::BITS - ns.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (ns >> shift) as usize] += 1;
        self.count += 1;
    }

    fn upper(index: usize) -> u64 {
        let shift = (index / 1024).saturating_sub(1);
        let base = (index - shift * 1024) as u64;
        (base << shift) | ((1_u64 << shift) - 1)
    }

    fn p99(&self) -> u64 {
        let mut rank = (self.count * 99).div_ceil(100);
        for (index, &count) in self.bins.iter().enumerate() {
            if rank <= count {
                return Self::upper(index);
            }
            rank -= count;
        }
        unreachable!()
    }

    fn raw(&self) -> Vec<(usize, u64)> {
        self.bins
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count != 0)
            .collect()
    }
}

#[derive(Clone, Copy)]
enum Leaf {
    Value,
    Deep,
    Slot(usize),
    Escaped,
}

#[derive(Clone, Copy)]
struct Target {
    row: usize,
    leaf: Leaf,
}

impl Target {
    fn initial(self) -> Value {
        let row = self.row as u64;
        Value::from(match self.leaf {
            Leaf::Value => row * 7 + 3,
            Leaf::Deep => row * 11 + 5,
            Leaf::Slot(slot) => row + slot as u64,
            Leaf::Escaped => row * 13 + 9,
        })
    }

    fn assign(self, document: &mut Value, number: u64) {
        let row = &mut document["records"][self.row];
        let field = match self.leaf {
            Leaf::Value => &mut row["value"],
            Leaf::Deep => &mut row["deep"]["inner"]["leaf"],
            Leaf::Slot(slot) => &mut row["slots"][slot],
            Leaf::Escaped => &mut row["a/b~雪"],
        };
        *field = Value::from(number);
    }
}

struct Selection {
    source: Vec<u8>,
    path: DocumentPath,
    targets: Vec<Target>,
    expected: Vec<Value>,
    wire: Vec<u8>,
}

fn fixture(rows: usize) -> io::Result<(Value, Vec<Selection>)> {
    let document = json!({
        "records": (0..rows).map(|row| {
            let row = row as u64;
            json!({
                "id": row,
                "group": row % 4,
                "value": row * 7 + 3,
                "deep": {"inner": {"leaf": row * 11 + 5}},
                "slots": [row, row + 1, row + 2],
                "a/b~雪": row * 13 + 9,
                "untouched": "stored source remains part of every complete read and write"
            })
        }).collect::<Vec<_>>()
    });
    let targets = |indices: Vec<usize>, leaf| {
        indices
            .into_iter()
            .map(|row| Target { row, leaf })
            .collect::<Vec<_>>()
    };
    let descriptions = [
        ("$.records[0].deep.inner.leaf", targets(vec![0], Leaf::Deep)),
        (
            "$.records[*].value",
            targets((0..rows).collect(), Leaf::Value),
        ),
        (
            "$.records[?@.group == 1].deep.inner.leaf",
            targets((0..rows).filter(|row| row % 4 == 1).collect(), Leaf::Deep),
        ),
        ("$.records[-1].value", targets(vec![rows - 1], Leaf::Value)),
        (
            "$.records[0,-1].slots[1]",
            targets(vec![0, rows - 1], Leaf::Slot(1)),
        ),
        (
            "$.records[1::3].slots[2]",
            targets((1..rows).step_by(3).collect(), Leaf::Slot(2)),
        ),
        (
            "$.records[*]['a/b~雪']",
            targets((0..rows).collect(), Leaf::Escaped),
        ),
        ("$..leaf", targets((0..rows).collect(), Leaf::Deep)),
    ];
    let mut selections = Vec::with_capacity(descriptions.len());
    for (source, targets) in descriptions {
        let expected: Vec<_> = targets.iter().map(|target| target.initial()).collect();
        selections.push(Selection {
            source: source.as_bytes().to_vec(),
            path: DocumentPath::parse(source.as_bytes())?,
            wire: serde_json::to_vec(&expected)?,
            targets,
            expected,
        });
    }
    Ok((document, selections))
}

fn bench(
    mode: &str,
    rows: usize,
    millis: u64,
    selections: &[Selection],
    phases: usize,
    prepared_bytes: usize,
    mut operation: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<()> {
    let cycle = selections.len() * phases;
    // Every path and value phase is verified before any measured work.
    for _ in 0..8 {
        for query in 0..cycle {
            operation(query)?;
        }
    }
    let mut histogram = Histogram::new();
    barrier(json!({
        "event": "ready", "mode": mode, "rows": rows,
        "paths": selections.iter().map(|selection| std::str::from_utf8(&selection.source).unwrap()).collect::<Vec<_>>(),
        "selected_counts": selections.iter().map(|selection| selection.targets.len()).collect::<Vec<_>>(),
        "cycle_operations": cycle, "value_phases": phases,
        "preflight_verified_ops": cycle * 8,
        "prepared_serialized_bytes": prepared_bytes,
        "histogram_bins": histogram.bins.len(),
        "verification": if mode == "write" { "json_set reply and complete json_read root bytes" }
                        else if mode == "read" { "complete json_get_paths_raw reply bytes" }
                        else { "all selected logical values and their order" }
    }))?;
    let duration = Duration::from_millis(millis);
    let started = Instant::now();
    let mut ops = 0u64;
    loop {
        for query in 0..cycle {
            let one = Instant::now();
            operation(std::hint::black_box(query))?;
            histogram.add(one.elapsed().as_nanos() as u64);
            ops += 1;
        }
        // End on a complete cycle, so paths and mutation phases stay balanced.
        if started.elapsed() >= duration {
            break;
        }
    }
    let elapsed_ns = started.elapsed().as_nanos() as u64;
    // Reporting is outside wall timing. External process CPU samples taken at
    // this barrier include the bounded histogram serialization/reporting cost.
    barrier(json!({
        "event": "measured", "mode": mode, "rows": rows,
        "ops": ops, "elapsed_ns": elapsed_ns,
        "p99_ns": histogram.p99(), "histogram": histogram.raw(),
        "latency_unit": "one verified operation", "histogram_values": "bin_index,count",
        "cycle_operations": cycle, "verified": true
    }))?;
    for query in 0..cycle {
        operation(query)?;
    }
    println!("{}", json!({"event": "done", "verified": true}));
    Ok(())
}

fn select(rows: usize, millis: u64, document: Value, selections: Vec<Selection>) -> io::Result<()> {
    let prepared_bytes = selections
        .iter()
        .map(|selection| selection.wire.len())
        .sum();
    bench(
        "select",
        rows,
        millis,
        &selections,
        1,
        prepared_bytes,
        |query| {
            let selection = &selections[query];
            let actual = selection.path.matches(std::hint::black_box(&document))?;
            if actual.len() != selection.expected.len()
                || actual
                    .iter()
                    .zip(&selection.expected)
                    .any(|(actual, expected)| *actual != expected)
            {
                return Err(mismatch(format!(
                    "selection mismatch for {}",
                    String::from_utf8_lossy(&selection.source)
                )));
            }
            Ok(())
        },
    )
}

fn read(rows: usize, millis: u64, document: Value, selections: Vec<Selection>) -> io::Result<()> {
    let store = ByteStore::new(16);
    let native = Native::new(&store);
    let encoded = serde_json::to_vec(&document)?;
    native.json_set(KEY, &DocumentPath::parse(b"$")?, &encoded, JsonSetMode::Set)?;
    let prepared_bytes = encoded.len()
        + selections
            .iter()
            .map(|selection| selection.wire.len())
            .sum::<usize>();
    bench(
        "read",
        rows,
        millis,
        &selections,
        1,
        prepared_bytes,
        |query| {
            let selection = &selections[query];
            let actual = native
                .json_get_paths_raw(KEY, &[std::hint::black_box(selection.source.as_slice())])?;
            if actual.as_deref() != Some(selection.wire.as_slice()) {
                return Err(mismatch(format!(
                    "native read mismatch for {}",
                    String::from_utf8_lossy(&selection.source)
                )));
            }
            Ok(())
        },
    )
}

struct Mutation {
    selection: usize,
    input: Vec<u8>,
    root: Vec<u8>,
    changed: bool,
}

fn write(
    rows: usize,
    millis: u64,
    mut document: Value,
    selections: Vec<Selection>,
) -> io::Result<()> {
    let number = |phase: usize, query: usize| 1_000_000 + phase as u64 * 10_000 + query as u64;
    for (query, selection) in selections.iter().enumerate() {
        for target in &selection.targets {
            target.assign(&mut document, number(0, query));
        }
    }
    let initial = serde_json::to_vec(&document)?;
    let mut mutations = Vec::with_capacity(selections.len() * 2);
    for phase in [1, 0] {
        for (query, selection) in selections.iter().enumerate() {
            let value = number(phase, query);
            for target in &selection.targets {
                target.assign(&mut document, value);
            }
            mutations.push(Mutation {
                selection: query,
                input: value.to_string().into_bytes(),
                root: serde_json::to_vec(&document)?,
                changed: !selection.targets.is_empty(),
            });
        }
    }
    assert_eq!(
        serde_json::to_vec(&document)?,
        initial,
        "mutation oracle must form a closed two-phase cycle"
    );
    let store = ByteStore::new(16);
    let native = Native::new(&store);
    native.json_set(KEY, &DocumentPath::parse(b"$")?, &initial, JsonSetMode::Set)?;
    let prepared_bytes = initial.len()
        + mutations
            .iter()
            .map(|mutation| mutation.input.len() + mutation.root.len())
            .sum::<usize>();
    bench(
        "write",
        rows,
        millis,
        &selections,
        2,
        prepared_bytes,
        |query| {
            let mutation = &mutations[query];
            let selection = &selections[mutation.selection];
            // XX permits legitimately empty filters/slices for very small fixtures.
            // Targets that exist alternate distinct integer values every cycle.
            let changed =
                native.json_set(KEY, &selection.path, &mutation.input, JsonSetMode::Xx)?;
            if changed != mutation.changed {
                return Err(mismatch(format!(
                    "mutation reply mismatch for {}",
                    String::from_utf8_lossy(&selection.source)
                )));
            }
            // Borrow the encoded root: verification does not call the optimized
            // JSONPath read path and therefore remains an independent write control.
            if !native.json_read(KEY, |raw| raw == Some(mutation.root.as_slice()))? {
                return Err(mismatch(format!(
                    "complete mutation state mismatch for {}",
                    String::from_utf8_lossy(&selection.source)
                )));
            }
            Ok(())
        },
    )
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "json_driver select|read|write rows duration_ms",
        ));
    }
    let rows: usize = args[2]
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let millis: u64 = args[3]
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    if rows == 0 || rows as u128 > (u64::MAX as u128 - 9) / 13 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "rows must be positive and fit the integer fixture",
        ));
    }
    let (document, selections) = fixture(rows)?;
    match args[1].as_str() {
        "select" => select(rows, millis, document, selections),
        "read" => read(rows, millis, document, selections),
        "write" => write(rows, millis, document, selections),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected select, read, or write",
        )),
    }
}

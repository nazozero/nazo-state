//! Restricted shared-lifetime experiment. One JSON document per invocation.
//! All times are whole phases; no clock is sampled inside an operation loop.

use spacetime_prototype::cohort::{
    CohortMetrics, DomainStore, MaterializedDomain, Member, SharedDomain,
};
use spacetime_prototype::singleton::SingletonDomain;
use std::error::Error;
use std::fmt::Write;
use std::hint::black_box;
use std::time::Instant;

const INITIAL_DEADLINE: u64 = 1_000_000;
const OBSERVATION_TIME: u64 = 100;
const VALUE_MASK: u64 = 0x5354_4154_4556_414c;

#[derive(Clone, Copy)]
enum Engine {
    Both,
    Shared,
    Materialized,
    Singleton,
}

struct Args {
    n: usize,
    groups: usize,
    reads: usize,
    renews: usize,
    seed: u64,
    trial: u64,
    shared_first: bool,
    engine: Engine,
}

fn parse_args() -> Result<Args, Box<dyn Error>> {
    let mut result = Args {
        n: 65_536,
        groups: 256,
        reads: 500_000,
        renews: 2_000,
        seed: 1,
        trial: 0,
        shared_first: true,
        engine: Engine::Both,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--n" => result.n = value.parse()?,
            "--groups" => result.groups = value.parse()?,
            "--reads" => result.reads = value.parse()?,
            "--renews" => result.renews = value.parse()?,
            "--seed" => result.seed = value.parse()?,
            "--trial" => result.trial = value.parse()?,
            "--engine" => {
                result.engine = match value.as_str() {
                    "both" => Engine::Both,
                    "shared" => Engine::Shared,
                    "materialized" => Engine::Materialized,
                    "singleton" => Engine::Singleton,
                    _ => {
                        return Err("engine must be shared, materialized, singleton or both".into());
                    }
                }
            }
            "--order" => {
                result.shared_first = match value.as_str() {
                    "shared-first" => true,
                    "materialized-first" => false,
                    _ => return Err("order must be shared-first or materialized-first".into()),
                }
            }
            _ => return Err(format!("unknown argument {flag}").into()),
        }
    }
    if result.n == 0 || result.groups == 0 || result.reads == 0 || result.renews == 0 {
        return Err("n, groups, reads and renews must be nonzero".into());
    }
    Ok(result)
}

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

struct Workload {
    members: Vec<Member>,
    read_keys: Vec<u64>,
    renewals: Vec<(usize, u64)>,
    final_deadlines: Vec<u64>,
}

fn workload(args: &Args) -> Result<Workload, Box<dyn Error>> {
    let members: Vec<_> = (0..args.n)
        .map(|index| {
            // Multiplication by an odd integer is a permutation of u64, so
            // arbitrary-looking keys remain distinct without a deduplication pass.
            let key = (index as u64)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                .wrapping_add(args.seed);
            Member {
                key,
                value: key ^ VALUE_MASK,
                // Give both engines the same contiguous group layout, so the
                // materialized update baseline can write neighboring records.
                group: (index as u128 * args.groups as u128 / args.n as u128) as usize,
            }
        })
        .collect();
    let mut state = args.seed.wrapping_add(0xa076_1d64_78bd_642f) | 1;
    let read_keys = (0..args.reads)
        .map(|_| members[(random(&mut state) as usize) % members.len()].key)
        .collect();
    let mut final_deadlines = vec![INITIAL_DEADLINE; args.groups];
    let mut renewals = Vec::with_capacity(args.renews);
    for operation in 0..args.renews {
        let group = (random(&mut state) as usize) % args.groups;
        let deadline = INITIAL_DEADLINE
            .checked_add(operation as u64 + 1)
            .ok_or("renewal schedule exceeds logical timestamp range")?;
        renewals.push((group, deadline));
        final_deadlines[group] = deadline;
    }
    Ok(Workload {
        members,
        read_keys,
        renewals,
        final_deadlines,
    })
}

struct Run {
    name: &'static str,
    setup_ns: u128,
    read_ns: u128,
    renew_ns: u128,
    invalidate_ns: u128,
    checksum: u64,
    reads: usize,
    renews: usize,
    invalidations: usize,
    setup: CohortMetrics,
    renewal: CohortMetrics,
    invalidation: CohortMetrics,
}

fn run<S: DomainStore>(
    name: &'static str,
    factory: impl FnOnce() -> S,
    args: &Args,
    workload: &Workload,
) -> Run {
    let start = Instant::now();
    let mut store = factory();
    let setup_ns = start.elapsed().as_nanos();
    let setup = store.metrics();
    assert_eq!(store.resident_len(), args.n);
    // Identical explicit warmup. It is outside all measured operation phases.
    for &key in workload.read_keys.iter().take(10_000) {
        black_box(store.get(black_box(key), OBSERVATION_TIME));
    }
    let mut checksum = 0u64;
    let start = Instant::now();
    for &key in &workload.read_keys {
        let value = store.get(black_box(key), OBSERVATION_TIME).unwrap();
        checksum = checksum.wrapping_add(*black_box(value));
    }
    let read_ns = start.elapsed().as_nanos();
    black_box(checksum);

    store.reset_metrics();
    let mut succeeded = 0;
    let start = Instant::now();
    for &(group, deadline) in &workload.renewals {
        succeeded += usize::from(black_box(store.renew(
            group,
            Some(deadline),
            OBSERVATION_TIME,
        )));
    }
    let renew_ns = start.elapsed().as_nanos();
    assert_eq!(succeeded, workload.renewals.len());
    let renewal = store.metrics();
    // Verify every member at both sides of its exact final boundary. These
    // reads are intentionally outside the timed phase and exercise its output.
    for member in &workload.members {
        let deadline = workload.final_deadlines[member.group];
        assert_eq!(store.get(member.key, deadline - 1), Some(&member.value));
        assert_eq!(store.get(member.key, deadline), None);
    }

    store.reset_metrics();
    let start = Instant::now();
    for group in 0..args.groups {
        black_box(store.invalidate(group)).unwrap();
    }
    let invalidate_ns = start.elapsed().as_nanos();
    let invalidation = store.metrics();
    for group in 0..args.groups {
        assert_eq!(store.generation(group), 1);
        assert!(store.renew(group, None, OBSERVATION_TIME));
    }
    for member in &workload.members {
        assert_eq!(store.get(member.key, OBSERVATION_TIME), None);
        assert_eq!(store.get(member.key, u64::MAX), None);
    }
    assert_eq!(
        store.resident_len(),
        args.n,
        "logical invalidation must not imply physical freeing"
    );

    Run {
        name,
        setup_ns,
        read_ns,
        renew_ns,
        invalidate_ns,
        checksum,
        reads: workload.read_keys.len(),
        renews: succeeded,
        invalidations: args.groups,
        setup,
        renewal,
        invalidation,
    }
}

fn run_json(run: &Run) -> String {
    let mut output = String::new();
    write!(output,
        "{{\"name\":\"{}\",\"setup_ns\":{},\"read_ns\":{},\"renew_ns\":{},\"invalidate_ns\":{},\"read_ops\":{},\"renew_ops\":{},\"invalidate_ops\":{},\"checksum\":\"{}\",",
        run.name, run.setup_ns, run.read_ns, run.renew_ns, run.invalidate_ns,
        run.reads, run.renews, run.invalidations, run.checksum).unwrap();
    write!(output,
        "\"resident_records_after_invalidation\":{},\"group_indirections_per_record_hit\":{},\"key_index_capacity\":{},\"record_allocation_bytes\":{},\"group_allocation_bytes\":{},\"reverse_index_allocation_bytes\":{},",
        run.invalidation.resident_records, run.setup.group_indirections_per_record_hit,
        run.setup.key_index_capacity, run.setup.record_allocation_bytes,
        run.setup.group_allocation_bytes, run.setup.reverse_index_allocation_bytes).unwrap();
    write!(output,
        "\"renew_member_writes\":{},\"renew_member_visits\":{},\"renew_group_writes\":{},\"invalidate_member_writes\":{},\"invalidate_member_visits\":{},\"invalidate_group_writes\":{},\"boundary_and_no_revival_checks\":true}}",
        run.renewal.member_writes, run.renewal.member_visits, run.renewal.group_writes,
        run.invalidation.member_writes, run.invalidation.member_visits,
        run.invalidation.group_writes).unwrap();
    output
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args()?;
    let start = Instant::now();
    let workload = workload(&args)?;
    let workload_setup_ns = start.elapsed().as_nanos();
    let shared = || {
        run(
            "shared",
            || SharedDomain::new(&workload.members, args.groups, Some(INITIAL_DEADLINE)),
            &args,
            &workload,
        )
    };
    let materialized = || {
        run(
            "materialized",
            || MaterializedDomain::new(&workload.members, args.groups, Some(INITIAL_DEADLINE)),
            &args,
            &workload,
        )
    };
    let runs = match args.engine {
        Engine::Singleton => vec![run(
            "singleton",
            || SingletonDomain::new(&workload.members, args.groups, Some(INITIAL_DEADLINE)),
            &args,
            &workload,
        )],
        Engine::Shared => vec![shared()],
        Engine::Materialized => vec![materialized()],
        Engine::Both if args.shared_first => vec![shared(), materialized()],
        Engine::Both => vec![materialized(), shared()],
    };
    let expected_checksum = workload
        .read_keys
        .iter()
        .fold(0u64, |sum, key| sum.wrapping_add(key ^ VALUE_MASK));
    for run in &runs {
        assert_eq!(run.checksum, expected_checksum);
        assert_eq!(run.reads, args.reads);
        assert_eq!(run.renews, args.renews);
    }
    let order = match args.engine {
        Engine::Shared => "shared",
        Engine::Materialized => "materialized",
        Engine::Singleton => "singleton",
        Engine::Both if args.shared_first => "shared-first",
        Engine::Both => "materialized-first",
    };
    let runs_json = runs.iter().map(run_json).collect::<Vec<_>>().join(",");
    println!(
        "{{\"experiment\":\"fixed_membership_lifetime_domains\",\"n\":{},\"groups\":{},\"seed\":{},\"trial\":{},\"order\":\"{}\",\"workload_setup_ns\":{},\"warmup_reads\":{},\"equivalent_visible_results\":true,\"runs\":[{}]}}",
        args.n,
        args.groups,
        args.seed,
        args.trial,
        order,
        workload_setup_ns,
        args.reads.min(10_000),
        runs_json
    );
    Ok(())
}

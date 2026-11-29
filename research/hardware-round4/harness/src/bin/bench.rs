use nazo_round4_hardware::{
    Config, RunResult, calibration, json_string, layouts, nearest_rank, seals,
};

#[global_allocator]
static ALLOCATOR: nazo_round4_hardware::allocations::CountingAllocator =
    nazo_round4_hardware::allocations::CountingAllocator;

fn optional(value: Option<u64>) -> String {
    value.map_or_else(|| "null".into(), |v| v.to_string())
}
fn emit(case: &str, cfg: &Config, mut result: RunResult) {
    result.samples_ns.sort_unstable();
    let s = &result.samples_ns;
    let mut metrics = std::collections::BTreeMap::new();
    for (name, value) in result.metrics {
        assert!(
            metrics.insert(name, value).is_none(),
            "duplicate metric {name}"
        );
    }
    let software = metrics
        .iter()
        .map(|(k, v)| format!("{}:{v}", json_string(k)))
        .collect::<Vec<_>>()
        .join(",");
    let hardware = result.pmu.values.map_or_else(
        || "null".into(),
        |v| {
            format!(
                "{{{}}}",
                v.iter()
                    .map(|(k, v)| format!("{}:{v}", json_string(k)))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        },
    );
    let error = result
        .pmu
        .error
        .map_or_else(|| "null".into(), |v| json_string(&v));
    let rss = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|s| s.starts_with("VmHWM:"))
                .and_then(|s| s.split_whitespace().nth(1))
                .and_then(|s| s.parse::<u64>().ok())
        });
    println!(
        "{{\"schema_version\":1,\"case\":{},\"pass\":{},\"config\":{{\"n\":{},\"ops_per_worker\":{},\"threads\":{},\"key_bytes\":{},\"payload_bytes\":{},\"sample_every\":{},\"seed\":{},\"read_pct\":{}}},\"semantics\":{},\"operations\":{},\"elapsed_ns\":{},\"ns_per_op\":{},\"ops_per_second\":{},\"checksum\":{},\"latency\":{{\"kind\":\"closed_loop_service\",\"quantile_method\":\"nearest_rank\",\"samples\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{}}},\"software_work\":{{{}}},\"pmu\":{{\"scope\":\"calling_threads_user_space\",\"raw_counts\":{},\"enabled_ns\":{},\"running_ns\":{},\"error\":{},\"coherence_events\":null,\"tlb_events\":null}},\"peak_rss_kib\":{}}}",
        json_string(case),
        json_string(if cfg.census {
            "census"
        } else if cfg.sample_every == 0 {
            "throughput"
        } else {
            "latency"
        }),
        cfg.n,
        cfg.ops,
        cfg.threads,
        cfg.key_bytes,
        cfg.payload_bytes,
        cfg.sample_every,
        cfg.seed,
        cfg.read_pct,
        json_string(result.semantics),
        result.operations,
        result.elapsed_ns,
        result.elapsed_ns as f64 / result.operations as f64,
        result.operations as f64 * 1e9 / result.elapsed_ns.max(1) as f64,
        result.checksum,
        s.len(),
        optional(nearest_rank(s, 50, 100)),
        optional(nearest_rank(s, 95, 100)),
        optional(nearest_rank(s, 99, 100)),
        optional(nearest_rank(s, 999, 1000)),
        optional(s.last().copied()),
        software,
        hardware,
        optional(result.pmu.enabled_ns),
        optional(result.pmu.running_ns),
        error,
        optional(rss)
    );
}

fn main() {
    let mut cfg = Config::default();
    let mut case = String::from("cal-noop");
    let mut warmup_ops = 1024_usize;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--list" {
            for name in calibration::cases()
                .iter()
                .chain(layouts::cases())
                .chain(seals::cases())
            {
                println!("{name}");
            }
            return;
        }
        if arg == "--census" {
            cfg.census = true;
            continue;
        }
        let value = args
            .next()
            .unwrap_or_else(|| panic!("missing value for {arg}"));
        match arg.as_str() {
            "--case" => case = value,
            "--n" => cfg.n = value.parse().unwrap(),
            "--ops" => cfg.ops = value.parse().unwrap(),
            "--threads" => cfg.threads = value.parse().unwrap(),
            "--key-bytes" => cfg.key_bytes = value.parse().unwrap(),
            "--payload-bytes" => cfg.payload_bytes = value.parse().unwrap(),
            "--sample-every" => cfg.sample_every = value.parse().unwrap(),
            "--seed" => cfg.seed = value.parse().unwrap(),
            "--read-pct" => cfg.read_pct = value.parse().unwrap(),
            "--warmup-ops" => warmup_ops = value.parse().unwrap(),
            _ => panic!("unknown argument: {arg}"),
        }
    }
    assert!(cfg.n > 0 && cfg.ops > 0 && cfg.threads > 0 && cfg.read_pct <= 100);
    let run = |cfg: &Config| {
        if calibration::cases().contains(&case.as_str()) {
            calibration::run(&case, cfg)
        } else if layouts::cases().contains(&case.as_str()) {
            layouts::run(&case, cfg)
        } else if seals::cases().contains(&case.as_str()) {
            seals::run(&case, cfg)
        } else {
            panic!("unknown case {case}; use --list")
        }
    };
    let warm = warmup_ops.min(cfg.ops);
    if warm != 0 {
        let mut warm_cfg = cfg.clone();
        warm_cfg.ops = warm;
        warm_cfg.sample_every = 0;
        warm_cfg.census = false;
        std::hint::black_box(run(&warm_cfg));
    }
    let mut result = run(&cfg);
    result
        .metrics
        .push(("separate_fresh_state_warmup_ops_per_worker", warm as u64));
    emit(&case, &cfg, result);
}

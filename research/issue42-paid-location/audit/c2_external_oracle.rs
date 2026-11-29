//! Independent untimed C2 input/state oracle. No measured-engine imports.
//! One traversal supplies all three write policies; read and ttl_read coincide.
//! Build only after timing ends: rustc +1.100.0 --edition=2024 -O this-file.rs.
use std::fmt::Write;

const STEP: u64 = 0x9e3779b97f4a7c15;
const OFFSET: u64 = 0xcbf29ce484222325;
const PRIME: u64 = 0x100000001b3;

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

struct Stream(u64);
impl Stream {
    fn new(seed: u64) -> Self { Self(mix(seed)) }
    fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(STEP);
        mix(self.0)
    }
}

#[derive(Clone, Copy)]
struct Count {
    checksum: u64,
    reads: u64,
    writes: u64,
    trace: u64,
}
impl Default for Count {
    fn default() -> Self {
        Self { checksum: 0, reads: 0, writes: 0, trace: OFFSET }
    }
}

struct Input {
    keys: usize,
    width: usize,
    threads: usize,
    seed: u64,
    hot: bool,
    hot_keys: usize,
    measured: usize,
    warmup: usize,
}

fn fold(value: u64, item: u64) -> u64 { (value ^ item).wrapping_mul(PRIME) }

fn base_byte(index: usize, offset: usize) -> u8 {
    (index as u64)
        .wrapping_mul(131)
        .wrapping_add((index as u64) >> 8)
        .wrapping_add((offset as u64).wrapping_mul(17)) as u8
}

fn phase(input: &Input, operations: usize, offset: u64, written: &mut [Vec<u8>; 3])
    -> Vec<[Count; 3]>
{
    let mut workers = Vec::with_capacity(input.threads);
    for worker in 0..input.threads {
        let seed = input.seed.wrapping_add(offset).wrapping_add((worker as u64).wrapping_mul(STEP));
        let mut locations = Stream::new(seed);
        let mut choices = Stream::new(seed ^ 0x7265616477726974);
        let mut counts = [Count::default(); 3];
        for _ in 0..operations {
            let use_hot = input.hot && locations.draw() % 10 != 0;
            let range = if use_hot { input.hot_keys.min(input.keys) } else { input.keys };
            let index = (locations.draw() % range as u64) as usize;
            let mixed_write = choices.draw() & 1 == 1;
            let observed = input.width as u64
                + u64::from(base_byte(index, 0))
                + u64::from(base_byte(index, input.width - 1));
            for (kind, is_write) in [false, true, mixed_write].into_iter().enumerate() {
                let count = &mut counts[kind];
                count.trace = fold(fold(count.trace, index as u64), u64::from(is_write));
                if is_write {
                    count.writes += 1;
                    written[kind][index] = 1;
                } else {
                    count.reads += 1;
                    count.checksum = count.checksum.wrapping_add(observed);
                }
            }
        }
        workers.push(counts);
    }
    workers
}

fn shadow(workers: &[[Count; 3]], kind: usize, operations: usize) -> String {
    let mut text = String::from("{\"workers\":[");
    let mut total = 0_u64;
    for (worker, counts) in workers.iter().enumerate() {
        if worker != 0 { text.push(','); }
        let count = counts[kind];
        total = total.wrapping_add(count.checksum);
        write!(text,
            "{{\"worker\":{worker},\"expected_checksum\":{},\"reads\":{},\"writes\":{},\"trace_digest\":{},\"attempted\":{operations}}}",
            count.checksum, count.reads, count.writes, count.trace).unwrap();
    }
    write!(text, "],\"expected_checksum\":{total}}}").unwrap();
    text
}

fn final_state(input: &Input, written: &[u8]) -> String {
    let mut digest = OFFSET;
    for (index, &changed) in written.iter().enumerate() {
        for byte in b"nazo-key".iter().copied().chain((index as u64).to_le_bytes()) {
            digest = fold(digest, u64::from(byte));
        }
        for offset in 0..input.width {
            let mut byte = if (2..10).contains(&offset) {
                ((index as u64) >> ((offset - 2) * 8)) as u8
            } else {
                base_byte(index, offset)
            };
            if offset == 1 && changed == 0 { byte ^= 128; }
            digest = fold(digest, u64::from(byte));
        }
    }
    let changed = written.iter().filter(|&&x| x == 1).count();
    format!("{{\"keys_checked\":{},\"bytes_per_key\":{},\"all_bytes_equal\":true,\"resident_len\":{},\"written_keys\":{changed},\"state_digest\":{digest}}}",
        input.keys, input.width, input.keys)
}

fn main() {
    let values: Vec<u64> = std::env::args().skip(1)
        .map(|x| x.parse().expect("oracle expects numeric arguments")).collect();
    assert_eq!(values.len(), 8, "keys width threads seed hot hot_keys measured warmup");
    let input = Input {
        keys: values[0] as usize, width: values[1] as usize,
        threads: values[2] as usize, seed: values[3], hot: values[4] == 1,
        hot_keys: values[5] as usize, measured: values[6] as usize, warmup: values[7] as usize,
    };
    assert!(input.keys >= 2 && input.width >= 11 && input.threads > 0 && input.hot_keys > 0);
    let mut written: [Vec<u8>; 3] = std::array::from_fn(|_| vec![0; input.keys]);
    let warm = phase(&input, input.warmup, 0xabcdef, &mut written);
    let measured = phase(&input, input.measured, 0, &mut written);
    let finals: [String; 3] = std::array::from_fn(|kind| final_state(&input, &written[kind]));
    let mut answer = String::from("{");
    for (position, (workload, kind)) in [("read", 0), ("ttl_read", 0), ("write", 1), ("mixed50", 2)]
        .into_iter().enumerate()
    {
        if position != 0 { answer.push(','); }
        write!(answer,
            "\"{workload}\":{{\"shadow_warmup\":{},\"shadow_measured\":{},\"final_state\":{}}}",
            shadow(&warm, kind, input.warmup), shadow(&measured, kind, input.measured),
            finals[kind]).unwrap();
    }
    answer.push('}');
    println!("{answer}");
}

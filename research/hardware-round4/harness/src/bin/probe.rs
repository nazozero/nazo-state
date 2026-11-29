fn main() {
    let mut counters = nazo_round4_hardware::pmu::Group::open();
    counters.start();
    let mut sum = 0_u64;
    for i in 0..100_000 {
        sum = std::hint::black_box(sum.wrapping_add(i));
    }
    println!("{:?}; checksum={sum}", counters.stop());
}

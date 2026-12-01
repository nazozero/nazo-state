// Exhaust contiguous flush boundaries for one pre-buffered session of n INCRs.
// A complete frame, initially k=0, is an absolute post-image k=i.
// Only new success replies, reported failure, and the value after restart matter here.
#[derive(Clone, Copy)]
enum Admission {
    StopAtFirstError,
    AllSelectedAlreadyAttempted,
}

fn serial_restart_range(
    confirmed: usize,
    end: usize,
    policy: Admission,
) -> std::ops::RangeInclusive<usize> {
    let attempted = match policy {
        Admission::StopAtFirstError => confirmed + 1,
        Admission::AllSelectedAlreadyAttempted => end,
    };
    confirmed..=attempted
}

fn check_schedule(n: usize, mask: usize) -> (bool, bool, usize) {
    use Admission::*;
    let mut confirmed = 0;
    let mut strict_ok = true;
    let mut admitted_ok = true;
    let mut groups = 0;
    for end in 1..=n {
        if end != n && mask & (1 << (end - 1)) == 0 {
            continue;
        }
        groups += 1;
        // At this boundary earlier groups succeeded. Force this group to report
        // EIO. Any complete prefix could survive, in particular ALL of it after
        // a real successful flush reported as EIO. No member is newly ACKed.
        for reopened_counter in confirmed..=end {
            strict_ok &=
                serial_restart_range(confirmed, end, StopAtFirstError).contains(&reopened_counter);
            admitted_ok &= serial_restart_range(confirmed, end, AllSelectedAlreadyAttempted)
                .contains(&reopened_counter);
        }
        // Alternative branch: flush reports success, all results are returned in
        // sequence. Proceed to inject failure at each later boundary in turn.
        confirmed = end;
    }
    (strict_ok, admitted_ok, groups)
}

fn main() {
    println!("writes schedules strict_ok admitted_ok min_strict min_admitted");
    for n in 1..=8 {
        let schedules = 1 << (n - 1);
        let mut strict = 0;
        let mut admitted = 0;
        let mut min_strict = n + 1;
        let mut min_admitted = n + 1;
        for mask in 0..schedules {
            let (strict_ok, admitted_ok, groups) = check_schedule(n, mask);
            if strict_ok {
                strict += 1;
                min_strict = min_strict.min(groups);
            }
            if admitted_ok {
                admitted += 1;
                min_admitted = min_admitted.min(groups);
            }
        }
        assert_eq!(
            (strict, admitted, min_strict, min_admitted),
            (1, schedules, n, 1)
        );
        println!("{n} {schedules} {strict} {admitted} {min_strict} {min_admitted}");
    }
}

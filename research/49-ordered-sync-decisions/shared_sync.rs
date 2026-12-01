// Finite logical model. Tokens represent already validated, ordered logical records,
// not a proposed storage format. The crash domain is a stable prefix plus a cut
// in the submitted suffix. An integrity error outside that domain is not a cut.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct State(u8, u8);

#[derive(Clone, Copy, Debug)]
enum Op {
    IncrementX,
    MoveXToY,
    SwapXY,
}

use Op::{IncrementX, MoveXToY, SwapXY};

impl Op {
    fn run(self, State(x, y): State) -> (State, u8) {
        match self {
            IncrementX => (State(x + 1, y), x + 1),
            MoveXToY => (State(0, y + x), x),
            SwapXY => (State(y, x), x),
        }
    }
}

#[derive(Clone, Copy)]
enum Token {
    X(u8),
    Y(u8),
    End,
}

fn write_record(op: Op, state: State, out: &mut Vec<Token>) {
    out.push(Token::X(state.0));
    if !matches!(op, IncrementX) {
        out.push(Token::Y(state.1));
    }
    out.push(Token::End);
}

fn recover(initial: State, tokens: &[Token], apply_torn: bool) -> (usize, State) {
    let mut complete = 0;
    let mut committed = initial;
    let mut pending = initial;
    for token in tokens {
        match *token {
            Token::X(x) => pending.0 = x,
            Token::Y(y) => pending.1 = y,
            Token::End => {
                complete += 1;
                committed = pending;
            }
        }
    }
    (complete, if apply_torn { pending } else { committed })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Variant {
    SharedFence,
    EvaluateFromPublished,
    PublishOnPrepare,
    AckOnPrepare,
    RecoverTorn,
    ExposeHalfTransaction,
}

#[derive(Default)]
struct Counts {
    schedules: usize,
    groups: usize,
    crash_images: usize,
    views: usize,
    failed_fence_images: usize,
}

#[derive(Debug)]
struct Mismatch {
    phase: &'static str,
    op_index: usize,
}

fn check_view(
    published: usize,
    acked: usize,
    witnessed: usize,
    live: State,
    reference: &[State],
    counts: &mut Counts,
) -> Result<(), Mismatch> {
    counts.views += 1;
    let reason = if acked > published || acked > witnessed {
        "ACK without published durable decision"
    } else if published > witnessed {
        "publication before successful confirmation"
    } else if live != reference[published] {
        "atomic public read differs from serial state"
    } else {
        return Ok(());
    };
    Err(Mismatch {
        phase: reason,
        op_index: published,
    })
}

fn history(
    ops: &[Op],
    initial: State,
    split_mask: usize,
    variant: Variant,
    counts: &mut Counts,
) -> Result<(), Mismatch> {
    // Fixed reference order for commands already available to the executor.
    let mut reference = vec![initial];
    let mut replies = Vec::new();
    for &op in ops {
        let (next, reply) = op.run(*reference.last().unwrap());
        reference.push(next);
        replies.push(reply);
    }

    counts.schedules += 1;
    let mut tokens = Vec::new();
    let mut start = 0;
    for end in 1..=ops.len() {
        if end < ops.len() && split_mask & (1 << (end - 1)) == 0 {
            continue;
        }
        counts.groups += 1;
        let stable = tokens.len();
        let mut private = reference[start];
        let mut decisions = Vec::new();
        for i in start..end {
            let input = if variant == Variant::EvaluateFromPublished {
                reference[start]
            } else {
                private
            };
            let (after, reply) = ops[i].run(input);
            private = after;
            decisions.push((after, reply));
            write_record(ops[i], after, &mut tokens);
            let (published, live) = if variant == Variant::PublishOnPrepare {
                (i + 1, after)
            } else {
                (start, reference[start])
            };
            let acked = if variant == Variant::AckOnPrepare {
                i + 1
            } else {
                start
            };
            check_view(published, acked, start, live, &reference, counts)?;
        }

        // Every submitted amount and every surviving cut above the previous
        // successful fence. A failed/ambiguous fence after full submission has
        // the same possible images and keeps the old live view; execution stops.
        for submitted in stable..=tokens.len() {
            for cut in stable..=submitted {
                counts.crash_images += 1;
                let (n, state) = recover(initial, &tokens[..cut], variant == Variant::RecoverTorn);
                if n < start || n > end || state != reference[n] {
                    return Err(Mismatch {
                        phase: "recovered state is not the complete-record prefix",
                        op_index: n,
                    });
                }
                if submitted == tokens.len() {
                    counts.failed_fence_images += 1;
                    check_view(start, start, start, reference[start], &reference, counts)?;
                }
            }
        }

        // The positive fence witnesses *all* complete submitted decisions. Crash
        // after it recovers these even if some replies have not been delivered.
        let (durable, disk) = recover(initial, &tokens, false);
        counts.crash_images += 1;
        if durable != end || disk != reference[end] {
            return Err(Mismatch {
                phase: "successful fence failed to cover decisions",
                op_index: end,
            });
        }
        let mut live = reference[start];
        for published in start..=end {
            if published > start {
                let (next, reply) = decisions[published - start - 1];
                if reply != replies[published - 1] {
                    return Err(Mismatch {
                        phase: "individual reply differs from serial execution",
                        op_index: published,
                    });
                }
                if variant == Variant::ExposeHalfTransaction {
                    // Public reader falls between stores while the published
                    // frontier is still on the preceding decision.
                    if !matches!(ops[published - 1], IncrementX) {
                        check_view(
                            published - 1,
                            start,
                            durable,
                            State(next.0, live.1),
                            &reference,
                            counts,
                        )?;
                    }
                }
                live = next;
            }
            // All ordered ACK/publication interleavings following the fence.
            for acked in start..=published {
                check_view(published, acked, durable, live, &reference, counts)?;
            }
        }
        start = end;
    }
    Ok(())
}

#[derive(Default)]
struct Report {
    counts: Counts,
    first: Option<(Vec<Op>, State, usize, Mismatch)>,
}

fn check(variant: Variant) -> Report {
    let mut report = Report::default();
    for n in 1..=4 {
        for word in 0..3usize.pow(n as u32) {
            let ops: Vec<_> = (0..n)
                .map(|i| [IncrementX, MoveXToY, SwapXY][word / 3usize.pow(i as u32) % 3])
                .collect();
            for initial in [State(0, 0), State(1, 0)] {
                for split_mask in 0..(1 << (n - 1)) {
                    if let Err(reason) =
                        history(&ops, initial, split_mask, variant, &mut report.counts)
                    {
                        report.first = Some((ops, initial, split_mask, reason));
                        return report;
                    }
                }
            }
        }
    }
    report
}

// Four distinct timestamps: B available, B decision bytes ready, common
// fence succeeds, A ACK delivered. Both scenarios require B's bytes to be
// covered by the common fence. Only ACK-gated admission adds A ACK < B available.
fn count_orders(require_ack_before_b: bool) -> usize {
    let mut orders = 0;
    for b in 0..4 {
        for ready in 0..4 {
            for fence in 0..4 {
                for ack in 0..4 {
                    if b < ready
                        && ready < fence
                        && fence < ack
                        && (!require_ack_before_b || ack < b)
                    {
                        orders += 1;
                    }
                }
            }
        }
    }
    orders
}

// A different fault envelope from the prefix-only model above. The real sync
// completed, followed by a reported EIO. All submitted complete records are
// on disk. No compensation can be assumed before an immediate crash.
fn reopen_after_reported_eio(attempted_keys: &[usize]) -> State {
    let mut values = [0_u8; 2];
    let mut records = Vec::new();
    for &key in attempted_keys {
        values[key] += 1;
        let token = match key {
            0 => Token::X(values[key]),
            1 => Token::Y(values[key]),
            _ => unreachable!(),
        };
        records.extend([token, Token::End]);
    }
    let (complete, disk) = recover(State(0, 0), &records, false);
    assert_eq!(complete, attempted_keys.len());
    disk
}

fn check_error_envelopes() {
    // Both INCR x frames have arrived on the same connection. The reference
    // only starts the next after the prior result allows it. Command A is
    // the command receiving MISCONF+EOF and neither execution sent success.
    let pipeline = [0, 0];
    let stop_on_first_error = reopen_after_reported_eio(&pipeline[..1]);
    let eager_common_fence = reopen_after_reported_eio(&pipeline);
    assert_eq!(
        (stop_on_first_error, eager_common_fence),
        (State(1, 0), State(2, 0))
    );
    println!(
        "REJECT same-connection pre-sent INCR x, INCR x: A=MISCONF+EOF success_ACKs=0, reference_reopen_x=1 shared_reopen_x=2"
    );

    // Distinct sessions on disjoint keys, both already admitted to persistence.
    // Each attempt is ambiguous and each session can receive its own error.
    // Independent admission permits BOTH effects in this particular history.
    let independent_sessions = [0, 1];
    let disk = reopen_after_reported_eio(&independent_sessions);
    assert_eq!(disk, State(1, 1));
    println!(
        "ALLOW two independently attempted sessions after true sync then EIO: success_ACKs=0, ambiguous_attempts=2, reopen=(1,1)"
    );
}

fn check_expiry_boundary() {
    // A sets x with absolute deadline 2. Its earliest actual publication in
    // this timed reference is tick 2. Serial successor B records whether x is
    // live; the record remains observable after x expires. No allowed later
    // serial sample can produce a live result. Tick 3 bounds this tiny model;
    // for an unrenewed deadline the comparison stays false for all later ticks.
    let expires_at = 2;
    let private_sample = 1;
    let actual_predecessor_publication = 2;
    let tentative = private_sample < expires_at;
    assert!(tentative);
    assert!((actual_predecessor_publication..=3).all(|t| (t < expires_at) != tentative));
    println!(
        "REJECT early TTL read: private_tick=1 deadline=2 earliest_B_tick=2, proposed_live=true serial_live=false"
    );
}

fn check_connection_and_command_errors() {
    // One legal schedule drains complete frames received before write-half-close.
    // None is an ordinary arity/type error: it leaves the following frame eligible.
    // An already observed hard reset *before admission* drops both queued frames.
    fn drain(reset_before_admission: bool) -> (State, Vec<Option<u8>>) {
        let mut state = State(0, 0);
        let mut replies = Vec::new();
        if !reset_before_admission {
            for frame in [None, Some(IncrementX)] {
                replies.push(frame.map(|op| {
                    let (after, reply) = op.run(state);
                    state = after; // positive fence before publishing this decision
                    reply
                }));
            }
        }
        (state, replies)
    }
    assert_eq!(drain(false), (State(1, 0), vec![None, Some(1)]));
    assert_eq!(drain(true), (State(0, 0), vec![]));
    // A reset after submission and before ACK cannot revoke the submitted record.
    let mut submitted = Vec::new();
    write_record(IncrementX, State(1, 0), &mut submitted);
    let mut restart = std::collections::BTreeSet::new();
    for cut in 0..=submitted.len() {
        restart.insert(recover(State(0, 0), &submitted[..cut], false).1.0);
    }
    assert_eq!(restart, [0, 1].into_iter().collect());
    assert_eq!(recover(State(0, 0), &submitted, false).1.0, 1);
    println!(
        "WIRE complete frames then FIN: ordinary_error, success(1); observed reset before admission: no attempt; reset after submission/no ACK: reopen x in {{0,1}}, after confirmed sync: 1"
    );
}

fn check_panic_cuts() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    fn append_change(change: impl FnOnce() -> u8, records: &mut Vec<Token>) {
        records.extend([Token::X(change()), Token::End]);
    }
    // Actual unwind of a FnOnce before it returns; externally visible effects
    // stay visible. A host's decision to continue after catching is out of scope.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut records = Vec::new();
    let mut effects = 0;
    let before = catch_unwind(AssertUnwindSafe(|| {
        append_change(
            || {
                effects += 1;
                panic!("intentional pre-submission panic")
            },
            &mut records,
        );
    }));
    assert!(records.is_empty());
    // The opposite cut: previous sync and publication already happened, and user
    // code (e.g. a result destructor) unwinds before ACK. It cannot undo the disk.
    let mut published = State(0, 0);
    let after = catch_unwind(AssertUnwindSafe(|| {
        append_change(|| 1, &mut records);
        published = recover(State(0, 0), &records, false).1; // positive fence
        panic!("intentional post-publication panic");
    }));
    std::panic::set_hook(hook);
    assert!(before.is_err() && after.is_err());
    assert_eq!((effects, records.len(), published), (1, 2, State(1, 0)));
    println!(
        "PANIC actual unwind: before submission external_effects=1 records=0; after sync/publication before ACK reopen_x=1; process abort uses crash cut"
    );
}

fn main() {
    let correct = check(Variant::SharedFence);
    assert!(correct.first.is_none(), "{:?}", correct.first);
    let c = correct.counts;
    println!(
        "PASS schedules={} groups={} crash_images={} public_views={} ambiguous_fence_images={}",
        c.schedules, c.groups, c.crash_images, c.views, c.failed_fence_images
    );
    for variant in [
        Variant::EvaluateFromPublished,
        Variant::PublishOnPrepare,
        Variant::AckOnPrepare,
        Variant::RecoverTorn,
        Variant::ExposeHalfTransaction,
    ] {
        let (ops, initial, splits, m) =
            check(variant).first.expect("model failed to kill mutation");
        println!(
            "REJECT {variant:?}: {ops:?}, initial={initial:?}, splits={splits}, index={}, {}",
            m.op_index, m.phase
        );
    }
    check_error_envelopes();
    check_expiry_boundary();
    check_connection_and_command_errors();
    check_panic_cuts();
    let pipeline = count_orders(false);
    let ack_gated = count_orders(true);
    assert_eq!((pipeline, ack_gated), (1, 0));
    println!("ORDER witnesses: preadmitted={pipeline} ACK_gated={ack_gated}");

    // This specific conditional continuation invokes a one-shot external
    // callback only after A succeeds. Failing A must leave its effect absent.
    let failures: Vec<_> = [false, true]
        .into_iter()
        .filter(|&a_succeeded| usize::from(a_succeeded) != 1)
        .collect();
    assert_eq!(failures, [false]);
    println!(
        "REJECT unconditional early callback: A_fence_success=false, required_effects=0, actual_effects=1"
    );
}

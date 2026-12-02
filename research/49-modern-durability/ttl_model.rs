// rustc --edition=2024 -O -D warnings nazo49-ttl.rs -o /tmp/n49ttl
// Two explicit byte keys; two possible payloads are represented by canonical bytes.
type State = [Option<Value>; 2];

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct Value { byte: u8, until: Option<u8> }
#[derive(Copy, Clone, Debug)]
enum Op { Put(usize, Value), Delete(usize), Deadline(usize, Option<u8>) }
type Frame = Vec<Op>;

fn live(value: Value, now: u8) -> bool { value.until.is_none_or(|until| now < until) }
fn at(state: State, now: u8) -> State { state.map(|v| v.filter(|x| live(*x, now))) }

// A confirmed operation was admitted against a live owner at its original clock.
// Reopening does not repeat that admission predicate at the later recovery clock.
fn frame(state: &mut State, ops: &Frame) -> Result<(), &'static str> {
    let mut staged = *state;
    for &op in ops {
        match op {
            Op::Put(k, v) => staged[k] = Some(v),
            Op::Delete(k) => staged[k] = None,
            Op::Deadline(k, d) => staged[k].as_mut().ok_or("missing raw owner")?.until = d,
        }
    }
    *state = staged;
    Ok(())
}

// The reference encodes a successful deadline update as the entire postimage.
// The candidate retains its predecessor's bytes in recovery; shorten-to-now becomes Delete.
fn admit(current: &mut State, ops: &Frame, now: u8) -> (Frame, Frame) {
    let (mut full, mut delta) = (Vec::new(), Vec::new());
    for &op in ops {
        let (f, d) = match op {
            Op::Deadline(k, until) => {
                let Some(old) = current[k].filter(|v| live(*v, now)) else { continue };
                if until.is_some_and(|t| t <= now) {
                    (Op::Delete(k), Op::Delete(k))
                } else {
                    (Op::Put(k, Value { byte: old.byte, until }), op)
                }
            }
            _ => (op, op),
        };
        frame(current, &vec![f]).unwrap();
        full.push(f);
        delta.push(d);
    }
    (full, delta)
}

// Existing ordinary complete Put/Delete model: each afterimage may be filtered at open clock.
fn reference(mut state: State, suffix: &[Frame], open: u8) -> State {
    state = at(state, open);
    for f in suffix {
        for &op in f {
            match op {
                Op::Put(k, v) => state[k] = Some(v).filter(|x| live(*x, open)),
                Op::Delete(k) => state[k] = None,
                Op::Deadline(..) => unreachable!(),
            }
        }
    }
    state
}

fn recover(mut raw: State, suffix: &[Frame], open: u8) -> Result<State, &'static str> {
    for f in suffix { frame(&mut raw, f)?; }
    Ok(at(raw, open))
}

fn put(k: usize, byte: u8, until: Option<u8>) -> Op { Op::Put(k, Value { byte, until }) }

fn main() {
    let input = [
        vec![put(0, 65, Some(3))], vec![put(0, 66, None)], vec![put(1, 65, None)],
        vec![Op::Delete(0)], vec![Op::Deadline(0, None)],
        vec![Op::Deadline(0, Some(1))], vec![Op::Deadline(0, Some(4))],
        vec![Op::Deadline(0, None), put(1, 66, None)],
        vec![Op::Delete(0), put(0, 66, None), Op::Deadline(0, Some(5))],
        vec![put(1, 66, Some(3)), Op::Delete(0)],
    ];
    let mut checks = 0;
    let mut histories = 0;
    for a in &input { for b in &input { for c in &input {
        let mut state = [None; 2];
        let mut snapshots = vec![state];
        let (mut full, mut delta) = (vec![], vec![]);
        for (i, ops) in [a, b, c].into_iter().enumerate() {
            let clock = (i + 1) as u8;
            let (f, d) = admit(&mut state, ops, clock);
            full.push(f); delta.push(d);
            // Self-contained base = ordinary full live bytes at the chosen checkpoint clock.
            snapshots.push(at(state, clock));
        }
        for (cut, &base) in snapshots.iter().enumerate() {
            for end in cut..=3 {
                for open in end as u8..=6 {
                    let expected = reference([None; 2], &full[..end], open);
                    assert_eq!(reference(base, &full[cut..end], open), expected);
                    assert_eq!(recover(base, &delta[cut..end], open), Ok(expected));
                    checks += 1;
                }
            }
        }
        histories += 1;
    }}}
    // #78: before expiry persist the live value, then reopen well after its old deadline.
    let mut state = [None; 2];
    let (p, a) = admit(&mut state, &vec![put(0, 65, Some(3))], 1);
    let (q, b) = admit(&mut state, &vec![Op::Deadline(0, None)], 2);
    let expected = [Some(Value { byte: 65, until: None }), None];
    assert_eq!(reference([None; 2], &[p, q], 9), expected);
    assert_eq!(recover([None; 2], &[a.clone(), b.clone()], 9), Ok(expected));
    let mut early_filtered = at(recover([None; 2], &[a], 9).unwrap(), 9);
    assert_eq!(frame(&mut early_filtered, &b), Err("missing raw owner"));
    assert!(early_filtered[0].is_none());

    // Malformed complete multi-key record must not expose its prefix.
    let mut before = [None; 2];
    assert!(frame(&mut before, &vec![put(1, 65, None), Op::Deadline(0, None)]).is_err());
    assert_eq!(before, [None; 2]);
    // Dropping a prefix which still supplies bytes is unsafe. Reordering a stale deadline over
    // a delete/reinsert also targets the wrong owner; same key ordering is required.
    let fresh = [Some(Value { byte: 66, until: Some(5) }), None];
    assert_ne!(recover(fresh, &[b], 6).unwrap(), at(fresh, 6));
    println!("histories={histories} prefix_checkpoint_clock_comparisons={checks}");
    println!("expired-original-before-reopen+persistent-renewal: full=65 delta=65 early-filter=missing");
    println!("invalid-two-key-frame=atomic-reject reordered-deadline=wrong-incarnation");
}

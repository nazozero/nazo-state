//! Independent comparisons against the complete, unedited parent codec module.
use crate::{reference_codec as old, resp, resp_codec as new};

fn failure<T, E: std::fmt::Debug>(value: Result<T, E>) -> Result<T, String> {
    value.map_err(|error| format!("{error:?}"))
}

fn compare_projection(
    parent: &mut old::Decoder,
    candidate: &mut new::Decoder,
    public: &mut new::Decoder,
    input: &[u8],
    resp3: bool,
) -> bool {
    let ov = if resp3 { old::RespVersion::Resp3 } else { old::RespVersion::Resp2 };
    let nv = if resp3 { new::RespVersion::Resp3 } else { new::RespVersion::Resp2 };
    let expected = failure(parent.normalize_request(input, ov));
    let actual_public = failure(public.normalize_request(input, nv));
    assert_eq!(actual_public, expected, "public normalizer changed for {input:?}");
    let actual = failure(candidate.normalize_command(input, nv));
    match (expected, actual) {
        (Ok(None), Ok(None)) => false,
        (Err(before), Err(after)) => {
            assert_eq!(after, before, "error changed for {input:?}");
            true
        }
        (Ok(Some((wire, used))), Ok(Some((projected, consumed)))) => {
            assert_eq!(consumed, used);
            assert_eq!(projected.wire, wire);
            let mut parser = resp::Decoder::default();
            assert!(matches!(parser.parse(&wire), Ok(Some(resp::Frame::Command(end))) if end == wire.len()));
            let expected = parser.command(&wire);
            assert_eq!(projected.spans.len(), expected.len());
            let args = resp::Args::from_spans(&projected.wire, &projected.spans);
            assert_eq!(args.len(), expected.len());
            for index in 0..expected.len() {
                let (start, end) = projected.spans[index];
                assert!(start <= end && end <= projected.wire.len());
                assert_eq!(args.at(index), expected.at(index));
            }
            true
        }
        (before, after) => panic!("projection result class changed: parent={before:?}, candidate_error={:?}", after.err()),
    }
}

fn request_cases() -> Vec<Vec<u8>> {
    let mut cases = vec![
        b"*1\r\n$4\r\nPING\r\n".to_vec(),
        b"|0\r\n*2\r\n$4\r\nECHO\r\n$0\r\n\r\n".to_vec(),
        b"*?\r\n$4\r\nECHO\r\n$?\r\n;0\r\n.\r\n".to_vec(),
        b"|1\r\n+m\r\n%1\r\n+x\r\n#t\r\n*?\r\n$4\r\nECHO\r\n|0\r\n$?\r\n;2\r\n\xff\0\r\n;2\r\n\r\n\r\n;1\r\nX\r\n;0\r\n.\r\n".to_vec(),
        b"*0\r\n".to_vec(), b"*?\r\n.\r\n".to_vec(), b"|0\r\n_\r\n".to_vec(),
        b"*1\r\n+PING\r\n".to_vec(), b"*1\r\n=8\r\ntxt:PING\r\n".to_vec(),
        b"*1\r\n$-1\r\n".to_vec(), b"*1\r\n|0\r\n#t\r\n".to_vec(),
        b"*2\r\n#t\r\n$1\r\nx!\r\n".to_vec(),
        b"*1\r\n$?\r\n;1\r\nx\r!;0\r\n".to_vec(),
        b"*1\r\n$?\r\n;-1\r\n".to_vec(),
        b"*1\r\n$?\r\n;0\r\n*1\r\n$4\r\nPING\r\n".to_vec(),
    ];
    for invalid in [b":0\r\n".as_slice(), b"_\r\n", b"*0\r\n", b"%0\r\n", b"~0\r\n", b">1\r\n+k\r\n", b"!1\r\ne\r\n", b"(1\r\n", b",nan\r\n"] {
        cases.push([b"*1\r\n".as_slice(), invalid].concat());
    }
    cases.push(format!("*{}\r\n", crate::limits::MAX_COMMAND_ARGS + 1).into_bytes());
    cases.push(format!("*2\r\n#t\r\n${}\r\n", crate::limits::MAX_BULK + 1).into_bytes());
    cases.push(format!("*1\r\n$?\r\n;1\r\nx\r\n;{}\r\n", crate::limits::MAX_BULK).into_bytes());
    for depth in [62, 63, 64, 65] {
        let mut wire = b"|0\r\n".repeat(depth);
        wire.extend_from_slice(b"*1\r\n$4\r\nPING\r\n");
        cases.push(wire);
    }
    for size in [0, 1, 9, 10, 99, 100, 999, 1000] {
        let mut wire = format!("|0\r\n*2\r\n$4\r\nECHO\r\n${size}\r\n").into_bytes();
        wire.extend((0..size).map(|n| [0, b'\r', b'\n', 255][n % 4]));
        wire.extend_from_slice(b"\r\n");
        cases.push(wire);
    }
    cases
}

#[test]
fn full_parent_projection_public_wire_errors_fragments_and_reset() {
    const NEXT: &[u8] = b"*1\r\n$4\r\nPING\r\n";
    for wire in request_cases() {
        for resp3 in [false, true] {
            for split in 0..=wire.len() {
                let mut before = old::Decoder::default();
                let mut candidate = new::Decoder::default();
                let mut public = new::Decoder::default();
                let first = wire[..split].to_vec();
                let finished = compare_projection(&mut before, &mut candidate, &mut public, &first, resp3);
                if !finished {
                    // Keep first alive while relocating the same complete prefix.
                    let full = [wire.as_slice(), NEXT].concat();
                    assert!(compare_projection(&mut before, &mut candidate, &mut public, &full, resp3));
                }
                assert!(compare_projection(&mut before, &mut candidate, &mut public, NEXT, resp3));
                drop(first);
            }
            let mut before = old::Decoder::default();
            let mut candidate = new::Decoder::default();
            let mut public = new::Decoder::default();
            let mut finished = false;
            for end in 0..=wire.len() {
                if compare_projection(&mut before, &mut candidate, &mut public, &wire[..end], resp3) {
                    finished = true;
                    break;
                }
            }
            assert!(finished);
            assert!(compare_projection(&mut before, &mut candidate, &mut public, NEXT, resp3));
        }
    }
}

#[test]
fn full_parent_partial_prefix_shrink_and_recovery() {
    let partial = b"|0\r\n*2\r\n$4\r\nECHO\r\n$100\r\nx";
    let mut before = old::Decoder::default();
    let mut candidate = new::Decoder::default();
    let mut public = new::Decoder::default();
    assert!(!compare_projection(&mut before, &mut candidate, &mut public, partial, true));
    assert!(compare_projection(&mut before, &mut candidate, &mut public, b"", true));
    assert!(compare_projection(&mut before, &mut candidate, &mut public, b"|0\r\n*1\r\n$4\r\nPING\r\n", true));
}

#[test]
fn full_parent_wide_projection_and_following_command() {
    for count in [65, 513, 4096] {
        let mut wire = b"|0\r\n*?\r\n$4\r\nMGET\r\n".to_vec();
        for _ in 1..count { wire.extend_from_slice(b"$0\r\n\r\n"); }
        wire.extend_from_slice(b".\r\n");
        let used = wire.len();
        wire.extend_from_slice(b"*1\r\n$4\r\nPING\r\n");
        let mut before = old::Decoder::default();
        let mut candidate = new::Decoder::default();
        let mut public = new::Decoder::default();
        for end in (0..used).step_by(127) {
            assert!(!compare_projection(&mut before, &mut candidate, &mut public, &wire[..end], true));
        }
        assert!(compare_projection(&mut before, &mut candidate, &mut public, &wire, true));
        assert!(compare_projection(&mut before, &mut candidate, &mut public, &wire[used..], true));
    }
}

#[test]
fn full_parent_decode_encode_limits_types_and_exact_error_precedence() {
    let mut cases = request_cases();
    for wire in [
        b"+OK\r\n".as_slice(), b"-ERR reason\r\n", b":-9223372036854775808\r\n", b"_\r\n", b"#f\r\n",
        b",inf\r\n", b",-inf\r\n", b",nan\r\n", b",1.5\r\n", b"(+9846389876587654567890\r\n",
        b"!4\r\nE\r\n\0\r\n", b"=4\r\ntxt:\r\n", b"*2\r\n+one\r\n~0\r\n", b"%1\r\n*0\r\n#f\r\n",
        b"~2\r\n:1\r\n:2\r\n", b">2\r\n+message\r\n$0\r\n\r\n", b"|1\r\n+k\r\n:1\r\n|0\r\n>1\r\n$1\r\np\r\n",
        b"%?\r\n|0\r\n$?\r\n;0\r\n~?\r\n:42\r\n.\r\n.\r\n", b"+x\n", b">1\r\n:1\r\n", b"%?\r\n+k\r\n.\r\n",
    ] { cases.push(wire.to_vec()); }
    for (max_frame, max_bulk, max_items) in [(0, 0, 0), (4, 2, 4), (32, 2, 4), (128, 16, 8), (4096, 4096, 128)] {
        for resp3 in [false, true] {
            let ov = if resp3 { old::RespVersion::Resp3 } else { old::RespVersion::Resp2 };
            let nv = if resp3 { new::RespVersion::Resp3 } else { new::RespVersion::Resp2 };
            let ol = old::Limits { max_frame, max_bulk, max_items };
            let nl = new::Limits { max_frame, max_bulk, max_items };
            for wire in &cases {
                let before = failure(old::decode(wire, ov, ol));
                let after = failure(new::decode(wire, nv, nl));
                match (before, after) {
                    (Ok(None), Ok(None)) => (),
                    (Err(before), Err(after)) => assert_eq!(after, before),
                    (Ok(Some((old_frame, old_used))), Ok(Some((new_frame, new_used)))) => {
                        assert_eq!(new_used, old_used);
                        for reply_resp3 in [false, true] {
                            let ov = if reply_resp3 { old::RespVersion::Resp3 } else { old::RespVersion::Resp2 };
                            let nv = if reply_resp3 { new::RespVersion::Resp3 } else { new::RespVersion::Resp2 };
                            let mut old_wire = b"+prior\r\n".to_vec();
                            let mut new_wire = old_wire.clone();
                            assert_eq!(failure(new::encode_with_limits(&new_frame, nv, &mut new_wire, nl)), failure(old::encode_with_limits(&old_frame, ov, &mut old_wire, ol)));
                            assert_eq!(new_wire, old_wire);
                        }
                    }
                    (before, after) => panic!("full-source decoder changed: {before:?} versus {after:?}"),
                }
            }
        }
    }
}

macro_rules! encoder_values {
    ($module:ident) => {{
        use $module::Frame as F;
        let mut deep = F::Array(Vec::new());
        for _ in 0..64 { deep = F::Array(vec![deep]); }
        vec![
            F::Bulk(b""), F::Bulk(b"\0\xffX"), F::Chunked(vec![]), F::Chunked(vec![b"x", b"\r\n"]),
            F::Chunked(vec![b"x", b""]), F::BulkError(b"bad\rdata"), F::Simple(b"bad\ndata"),
            F::Attribute(vec![(F::Simple(b"k"), F::Integer(1))], Box::new(F::Chunked(vec![b"ab", b"c"]))),
            F::Array(vec![F::Bulk(b"x"), F::Simple(b"bad\rdata")]),
            F::Map(vec![(F::Bulk(b"k"), F::Bulk(b"v"))]), F::StreamedMap(vec![(F::Bulk(b"k"), F::Bulk(b"v"))]),
            F::Push(vec![F::Integer(1)]), F::Array(vec![F::Push(vec![F::Bulk(b"kind")])]),
            F::Verbatim { format: b"txt", data: b"data" }, F::BigNumber(b"+-1"), F::Double(-0.0), deep,
        ]
    }};
}

#[test]
fn full_parent_caller_constructed_encode_rollback_limits_and_depth() {
    let before = encoder_values!(old);
    let after = encoder_values!(new);
    for max_frame in [0, 1, 5, 8, 16, 32, 512] {
        for max_bulk in [0, 1, 2, 4, 16] {
            for max_items in [0, 1, 2, 4, 8, 128] {
                for resp3 in [false, true] {
                    let ov = if resp3 { old::RespVersion::Resp3 } else { old::RespVersion::Resp2 };
                    let nv = if resp3 { new::RespVersion::Resp3 } else { new::RespVersion::Resp2 };
                    for (old_frame, new_frame) in before.iter().zip(&after) {
                        let mut old_wire = b"+prior\r\n".to_vec();
                        let mut new_wire = old_wire.clone();
                        let old_result = old::encode_with_limits(old_frame, ov, &mut old_wire, old::Limits { max_frame, max_bulk, max_items });
                        let new_result = new::encode_with_limits(new_frame, nv, &mut new_wire, new::Limits { max_frame, max_bulk, max_items });
                        assert_eq!(failure(new_result), failure(old_result));
                        assert_eq!(new_wire, old_wire);
                    }
                }
            }
        }
    }
}

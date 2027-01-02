use super::*;
use RespVersion::{Resp2, Resp3};

#[test]
fn every_type_survives_every_split_and_a_following_reply() {
    let examples: &[&[u8]] = &[
        b"+OK\r\n",
        b"-ERR reason\r\n",
        b":-9223372036854775808\r\n",
        b"$5\r\n\0\xff\r\na\r\n",
        b"_\r\n",
        b"#t\r\n",
        b"#f\r\n",
        b",1.25\r\n",
        b",inf\r\n",
        b",-inf\r\n",
        b",nan\r\n",
        b"(+9846389876587654567890\r\n",
        b"!4\r\nE\r\n\0\r\n",
        b"=4\r\ntxt:\r\n",
        b"*2\r\n+one\r\n~0\r\n",
        b"%1\r\n*0\r\n#f\r\n",
        b"~2\r\n:1\r\n:2\r\n",
        b">2\r\n+message\r\n$0\r\n\r\n",
        b"|1\r\n+k\r\n:1\r\n|0\r\n>1\r\n$1\r\np\r\n",
        b"*1\r\n|1\r\n|0\r\n+k\r\n~0\r\n:4\r\n",
        b"$?\r\n;1\r\n\xff\r\n;2\r\n\r\n\r\n;0\r\n",
        b"$?\r\n;0\r\n",
        b"*?\r\n.\r\n",
        b"%?\r\n|0\r\n$?\r\n;0\r\n~?\r\n:42\r\n.\r\n.\r\n",
    ];
    for &wire in examples {
        let pipeline = [wire, b"+NEXT\r\n"].concat();
        for split in 0..wire.len() {
            let mut decoder = Decoder::default();
            assert_eq!(
                decoder
                    .decode(&wire[..split], Resp3, Limits::default())
                    .unwrap(),
                None,
                "{wire:?} at {split}"
            );
            let (value, used) = decoder
                .decode(&pipeline, Resp3, Limits::default())
                .unwrap()
                .unwrap();
            assert_eq!(used, wire.len());
            let mut output = Vec::new();
            encode(&value, Resp3, &mut output).unwrap();
            assert_eq!(output, wire);
            assert_eq!(
                decoder
                    .decode(&pipeline[used..], Resp2, Limits::default())
                    .unwrap()
                    .unwrap()
                    .0,
                Frame::Simple(b"NEXT")
            );
        }
    }
}

#[test]
fn resp2_nulls_and_negotiated_replies() {
    for (wire, value) in [
        (b"$-1\r\n".as_slice(), Frame::NullBulk),
        (b"*-1\r\n".as_slice(), Frame::NullArray),
    ] {
        assert_eq!(
            decode(wire, Resp2, Limits::default()).unwrap(),
            Some((value.clone(), wire.len()))
        );
        let mut output = Vec::new();
        encode(&value, Resp2, &mut output).unwrap();
        encode(&value, Resp3, &mut output).unwrap();
        assert_eq!(output, [wire, b"_\r\n"].concat());
    }
    let value = Frame::Attribute(
        vec![],
        Box::new(Frame::Map(vec![(
            Frame::Simple(b"k"),
            Frame::Set(vec![Frame::Boolean(false), Frame::Double(1.5)]),
        )])),
    );
    let mut out = Vec::new();
    encode(&value, Resp2, &mut out).unwrap();
    assert_eq!(out, b"*2\r\n+k\r\n*2\r\n:0\r\n$3\r\n1.5\r\n");
    assert!(decode(b"#t\r\n", Resp2, Limits::default()).is_err());
    assert!(decode(b"*?\r\n.\r\n", Resp2, Limits::default()).is_err());
}

#[test]
fn fragmented_request_with_metadata_and_discontiguous_binary_arguments() {
    let wire = b"|0\r\n*?\r\n$4\r\nECHO\r\n|1\r\n+key\r\n#t\r\n$?\r\n;2\r\n\xff\0\r\n;1\r\nX\r\n;0\r\n.\r\n";
    let mut decoder = Decoder::default();
    for end in 0..wire.len() {
        assert_eq!(
            decoder.normalize_request(&wire[..end], Resp3).unwrap(),
            None
        );
    }
    assert_eq!(
        decoder.normalize_request(wire, Resp3).unwrap(),
        Some((
            b"*2\r\n$4\r\nECHO\r\n$3\r\n\xff\0X\r\n".to_vec(),
            wire.len()
        ))
    );
    assert!(normalize_request(b"*1\r\n#t\r\n", Resp3).is_err());
}

#[test]
fn rejects_malformed_without_consuming_next_pipeline_reply() {
    for &wire in &[
        b"+line\n".as_slice(),
        b"-line\r!",
        b"$1\r\nx!",
        b"$1\r\nx\r!",
        b"$-2\r\n",
        b"$+1\r\n",
        b"*\r\n",
        b"*184467440737095516161\r\n",
        b"!1\r\nx\n",
        b"=?\r\n",
        b"=3\r\ntxt\r\n",
        b"=4\r\ntxt-\r\n",
        b"#T\r\n",
        b"_x\r\n",
        b":9223372036854775808\r\n",
        b"(+-42\r\n",
        b",-nan\r\n",
        b",.5\r\n",
        b",5.\r\n",
        b",1e\r\n",
        b",+inf\r\n",
        b",1E999\r\n",
        b"|?\r\n",
        b">?\r\n",
        b">0\r\n",
        b">1\r\n:1\r\n",
        b"*1\r\n>1\r\n+k\r\n",
        b".\r\n",
        b";0\r\n",
        b"$?\r\n.\r\n",
        b"%?\r\n+k\r\n.\r\n",
        b"*?\r\n.x\r\n",
    ] {
        let mut decoder = Decoder::default();
        assert!(
            decoder.decode(wire, Resp3, Limits::default()).is_err(),
            "{wire:?}"
        );
        assert_eq!(
            decoder
                .decode(b":1\r\n", Resp3, Limits::default())
                .unwrap()
                .unwrap()
                .0,
            Frame::Integer(1)
        );
    }
}

#[test]
fn budgets_include_framing_all_descendants_and_summed_chunks() {
    let l = Limits {
        max_frame: 32,
        max_bulk: 2,
        max_items: 4,
    };
    for wire in [
        b"$3\r\n".as_slice(),
        b"$?\r\n;2\r\nab\r\n;1\r\n",
        b"*4\r\n",
        b"*2\r\n*1\r\n*1\r\n:1\r\n:2\r\n",
        b"+abcdefghijklmnopqrstuvwxyz0123456789",
    ] {
        assert_eq!(decode(wire, Resp3, l), Err(Limit), "{wire:?}");
    }
    let l = Limits { max_frame: 4, ..l };
    assert_eq!(
        decode(b"+x\r\n+abc\r\n", Resp3, l).unwrap(),
        Some((Frame::Simple(b"x"), 4))
    );
    assert_eq!(decode(b"$1\r\na\r\n", Resp3, l), Err(Limit));
    let mut deep = b"|0\r\n".repeat(MAX_DEPTH + 1);
    deep.extend_from_slice(b":1\r\n");
    assert_eq!(decode(&deep, Resp3, Limits::default()), Err(Limit));
    let mut deep_empty = Frame::Array(Vec::new());
    for _ in 0..MAX_DEPTH {
        deep_empty = Frame::Array(vec![deep_empty]);
    }
    assert_eq!(encode(&deep_empty, Resp3, &mut Vec::new()), Err(Limit));
}

#[test]
fn partial_encode_rolls_back_and_bulk_borrows_input() {
    let mut out = b"+earlier\r\n".to_vec();
    let before = out.clone();
    assert!(
        encode(
            &Frame::Array(vec![Frame::Integer(42), Frame::Simple(b"bad\rdata")]),
            Resp3,
            &mut out
        )
        .is_err()
    );
    assert_eq!(out, before);
    let bytes = b"$4\r\ndata\r\n";
    let Some((Frame::Bulk(data), _)) = decode(bytes, Resp3, Limits::default()).unwrap() else {
        panic!()
    };
    assert_eq!(data.as_ptr(), bytes[4..].as_ptr());
    let Some((Frame::Double(n), _)) = decode(b",+1.5E-3\r\n", Resp3, Limits::default()).unwrap()
    else {
        panic!()
    };
    assert_eq!(n, 0.0015);
}

#[test]
fn extended_request_borrows_contiguous_values_and_joins_only_split_arguments() {
    let wire =
        b"|0\r\n*?\r\n$3\r\nSET\r\n$?\r\n;1\r\nk\r\n;0\r\n$?\r\n;1\r\nA\r\n;1\r\nB\r\n;0\r\n.\r\n";
    let (command, used) = Decoder::default()
        .request_args(wire, Resp3)
        .unwrap()
        .unwrap();
    assert_eq!(used, wire.len());
    let parts = command.parts();
    assert_eq!(&parts[..], &[b"SET".as_slice(), b"k", b"AB"]);
    assert!(wire.as_ptr_range().contains(&parts[0].as_ptr()));
    assert!(wire.as_ptr_range().contains(&parts[1].as_ptr()));
    assert!(!wire.as_ptr_range().contains(&parts[2].as_ptr()));
}

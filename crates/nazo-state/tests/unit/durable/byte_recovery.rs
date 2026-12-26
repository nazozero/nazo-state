#[cfg(target_os = "linux")]
use super::super::{ByteStore, Duration, Instant, SystemTime};
use super::super::{Bytes, WalOp};
use super::*;

#[cfg(all(test, target_os = "linux"))]
#[test]
fn frame_errors_take_precedence_over_deadline_conversion() {
    let wall = SystemTime::UNIX_EPOCH;
    let now = Instant::now();
    let value = vec![0; WINDOW + 1];
    let ops = [Operation::Put {
        no_evict: false,
        key: Bytes(b"key"),
        value: Bytes(&value),
        expires_at: Some(wall + Duration::from_secs(i64::MAX as u64)),
    }];
    let mut bytes = postcard::to_stdvec(&ops[..]).unwrap();
    let check = |mut data: &[u8], crc, length| {
        let mut table = ByteStore::new(1);
        visit(&mut data, length, crc, &mut Vec::new(), |op| {
            op.replay(&mut table, wall, now, None)
        })
        .unwrap_err()
    };
    let crc = crc32fast::hash(&bytes);
    assert!(
        check(&bytes, crc, bytes.len())
            .to_string()
            .contains("monotonic clock range")
    );
    bytes.push(0);
    let n = bytes.len();
    let crc = crc32fast::hash(&bytes);
    assert_eq!(
        check(&bytes, crc, n).to_string(),
        codec_error(postcard::Error::DeserializeBadEncoding).to_string()
    );
    assert!(check(&bytes, !crc, n).to_string().contains("checksum"));
    assert_eq!(
        check(&bytes, !crc, n + 1).kind(),
        io::ErrorKind::UnexpectedEof
    );
}

#[cfg(test)]
#[test]
fn buffered_syntax_errors_take_precedence_over_replay_errors() {
    let mut payload = postcard::to_stdvec(&[
        Operation::Delete {
            key: Bytes(b"first"),
        },
        Operation::Delete {
            key: Bytes(b"second"),
        },
    ] as &[WalOp<'_>])
    .unwrap();
    let run = |bytes: &[u8]| {
        let mut calls = 0;
        let error = visit_buffered(bytes, crc32fast::hash(bytes), |_| {
            calls += 1;
            Err(io::Error::other("cannot apply"))
        })
        .unwrap_err();
        assert_eq!(calls, 1);
        error
    };
    assert_eq!(run(&payload).kind(), io::ErrorKind::Other);
    payload.pop();
    assert_eq!(run(&payload).kind(), io::ErrorKind::InvalidData);
}

#[cfg(test)]
#[test]
fn reused_window_only_decodes_bytes_from_the_current_frame() {
    let value = vec![31; 9 * WINDOW + 3];
    let operations: &[WalOp<'_>] = &[
        Operation::Put {
            no_evict: false,
            key: Bytes(b"k"),
            value: Bytes(&value),
            expires_at: None,
        },
        Operation::Delete { key: Bytes(b"end") },
    ];
    let large = postcard::to_stdvec(operations).unwrap();
    let deletes: &[WalOp<'_>] = &[Operation::Delete { key: Bytes(b"end") }];
    let short = postcard::to_stdvec(deletes).unwrap();
    let mut window = Vec::new();
    let mut decode = |bytes: &[u8]| -> io::Result<usize> {
        let mut reader = bytes;
        let mut count = 0;
        visit(
            &mut reader,
            bytes.len(),
            crc32fast::hash(bytes),
            &mut window,
            |_| {
                count += 1;
                Ok(())
            },
        )?;
        Ok(count)
    };
    assert_eq!(decode(&large).unwrap(), 2);
    for payload in [&short[..], &large[..]] {
        let truncated = &payload[..payload.len() - 1];
        assert_eq!(
            decode(truncated).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
    assert_eq!(decode(&short).unwrap(), 1);
    assert_eq!(decode(&large).unwrap(), 2);
}

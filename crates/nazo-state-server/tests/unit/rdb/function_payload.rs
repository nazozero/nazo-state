use super::{decode, encode};
use crate::rdb::dump;

const SOURCE: &[u8] = b"#!lua name=f\nredis.register_function('g',function() return 7 end)";
const EMPTY: &str = "1100ca214bd4e374e066";
const SINGLE: &str = "f5404123216c7561206e616d653d660a72656469732e72656769737465725f66756e6374696f6e282767272c66756e6374696f6e28292072657475726e203720656e642911003e2fdc611ab93606";

fn from_hex(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u8::from_str_radix(str::from_utf8(b).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn function_payload_matches_empty_and_single_redis_812_dumps() {
    assert_eq!(encode(&[], 0, 0).unwrap(), from_hex(EMPTY));
    let encoded = from_hex(SINGLE);
    let output = encode(&[SOURCE], 1, SOURCE.len()).unwrap();
    assert_eq!(output, encoded);
    if let Some(path) = std::env::var_os("NAZO_FUNCTION_DUMP_TEST_OUTPUT") {
        std::fs::write(path, &output).unwrap();
    }
    assert_eq!(decode(&encoded, 1, SOURCE.len()).unwrap(), [SOURCE]);
    assert!(decode(&encoded, 0, SOURCE.len()).is_err());
    assert!(decode(&encoded, 1, SOURCE.len() - 1).is_err());
}

#[test]
fn function_payload_rejects_truncation_opcode_and_version_without_publishing() {
    let good = from_hex(SINGLE);
    for end in 0..good.len() {
        assert!(decode(&good[..end], 1, SOURCE.len()).is_err());
    }
    let mut bad_crc = good.clone();
    *bad_crc.last_mut().unwrap() ^= 1;
    assert!(decode(&bad_crc, 1, SOURCE.len()).is_err());
    let mut bad_version = good.clone();
    let footer = bad_version.len() - 10;
    bad_version[footer..footer + 2].copy_from_slice(&18u16.to_le_bytes());
    bad_version[footer + 2..].fill(0);
    assert!(decode(&bad_version, 1, SOURCE.len()).is_err());
    assert!(decode(&dump(vec![244, 0]), 1, SOURCE.len()).is_err());
    assert!(decode(&dump(vec![245, 8, b'a']), 1, SOURCE.len()).is_err());
    let mut unchecked = good;
    let checksum = unchecked.len() - 8;
    unchecked[checksum..].fill(0);
    assert_eq!(decode(&unchecked, 1, SOURCE.len()).unwrap(), [SOURCE]);
}

#[test]
fn function_payload_accumulates_decompressed_bytes_across_records() {
    // RDB string 0xc3: 2 compressed bytes, 1 output byte, 1-byte literal.
    let encoded = dump(vec![245, 0xc3, 2, 1, 0, b'a', 245, 0xc3, 2, 1, 0, b'b']);
    assert_eq!(
        decode(&encoded, 2, 2).unwrap(),
        [b"a".to_vec(), b"b".to_vec()]
    );
    assert!(decode(&encoded, 2, 1).is_err());
    assert!(decode(&encoded, 1, 2).is_err());
    assert!(encode(&[b"a", b"b"], 2, 1).is_err());
}

// Redis 8.12.0 (215f2e33), rdbcompression yes, from function_lifecycle.py.
const COMPRESSED: &str = "f5c34079504c1323216c7561206e616d653d6c6f6e670a2d2d2078e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e0ff00e07e00190a72656469732e72656769737465725f66756e6374696f6e2827502101272ce0000f0f292072657475726e20313320656e64291100bcebc883729736f4";
const TWO_LIBRARIES: &str = "f5406e23216c7561206e616d653d737461746566756c0a6c6f63616c206e203d20300a72656469732e72656769737465725f66756e6374696f6e2827616476616e6365272c2066756e6374696f6e28290a202020206e203d206e202b20310a2020202072657475726e206e0a656e64290af5404123216c7561206e616d653d660a72656469732e72656769737465725f66756e6374696f6e282767272c66756e6374696f6e28292072657475726e203720656e64291100fcdda97855b07ece";

#[test]
fn function_payload_reads_real_compressed_and_multi_library_dumps() {
    let mut long = b"#!lua name=long\n-- ".to_vec();
    long.extend(std::iter::repeat_n(b'x', 4096));
    long.extend_from_slice(b"\nredis.register_function('long',function() return 13 end)");
    let compressed = from_hex(COMPRESSED);
    assert_eq!(decode(&compressed, 1, long.len()).unwrap(), [long.clone()]);
    assert!(decode(&compressed, 1, long.len() - 1).is_err());
    let two = decode(&from_hex(TWO_LIBRARIES), 2, 4096).unwrap();
    assert_eq!(two.len(), 2);
    assert!(two.iter().any(|body| body == SOURCE));
    assert!(
        two.iter()
            .any(|body| body.starts_with(b"#!lua name=stateful\n"))
    );
}

#[test]
fn native_keyspace_flush_cannot_address_the_reserved_function_catalog() {
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let store = ByteStore::new(4);
    let reserved = b"\xffFN";
    let encoded = encode(&[SOURCE], 1, SOURCE.len()).unwrap();
    assert!(store.insert(reserved, &encoded).is_none());
    let service = EmbeddedCommands::memory(&store);
    let mut peer = service.connect(RespVersion::Resp2);
    assert_eq!(peer.command(&[b"GET", reserved]).unwrap(), b"$-1\r\n");
    assert_eq!(
        peer.command(&[b"SET", reserved, b"user key"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(peer.command(&[b"FLUSHDB"]).unwrap(), b"+OK\r\n");
    assert_eq!(peer.command(&[b"FLUSHALL"]).unwrap(), b"+OK\r\n");
    assert_eq!(peer.command(&[b"GET", reserved]).unwrap(), b"$-1\r\n");
    assert_eq!(store.get_owned(reserved), Some(encoded));
}

#[test]
fn snapshot_retains_function_sources_as_protected_metadata() {
    use crate::{
        EmbeddedCommands, database::DatabaseLimit, engine::Engine, resp_codec::RespVersion,
    };
    use nazo_state::ByteStore;

    // One function and one user key, in the actual Redis RDB wire format.
    let mut rdb = b"REDIS0017".to_vec();
    rdb.push(super::FUNCTION2);
    super::string_out(&mut rdb, SOURCE);
    rdb.push(0);
    super::string_out(&mut rdb, b"visible");
    super::string_out(&mut rdb, b"exist");
    rdb.push(255);
    rdb.extend_from_slice(&crate::rdb::crc64(&rdb).to_le_bytes());

    let before = ByteStore::new(4);
    crate::rdb::install(&before, &rdb, DatabaseLimit::Sparse, || {}).unwrap();
    let encoded = before
        .command_scope(|read| {
            let row = read.entry(super::KEY).unwrap();
            assert!(row.no_evict);
            assert!(row.expires_at.is_none());
            assert_eq!(decode(row.value, 1, 4096).unwrap(), [SOURCE]);
            Ok((Vec::new(), crate::rdb::snapshot(read)?))
        })
        .unwrap();
    let after = ByteStore::new(4);
    crate::rdb::install(&after, &encoded, DatabaseLimit::Sparse, || {}).unwrap();
    let service = EmbeddedCommands::memory(&after);
    let mut conn = service.connect(RespVersion::Resp2);
    assert_eq!(
        conn.command(&[b"GET", b"visible"]).unwrap(),
        b"$5\r\nexist\r\n"
    );
    assert_eq!(conn.command(&[b"GET", super::KEY]).unwrap(), b"$-1\r\n");
    assert_eq!(conn.command(&[b"FLUSHALL"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        decode(&after.get_owned(super::KEY).unwrap(), 1, 4096).unwrap(),
        [SOURCE]
    );
}

#[test]
fn invalid_function_snapshot_does_not_replace_existing_rows() {
    use crate::database::DatabaseLimit;
    use nazo_state::ByteStore;
    let mut invalid = b"REDIS0017".to_vec();
    invalid.push(super::FUNCTION2);
    super::string_out(&mut invalid, b"#!lua name=empty\nreturn 1");
    invalid.push(255);
    invalid.extend_from_slice(&crate::rdb::crc64(&invalid).to_le_bytes());
    let store = ByteStore::new(4);
    store.insert(b"kept", b"old");
    let result = crate::rdb::install(&store, &invalid, DatabaseLimit::Sparse, || {
        panic!("invalid function source replaced existing state");
    });
    assert!(result.is_err());
    assert_eq!(store.get_owned(b"kept").unwrap(), b"old");
    assert!(store.get_owned(super::KEY).is_none());
}

#[test]
fn replication_snapshot_filters_function_catalog_independently_of_data() {
    use crate::engine::{Engine, Memory};
    use crate::rdb::SnapshotOptions;
    let db = Memory::new(1);
    db.configure_access(crate::test_engine::COUNT_ACCESSES)
        .unwrap();
    let raw = encode(&[SOURCE], 1, SOURCE.len()).unwrap();
    db.commit_lookup(&[super::KEY], |_, _| {
        Ok((
            vec![nazo_state::TransactionEdit::Put {
                value: raw.clone(),
                no_evict: true,
                expires_at: None,
                access: Default::default(),
            }],
            (),
        ))
    })
    .unwrap();
    Engine::put(
        &db,
        b"filter:plain",
        &nazo_state::native::encode_string(b"ordinary"),
        None,
    )
    .unwrap();
    let frequency = || db.key_memory(super::KEY).unwrap().frequency;
    let before = frequency();
    for (exclude_data, exclude_functions) in
        [(false, false), (true, false), (true, true), (false, true)]
    {
        let image = db
            .command_scope(|read| {
                Ok((
                    Vec::new(),
                    crate::rdb::snapshot_with(
                        read,
                        SnapshotOptions {
                            exclude_data,
                            exclude_functions,
                            no_checksum: false,
                        },
                    )?,
                ))
            })
            .unwrap();
        assert_eq!(frequency(), before);
        assert_eq!(
            image.windows(SOURCE.len()).any(|v| v == SOURCE),
            !exclude_functions
        );
        assert_eq!(
            image
                .windows(b"filter:plain".len())
                .any(|v| v == b"filter:plain"),
            !exclude_data
        );
    }
}

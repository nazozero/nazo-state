use super::{Adapter, Change, Native, NativeBackend, io};
use nazo_state::{ByteStore, native::WriteIntent};

#[test]
fn subkey_commands_preserve_error_priority_and_lfu_observations() -> io::Result<()> {
    use super::{Args, RespVersion};
    use nazo_state::{AccessConfig, AccessMode, AccessNoTouch};

    let store = ByteStore::new(1);
    store.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    let db = Native::new(&store);
    db.hset(b"h", b"f", b"v")?;
    db.sadd(b"s", &[b"f"])?;
    db.set(b"wrong", b"value")?;
    let run = |args: &[&[u8]]| -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        assert!(super::execute(
            &store,
            args[0],
            Args::Borrowed(args),
            &mut out,
            RespVersion::Resp2
        )?);
        Ok(out)
    };
    let freq = |key: &[u8]| store.key_memory(key).unwrap().frequency;
    for (command, key, keyword) in [
        (b"HPTTL".as_slice(), b"h".as_slice(), b"FIELDS".as_slice()),
        (b"SPTTL", b"s", b"MEMBERS"),
    ] {
        // Type validation and the field lookup are one user access.
        let before = freq(key);
        let args = [command, key, keyword, b"1", b"f"];
        assert_eq!(run(&args)?, b"*1\r\n:-1\r\n");
        assert_eq!(freq(key), before + 1);
        {
            let _peek = AccessNoTouch::enter();
            assert_eq!(run(&args)?, b"*1\r\n:-1\r\n");
        }
        assert_eq!(freq(key), before + 1);
        assert!(run(&[command, key, keyword, b"bad", b"f"])?.starts_with(b"-ERR Number"));
        assert_eq!(freq(key), before + 2);
        let before = freq(b"wrong");
        assert!(run(&[command, b"wrong"])?.starts_with(b"-ERR wrong number"));
        assert_eq!(freq(b"wrong"), before);
        assert!(run(&[command, b"wrong", keyword, b"bad", b"f"])?.starts_with(b"-WRONGTYPE"));
        assert_eq!(freq(b"wrong"), before + 1);
        assert_eq!(
            run(&[command, b"missing", keyword, b"1", b"f"])?,
            b"*1\r\n:-2\r\n"
        );
    }
    let before = freq(b"wrong");
    for command in [b"HSETEX", b"SADDEX"] {
        assert!(
            run(&[command, b"wrong", b"BAD", b"1", b"f", b"v"])?
                .starts_with(b"-ERR unknown argument")
        );
    }
    assert_eq!(freq(b"wrong"), before);
    let request = |cmd: &str| {
        run(&cmd
            .split_ascii_whitespace()
            .map(str::as_bytes)
            .collect::<Vec<_>>())
    };
    for command in [
        "HTTL s FIELDS 1 m",
        "STTL h MEMBERS 1 f",
        "HEXPIRE s 10 FIELDS 1 f",
        "SEXPIRE h 10 MEMBERS 1 m",
        "HPERSIST s FIELDS 1 m",
        "SPERSIST h MEMBERS 1 f",
        "HGETDEL s FIELDS 1 m",
        "HGETEX s FIELDS 1 m",
        "HTTL s FIELDS 2 m",
        "STTL h MEMBERS 2 f",
        "HEXPIRE s bad FIELDS 1 f",
        "SEXPIRE h bad MEMBERS 1 m",
        "HGETDEL s FIELDS 2 m",
        "HGETEX s FIELDS 2 m",
    ] {
        assert!(request(command)?.starts_with(b"-WRONGTYPE "), "{command}");
    }
    for command in [
        "SADDEX h MEMBERS 2 m",
        "HSETEX s FIELDS 2 f v",
        "HTTL h FIELDS 2 f",
        "STTL s MEMBERS 2 m",
    ] {
        assert!(request(command)?.starts_with(b"-ERR "), "{command}");
    }
    Ok(())
}

#[test]
fn indexed_and_unindexed_replies() {
    let db = ByteStore::new(4);
    let adapter = Adapter(&db);
    let native = Native::new(&adapter);
    native.set(b"a", b"42").unwrap();
    assert!(!native.set_nx(b"a", b"other").unwrap());
    assert!(native.set_nx(b"b", b"initial").unwrap());
    assert_eq!(native.incr(b"a", 2).unwrap(), 44);
    assert_eq!(native.decr(b"a", 2).unwrap(), 42);
    assert_eq!(native.append(b"a", b"0").unwrap(), 3);
    assert_eq!(
        native.mget(&[b"a", b"c", b"b"]).unwrap(),
        vec![Some(b"420".to_vec()), None, Some(b"initial".to_vec())]
    );
    assert_eq!(
        native
            .mread(&[b"a", b"b", b"c"], |rows| rows.iter().flatten().count())
            .unwrap(),
        2
    );
    assert_eq!(native.hset(b"h", b"x", b"z").unwrap(), 1);
    assert_eq!(native.sadd(b"s", &[b"x", b"y", b"z"]).unwrap(), 3);
    assert_eq!(native.srem(b"s", &[b"y"]).unwrap(), 1);
    assert_eq!(native.zadd(b"z", b"x", 1.).unwrap(), 1);
    assert!(native.del(b"s").unwrap());
    assert!(!native.del(b"s").unwrap());
}
#[test]
fn prepared_bytes_preserve_or_propagate_errors() {
    let db = ByteStore::new(4);
    let a = Adapter(&db);
    let native = Native::new(&a);
    assert_eq!(native.lpush(b"l", &[b"x", b"y", b"z"]).unwrap(), 3);
    assert_eq!(native.rpop(b"l").unwrap(), Some(b"x".to_vec()));
    native.ltrim(b"l", 0, 0).unwrap();
    assert_eq!(native.lpop(b"l").unwrap(), Some(b"z".to_vec()));
    assert_eq!(native.lpop(b"l").unwrap(), None);
    native.set(b"l", b"string").unwrap();
    assert!(native.lpush(b"l", &[b"invalid"]).is_err());
    let reply: io::Result<()> = a.native_byte_edit(b"l", WriteIntent::All, |_| {
        Err(io::ErrorKind::AlreadyExists.into())
    });
    assert_eq!(reply.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(native.get(b"l").unwrap(), Some(b"string".to_vec()));
}
#[test]
fn transactions_and_noncopy_outputs_survive() {
    let db = ByteStore::new(4);
    let a = Adapter(&db);
    let owned = String::from("test");
    let borrowed = &owned;
    assert_eq!(
        a.native_indexed_update(b"k", WriteIntent::All, |_| (Change::set(vec![4]), borrowed))
            .unwrap(),
        "test"
    );
    let moved = String::from("moved");
    let result = a
        .native_transaction(&[b"k"], |rows| {
            Ok((
                vec![Change::Keep.into()],
                (rows[0].unwrap().value.len(), moved),
            ))
        })
        .unwrap();
    assert_eq!(result, (1, String::from("moved")));
    let result: io::Result<()> =
        a.native_indexed_transaction(&[b"k"], |_| Err(io::ErrorKind::Interrupted.into()));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    let result = a
        .native_indexed_rename(&[b"k", b"j"], |entries| {
            Ok((
                vec![
                    Change::Delete.into(),
                    Change::set(entries[0].unwrap().value.to_vec()).into(),
                ],
                7,
            ))
        })
        .unwrap();
    assert_eq!(result, 7);
    assert!(
        a.native_read_many(&[b"k", b"j"], |rows| rows[0].is_none()
            && rows[1] == Some(&[4]))
            .unwrap()
    );
}

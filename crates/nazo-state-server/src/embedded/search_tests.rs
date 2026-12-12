use super::*;

fn ask(c: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]], expected: &[u8]) {
    assert_eq!(c.command(args).unwrap(), expected, "{args:?}");
}

fn legacy_add(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    let mut c = runtime.connect(version);
    ask(
        &mut c,
        &[
            b"FT.CREATE",
            b"idx",
            b"SCHEMA",
            b"t",
            b"TEXT",
            b"n",
            b"NUMERIC",
        ],
        b"+OK\r\n",
    );
    ask(&mut c, &[b"MULTI"], b"+OK\r\n");
    let commands: &[&[&[u8]]] = &[
        &[
            b"FT.ADD", b"idx", b"tx", b".2", b"PAYLOAD", b"tx", b"FIELDS", b"t", b"hello", b"n",
            b"2",
        ],
        &[
            b"FT.ADD", b"idx", b"tx", b".3", b"REPLACE", b"PARTIAL", b"IF", b"@n == 2", b"FIELDS",
            b"n", b"3",
        ],
        &[b"HGET", b"tx", b"n"],
        &[b"HGET", b"tx", b"__payload"],
    ];
    for command in commands {
        ask(&mut c, command, b"+QUEUED\r\n");
    }
    ask(
        &mut c,
        &[b"EXEC"],
        b"*4\r\n+OK\r\n+OK\r\n$1\r\n3\r\n$2\r\ntx\r\n",
    );
    #[cfg(feature = "lua")]
    ask(
        &mut c,
        &[b"EVAL", b"return {redis.call('FT.ADD','idx','lua','.8','FIELDS','t','hello','n','4'),redis.call('FT.ADD','idx','lua','.9','REPLACE','PARTIAL','IF','@n == 4','FIELDS','n','5'),redis.call('HGET','lua','n')}", b"0"],
        b"*3\r\n+OK\r\n+OK\r\n$1\r\n5\r\n",
    );
    #[cfg(not(feature = "lua"))]
    {
        // Keep the same final rows for the shared search/reopen oracle using
        // ordinary EXEC. This fixture does not claim Lua execution.
        ask(&mut c, &[b"MULTI"], b"+OK\r\n");
        for command in [
            &[
                b"FT.ADD".as_slice(),
                b"idx",
                b"lua",
                b".8",
                b"FIELDS",
                b"t",
                b"hello",
                b"n",
                b"4",
            ][..],
            &[
                b"FT.ADD", b"idx", b"lua", b".9", b"REPLACE", b"PARTIAL", b"IF", b"@n == 4",
                b"FIELDS", b"n", b"5",
            ],
            &[b"HGET", b"lua", b"n"],
        ] {
            ask(&mut c, command, b"+QUEUED\r\n");
        }
        ask(&mut c, &[b"EXEC"], b"*3\r\n+OK\r\n+OK\r\n$1\r\n5\r\n");
    }
    // Query the index after both atomic publication paths have completed.
    c.command(&[b"HELLO", b"2"]).unwrap();
    ask(
        &mut c,
        &[b"FT.SEARCH", b"idx", b"@n:[3 5]", b"LIMIT", b"0", b"0"],
        b"*1\r\n:2\r\n",
    );
    ask(
        &mut c,
        &[
            b"FT.ADD", b"idx", b"tx", b".1", b"REPLACE", b"PARTIAL", b"IF", b"@n == 7", b"FIELDS",
            b"n", b"9",
        ],
        b"+NOADD\r\n",
    );
    ask(&mut c, &[b"HGET", b"tx", b"n"], b"$1\r\n3\r\n");
}

fn reopened(runtime: &EmbeddedCommands<'_>) {
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(&mut c, &[b"HGET", b"tx", b"n"], b"$1\r\n3\r\n");
    ask(&mut c, &[b"HGET", b"lua", b"n"], b"$1\r\n5\r\n");
    ask(
        &mut c,
        &[b"FT.SEARCH", b"idx", b"@n:[3 5]", b"LIMIT", b"0", b"0"],
        b"*1\r\n:2\r\n",
    );
}

#[test]
fn legacy_add_reuses_the_transaction_and_script_storage_scope() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        legacy_add(&EmbeddedCommands::memory(&store), version);
        let root = std::env::temp_dir().join(format!(
            "nazo-search-atomic-{}-{version:?}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        {
            let write = WriteStore::open(root.join("write")).unwrap();
            legacy_add(&EmbeddedCommands::write(&write), version);
            let sync = DurableStore::open(root.join("sync")).unwrap();
            legacy_add(&EmbeddedCommands::sync(&sync), version);
        }
        {
            let write = WriteStore::open(root.join("write")).unwrap();
            reopened(&EmbeddedCommands::write(&write));
            let sync = DurableStore::open(root.join("sync")).unwrap();
            reopened(&EmbeddedCommands::sync(&sync));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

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
            b"absent",
            b"TEXT",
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

    {
        // Keep the same final rows for the shared search/reopen oracle using
        // ordinary EXEC.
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
    ask(
        &mut c,
        &[
            b"FT.ADD", b"idx", b"tx", b".1", b"REPLACE", b"PARTIAL", b"IF", b"@absent", b"FIELDS",
            b"n", b"9",
        ],
        b"+NOADD\r\n",
    );
    ask(
        &mut c,
        &[
            b"FT.ADD",
            b"idx",
            b"tx",
            b".1",
            b"REPLACE",
            b"PARTIAL",
            b"IF",
            b"@unknown",
            b"FIELDS",
            b"n",
            b"9",
        ],
        b"-SEARCH_PROP_NOT_FOUND Property not loaded nor in pipeline: `unknown`\r\n",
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
fn legacy_add_reuses_the_transaction_storage_scope() {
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

#[test]
fn indexed_field_overlay_projects_filter_dependencies_after_each_child() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    let padding: Vec<_> = (0..512u32).map(u32::to_be_bytes).collect();
    let mut args = vec![
        b"HSET".as_slice(),
        b"doc:x",
        b"tag",
        b"red",
        b"active",
        b"1",
    ];
    for k in &padding {
        args.extend([k.as_slice(), b"0"]);
    }
    ask(&mut c, &args, b":514\r\n");
    ask(
        &mut c,
        &[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"FILTER",
            b"@active == '1'",
            b"SCHEMA",
            b"tag",
            b"TAG",
        ],
        b"+OK\r\n",
    );
    let query = |v: &'static [u8]| [b"FT.SEARCH".as_slice(), b"idx", v, b"LIMIT", b"0", b"0"];
    ask(&mut c, &query(b"@tag:{red}"), b"*1\r\n:1\r\n");
    for (flag, count) in [(b"0", b"*1\r\n:0\r\n"), (b"1", b"*1\r\n:1\r\n")] {
        ask(&mut c, &[b"WATCH", b"doc:x"], b"+OK\r\n");
        ask(&mut c, &[b"MULTI"], b"+OK\r\n");
        ask(
            &mut c,
            &[b"HSET", b"doc:x", b"tag", b"blue"],
            b"+QUEUED\r\n",
        );
        ask(
            &mut c,
            &[b"HSET", b"doc:x", b"active", flag],
            b"+QUEUED\r\n",
        );
        ask(&mut c, &[b"HGET", b"doc:x", b"active"], b"+QUEUED\r\n");
        ask(&mut c, &[b"SET", b"s", b"ok"], b"+QUEUED\r\n");
        ask(
            &mut c,
            &[b"EXEC"],
            &[b"*4\r\n:0\r\n:0\r\n$1\r\n".as_slice(), flag, b"\r\n+OK\r\n"].concat(),
        );
        ask(&mut c, &query(b"@tag:{red}"), b"*1\r\n:0\r\n");
        ask(&mut c, &query(b"@tag:{blue}"), count);
    }
    ask(
        &mut c,
        &[b"HPEXPIRE", b"doc:x", b"60000", b"FIELDS", b"1", b"tag"],
        b"*1\r\n:1\r\n",
    );
    ask(
        &mut c,
        &[b"HPERSIST", b"doc:x", b"FIELDS", b"1", b"tag"],
        b"*1\r\n:1\r\n",
    );
    ask(&mut c, &[b"HDEL", b"doc:x", b"tag"], b":1\r\n");
    ask(&mut c, &query(b"@tag:{blue}"), b"*1\r\n:0\r\n");
    ask(&mut c, &[b"HSET", b"doc:x", b"tag", b"red"], b":1\r\n");
    store
        .transaction_scope(|read| {
            nazo_state::DatabaseId(0).with_key(b"doc:x", |key| {
                assert!(matches!(
                    read.scope_entry(key),
                    nazo_state::native::ScopeEntry::Hash { .. }
                ));
            });
            Ok((Vec::new(), ()))
        })
        .unwrap();
    ask(&mut c, &query(b"@tag:{red}"), b"*1\r\n:1\r\n");
}

#[test]
fn spelling_swaps_and_grouped_hll_keep_search_replies() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(
        &mut c,
        &[
            b"FT.CREATE",
            b"idx",
            b"SCHEMA",
            b"t",
            b"TEXT",
            b"NOSTEM",
            b"SORTABLE",
        ],
        b"+OK\r\n",
    );
    ask(&mut c, &[b"HSET", b"d:1", b"t", b"hello"], b":1\r\n");
    ask(&mut c, &[b"HSET", b"d:2", b"t", b"world"], b":1\r\n");
    ask(
        &mut c,
        &[b"FT.SPELLCHECK", b"idx", b"helol"],
        b"*1\r\n*3\r\n+TERM\r\n$5\r\nhelol\r\n*1\r\n*2\r\n$3\r\n0.5\r\n$5\r\nhello\r\n",
    );
    ask(
        &mut c,
        &[b"FT.SEARCH", b"idx", b"%helol%", b"LIMIT", b"0", b"0"],
        b"*1\r\n:0\r\n",
    );
    let count = b"*2\r\n:1\r\n*2\r\n$1\r\nn\r\n$1\r\n2\r\n";
    ask(
        &mut c,
        &[
            b"FT.AGGREGATE",
            b"idx",
            b"*",
            b"GROUPBY",
            b"0",
            b"REDUCE",
            b"COUNT_DISTINCTISH",
            b"1",
            b"@t",
            b"AS",
            b"n",
        ],
        count,
    );
    ask(
        &mut c,
        &[
            b"FT.AGGREGATE",
            b"idx",
            b"*",
            b"GROUPBY",
            b"1",
            b"@t",
            b"REDUCE",
            b"HLL",
            b"1",
            b"@t",
            b"AS",
            b"h",
            b"GROUPBY",
            b"0",
            b"REDUCE",
            b"HLL_SUM",
            b"1",
            b"@h",
            b"AS",
            b"n",
        ],
        count,
    );
}

#[test]
fn hll_sum_skips_malformed_search_sketches_without_partial_merges() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(
        &mut c,
        &[b"FT.CREATE", b"idx", b"SCHEMA", b"t", b"TEXT"],
        b"+OK\r\n",
    );
    let mut sketch = [0u8; 261];
    sketch[4] = 8;
    sketch[5] = 25;
    ask(
        &mut c,
        &[b"HSET", b"d1", b"t", b"hello", b"h", &sketch],
        b":2\r\n",
    );
    sketch[6] = 12;
    sketch[260] = 26;
    ask(
        &mut c,
        &[b"HSET", b"d2", b"t", b"hello", b"h", &sketch],
        b":2\r\n",
    );
    ask(
        &mut c,
        &[b"HSET", b"d3", b"t", b"hello", b"h", &sketch[..260]],
        b":2\r\n",
    );
    sketch[260] = 2;
    sketch[4] = 9;
    ask(
        &mut c,
        &[b"HSET", b"d4", b"t", b"hello", b"h", &sketch],
        b":2\r\n",
    );
    ask(
        &mut c,
        &[
            b"FT.AGGREGATE",
            b"idx",
            b"*",
            b"LOAD",
            b"1",
            b"@h",
            b"GROUPBY",
            b"0",
            b"REDUCE",
            b"HLL_SUM",
            b"1",
            b"@h",
            b"AS",
            b"n",
        ],
        b"*2\r\n:1\r\n*2\r\n$1\r\nn\r\n$1\r\n1\r\n",
    );
}

#[test]
fn aggregate_scalar_comparisons_distinguish_numeric_and_byte_operands() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(
        &mut c,
        &[b"FT.CREATE", b"idx", b"SCHEMA", b"v", b"TEXT"],
        b"+OK\r\n",
    );
    ask(&mut c, &[b"HSET", b"d", b"v", b"10"], b":1\r\n");
    ask(
        &mut c,
        &[b"FT.AGGREGATE", b"idx", b"*", b"FILTER", b"@absent == NULL"],
        b"-SEARCH_PROP_NOT_FOUND Property not loaded nor in pipeline: `absent`\r\n",
    );
    ask(
        &mut c,
        &[b"FT.AGGREGATE", b"idx", b"*", b"LOAD", b"1", b"@absent", b"FILTER", b"@absent == NULL"],
        b"-SEARCH_VALUE_NOT_FOUND Could not find the value for a parameter name, consider using EXISTS if applicable for absent\r\n",
    );
    // GROUPBY materializes the missing key, which expressions read as NULL.
    let row = b"*2\r\n:1\r\n*4\r\n$1\r\nv\r\n$2\r\n10\r\n$6\r\nabsent\r\n$-1\r\n".as_slice();
    let empty = b"*1\r\n:0\r\n".as_slice();
    for (filter, expected) in [
        (b"@absent == NULL".as_slice(), row),
        (b"exists(@absent)", empty),
        (b"@absent < 10", row),
        (b"@v == 10", row),
        (b"@v < 2", empty),
        (b"@v < '2'", row),
    ] {
        ask(
            &mut c,
            &[
                b"FT.AGGREGATE",
                b"idx",
                b"*",
                b"LOAD",
                b"2",
                b"@v",
                b"@absent",
                b"GROUPBY",
                b"2",
                b"@v",
                b"@absent",
                b"FILTER",
                filter,
            ],
            expected,
        );
    }
}

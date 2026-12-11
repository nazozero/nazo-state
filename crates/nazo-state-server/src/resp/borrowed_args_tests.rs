use super::{Args, args_contract_tests};

#[test]
fn borrowed_view_obeys_the_common_contract_and_records_real_layout() {
    let args = Args::from_borrowed(args_contract_tests::WORDS);
    args_contract_tests::check_view(args);
    args_contract_tests::record_layout("borrowed", args);
    for (index, word) in args_contract_tests::WORDS.iter().enumerate() {
        assert_eq!(args.at(index).as_ptr(), word.as_ptr());
    }
}

#[cfg(all(feature = "search", feature = "cluster"))]
#[test]
fn borrowed_search_envelopes_preserve_skip_views() {
    use crate::search_cluster::{local_args, operation_args, query};

    let catalog: &[&[u8]] = &[
        b"_FT._LOCAL",
        b"token",
        b"FT.CREATE",
        b"idx",
        b"SCHEMA",
        b"t",
        b"TEXT",
    ];
    let args = Args::from_borrowed(catalog);
    assert_eq!(
        local_args(args).unwrap().tail(0).collect::<Vec<_>>(),
        &catalog[2..]
    );
    assert_eq!(
        operation_args(args).unwrap().tail(0).collect::<Vec<_>>(),
        &catalog[2..]
    );
    for version in [b"2".as_slice(), b"3"] {
        let query: &[&[u8]] = &[
            b"_FT._QUERY",
            b"token",
            version,
            b"17",
            b"FT.SEARCH",
            b"idx",
            b"*",
        ];
        let args = Args::from_borrowed(query);
        let (actual, milliseconds, operation) = query::local_args(args).unwrap();
        assert_eq!(
            actual == crate::resp_codec::RespVersion::Resp3,
            version == b"3"
        );
        assert_eq!(milliseconds, 17);
        assert_eq!(operation.tail(0).collect::<Vec<_>>(), &query[4..]);
        assert_eq!(
            operation_args(args).unwrap().tail(0).collect::<Vec<_>>(),
            &query[4..]
        );
    }
}

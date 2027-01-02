use super::*;
use crate::training::encode_args;
use nazo_state_server::resp_codec::{Frame, Limits, RespVersion, decode};

#[test]
fn new_data_commands_and_siblings_need_examples_but_not_pgo_metadata() {
    let names = required(
        r#"{
        "new":[null,null,null,null,null,null,["@newtype","@write"]],
        "group":[null,null,null,null,null,null,["@stream"]],
        "group|get":[null,null,null,null,null,null,["@stream","@read"]],
        "group|set":[null,null,null,null,null,null,["@stream","@write"]],
        "group|drop":[null,null,null,null,null,null,["@stream","@dangerous"]]
    }"#,
    )
    .unwrap();
    let mut cases: Vec<Scenario> =
        serde_json::from_str(r#"[{"name":"sample","commands":[["GROUP","GET"],["group","get"]]}]"#)
            .unwrap();
    let error = validate(&cases, &names).unwrap_err().to_string();
    assert!(error.contains("group|set") && error.contains("new"));
    cases[0].commands.extend(
        serde_json::from_str::<Vec<Vec<Arg>>>(r#"[["NEW","block"],["group","SET"]]"#).unwrap(),
    );
    validate(&cases, &names).unwrap();
    cases[0]
        .commands
        .push(vec![Arg::Text("GROUP".into()), Arg::Text("DROP".into())]);
    assert!(validate(&cases, &names).is_err());
}

#[test]
fn stream_reads_must_have_nonblocking_examples() {
    let names: BTreeSet<String> = BTreeSet::from(["xread".into(), "xreadgroup".into()]);
    for name in &names {
        assert!(eligible(name, &["@stream".into(), "@blocking".into()]));
    }
    assert!(!eligible("blpop", &["@list".into(), "@blocking".into()]));
    let cases: Vec<Scenario> = serde_json::from_str(
        r#"[{"name":"streams","commands":[["XREAD","STREAMS","s","0"],["XREADGROUP","GROUP","g","c","block","0","STREAMS","s",">"]]}]"#
    ).unwrap();
    assert!(
        validate(&cases, &names)
            .unwrap_err()
            .to_string()
            .contains("invalid data request")
    );
}

#[test]
fn sweep_contains_complete_binary_safe_nonblocking_requests() {
    let mut binary = false;
    replay(|args| {
        let mut bytes = Vec::new();
        encode_args(args.iter().map(Arg::bytes), &mut bytes)?;
        let (frame, len) = decode(&bytes, RespVersion::Resp2, Limits::default())?.unwrap();
        assert_eq!(len, bytes.len());
        assert_eq!(
            frame,
            Frame::Array(args.iter().map(|arg| Frame::Bulk(arg.bytes())).collect())
        );
        binary |= args
            .iter()
            .any(|arg| std::str::from_utf8(arg.bytes()).is_err());
        Ok(())
    })
    .unwrap();
    assert!(binary);
}

#[test]
fn failed_request_stops_training_at_the_first_error() {
    let mut sent = 0;
    let err = replay(|_| {
        sent += 1;
        anyhow::bail!("rejected")
    })
    .unwrap_err();
    assert_eq!(sent, 1);
    assert_eq!(err.root_cause().to_string(), "rejected");
}

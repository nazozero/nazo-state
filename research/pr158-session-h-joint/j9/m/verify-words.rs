
#[test]
fn catalog_and_client_id_agree_for_repeated_and_nested_commands() {
    let record = Record::new(42);
    let all = crate::commands::metadata::names();
    let mut attempts = 0usize;
    let mut last="NULL";
    let mut inspect = |first:&[u8],second:&[u8], n:usize| {
        let mut b = first.to_vec();
        let cut=b.len();
        b.extend_from_slice(second);
        let spans=[(0,cut),(cut,b.len())];
        let args=Args::from_spans(&b,&spans[..n]);
        let expected=crate::commands::metadata::resolve(args).map(|(i,m)|(i,m.lookup));
        assert_eq!(record.observed_command(args).map(|(i,m)|(i,m.lookup)),expected,"before note {first:?}/{second:?}");
        record.note_command(args);
        if let Some((_,resolved))=expected { last=resolved; }
        assert_eq!(record.command_name(),last);
        assert_eq!(record.observed_command(args).map(|(i,m)|(i,m.lookup)),expected,"after note {first:?}/{second:?}");
        record.note_command(args);
        assert_eq!(record.command_name(),last);
        attempts+=1;
    };
    for e in all {
        let name=e.lookup.as_bytes();
        inspect(name,b"",1);
        inspect(&name.to_ascii_uppercase(),b"shadow",2);
        let mut wrong=name.to_owned();
        wrong.push(0);
        inspect(&wrong,b"",1);
        if let Some((family,sub))=e.lookup.split_once('|') {
            inspect(family.as_bytes(),sub.as_bytes(),2);
            inspect(family.as_bytes(),b"\0?",2);
        }
        inspect(b"gET",b"opaque",2);
    }
    inspect(b"\xff",b"",1);
    println!("last-verb-check {} entries {attempts} argument groups",all.len());
}

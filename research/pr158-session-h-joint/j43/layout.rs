#[test]
fn h43_ownership_layout() {
    use std::mem::size_of;
    let home=Registry::default();
    let client=Record::new(931);
    let before=Arc::strong_count(&home.diagnostics);
    home.register(&client);
    let at_registration=Arc::strong_count(&home.diagnostics);
    let in_command;
    {
        let _g=enter(&home,&client,
          #[cfg(feature="cluster")]
          &None,
        );
        in_command=Arc::strong_count(&home.diagnostics);
    }
    let idle=Arc::strong_count(&home.diagnostics);
    assert_eq!(at_registration,idle);
    drop(client);
    let after=Arc::strong_count(&home.diagnostics);
    assert_eq!(before,after);
    println!("H43 Record={} Context={} Scope={} refs={before},{at_registration},{in_command},{idle},{after}",
          size_of::<Record>(),size_of::<Context>(),size_of::<Scope>());
}

#!/usr/bin/env python3
"""Prepare the application-level comparison using stock public Store::read."""
from pathlib import Path
import sys

root, adapter = map(Path, sys.argv[1:3])
manifest = root / "acceptance/Cargo.toml"
s = manifest.read_text()
dep = '[dependencies]\n'
s = s.replace(dep, dep + 'aes = "=0.9.4"\ncmac = "=0.8.0"\ngetrandom = "=0.4.3"\n')
manifest.write_text(s)
bench = root / "acceptance/observer/native_read.rs"
s = bench.read_text()
s = s.replace("use kevy_embedded::{Config as KevyConfig, Store as Kevy};", "mod keyed_cmac;\nuse keyed_cmac::CmacBuilder;")
a = s.index("    let kevy = Kevy::open(")
b = s.index("    for (i, k)", a)
s = s[:a] + """    keyed_cmac::verify();
    let cmac = Store::with_hasher_and_shards(c.keys, c.shards, CmacBuilder::random());
""" + s[b:]
s = s.replace("        kevy.set(k, d.value(i, 0)).unwrap();", "        cmac.insert(*k, d.value(i, 0).to_vec());")
s = s.replace("        kevy.get_with(k, |v| assert_eq!(v.unwrap(), d.value(i, 0)))\n            .unwrap();",
              "        cmac.read(k, |v| assert_eq!(v.unwrap().as_slice(), d.value(i, 0)));")
a = s.index('    if watch.as_deref() == Some("probe")')
b = s.index('    let mut phases', a)
s = s[:a] + """    if watch.as_deref() == Some("asm") {
        let key = black_box(&keys[0]);
        let value = native_read_base(&nazo, key);
        assert_eq!(value, native_read_cmac(&cmac, key));
        println!("aes_hw={} value={value}", aes::hardware_accelerated());
        return;
    }
    let perm = if rep % 2 == 0 { [0, 1] } else { [1, 0] };
""" + s[b:]
s = s.replace("            let kevy = &kevy;", "            let cmac = &cmac;")
a = s.index("                        1 => phase(")
b = s.index("                        _ => unreachable!(),", a)
s = s[:a] + """                        1 => phase(mode, seed, domain, &mut h, &mut role, |i| {
                            cmac.read(&keys[i], |v| verify(v.map(Vec::as_slice), d, i, hit))
                        }),
""" + s[b:]
s = s.replace("if rep % 2 == 0 { [0, 2] } else { [2, 0] }", "if rep % 4 < 2 { [0, 2] } else { [2, 0] }")
s = s.replace('(["nazo","filter","kevy"][engine])', '(["stock","cmac"][engine])')
s = s[:s.index('#[unsafe(no_mangle)]\n#[inline(never)]\npub fn native_read_filter')] + """
#[unsafe(no_mangle)]
#[inline(never)]
pub fn native_read_cmac(store: &Store<[u8;16], Vec<u8>, CmacBuilder>, key: &[u8;16]) -> u64 {
    store.read(key, |v| v.map_or(0, |v| fingerprint(v)))
}
"""
bench.write_text(s)
(bench.parent / "keyed_cmac.rs").write_text(adapter.read_text())

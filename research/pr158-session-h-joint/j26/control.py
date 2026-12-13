from pathlib import Path
s=Path("proof.rs").read_text()
out=s[:s.index('    #[test]')]+Path("edge.rs").read_text()
out+=s[s.index("    #[test]\n    fn exact_bounds"):s.index("    #[test]\n    fn a_full_generation")]
out+=s[s.index("    #[test]\n    fn exact_live_store"):]
out=out.replace("db.totals.split(0);","")
i=out.index("if i==0 {")
j=out.index("let totals=t.read();",i)
out=out[:i]+"let totals=if i==0 {t.freeze()} else {t.read()};"+out[j+len("let totals=t.read();"):]
assert out.count("#[test]")==5
with Path("test-scan/src/byte_memory/usage.rs").open("a") as f:
    f.write("\n"+out)

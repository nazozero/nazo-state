from pathlib import Path
s=Path("j9/p/proof.rs").read_text()
test=s[:s.index("    #[test]")]+Path("edge.rs").read_text()+"\n"
test+=s[s.index("    #[test]\n    fn reading_inside"):s.index("    #[test]\n    fn a_full_generation")]
test+=s[s.index("    #[test]\n    fn exact_live_store"):]
test=test.replace("db.totals.split(0);","").replace("db.totals.read()","db.memory_usage()")
assert test.count("#[test]")==6
with Path("control/src/byte_memory/usage.rs").open("a") as f:f.write("\n"+test)

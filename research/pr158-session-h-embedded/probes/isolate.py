from pathlib import Path
p=Path('src/native/string.rs')
s=p.read_text().replace('pub(super) fn indexed_getdel', '''// Keep the full indexed transaction and its scratch frame off the direct owner's stack.
#[inline(never)]
pub(super) fn indexed_getdel''')
p.write_text(s)

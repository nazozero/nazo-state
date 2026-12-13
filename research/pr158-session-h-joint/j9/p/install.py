from pathlib import Path
import sys
path=Path(sys.argv[1])/"src/byte_memory/usage.rs"
source=Path('before.rs').read_text()
a=source.index('#[derive(Default)]\npub(super) struct Totals')
b=source.index('pub(crate) struct TableLock')
text=source[:a]+Path(sys.argv[2]).read_text()+"\n"+source[b:]
text=text.replace('Totals::delta(&pending.totals.payload, prev, val.len());','pending.totals.adjust(val.len().wrapping_sub(prev),0);')
if len(sys.argv)>3:
    text+='\n'+Path(sys.argv[3]).read_text()
path.write_bytes(text.encode())

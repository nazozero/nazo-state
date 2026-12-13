"""Carry the borrowed first argument through the existing command view. No cache or storage ownership."""
from pathlib import Path
import sys
d=Path(sys.argv[1])/'crates/nazo-state-server/src'
def patch(p,b,a):
    p=d/p
    s=p.read_text()
    assert s.count(b)==1,b
    p.write_text(s.replace(b,a))
patch('resp.rs','''        Args {
            bytes,
            spans: &self.spans[range],
        }''','''        Args::from_spans(bytes, &self.spans[range])''')
patch('resp/inline.rs','''        Args {
            bytes: &self.data,
            spans: &self.spans,
        }''','''        Args::from_spans(&self.data, &self.spans)''')
patch('resp.rs',"""pub struct Args<'a> {
    bytes: &'a [u8],""","""pub struct Args<'a> {
    first: Option<&'a [u8]>,
    bytes: &'a [u8],""")
patch('resp.rs','''        Self { bytes, spans }''','''        let first = spans.first().map(|&(a,b)| &bytes[a..b]);
        Self { first, bytes, spans }''')
patch('resp.rs','''        let &(a, b) = self.spans.get(index)?;''','''        if index == 0 {
            return self.first;
        }
        let &(a, b) = self.spans.get(index)?;''')
patch('resp.rs','''        Self {
            bytes: self.bytes,
            spans: &self.spans[count..],
        }''','''        Self::from_spans(self.bytes, &self.spans[count..])''')

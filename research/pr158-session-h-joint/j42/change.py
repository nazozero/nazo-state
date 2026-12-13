"""Borrow validated argument slices. All operations still run through the same dispatch."""
from pathlib import Path
d=Path('direct/crates/nazo-state-server')
p=d/'src/resp.rs'
s=p.read_text()
before=s.index('pub struct Args<')
after=s.index('pub const NIL',before)
s=s[:before]+"""pub enum Args<'a> {
    Spans { bytes: &'a [u8], spans: &'a [(usize,usize)] },
    Borrowed(&'a [&'a [u8]]),
}

impl<'a> Args<'a> {
    #[inline]
    pub(super) fn from_spans(bytes: &'a [u8], spans: &'a [(usize, usize)]) -> Self {
        Self::Spans { bytes, spans }
    }
    #[inline]
    pub fn get(self, index: usize) -> Option<&'a [u8]> {
        match self {
            Self::Spans { bytes, spans } => {
                let &(a, b) = spans.get(index)?;
                Some(&bytes[a..b])
            }
            Self::Borrowed(argv) => argv.get(index).copied(),
        }
    }
    #[inline]
    pub fn at(self, index: usize) -> &'a [u8] {
        self.get(index).expect("command arity checked")
    }
    #[inline]
    pub fn len(self) -> usize {
        match self {
            Self::Spans { spans, .. } => spans.len(),
            Self::Borrowed(argv) => argv.len(),
        }
    }
    #[inline]
    pub(crate) fn skip(self, count: usize) -> Self {
        match self {
            Self::Spans { bytes,spans } => Self::from_spans(bytes,&spans[count..]),
            Self::Borrowed(argv) => Self::Borrowed(&argv[count..]),
        }
    }
    #[inline]
    pub fn tail(self, start: usize) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {
        let rest=self.skip(start);
        (0..rest.len()).map(move |i|rest.at(i))
    }
}

"""+s[after:]
assert s.count('        Args {')==1
p.write_text(s.replace('''        Args {
            bytes,
            spans: &self.spans[range],
        }''','''        Args::from_spans(bytes, &self.spans[range])'''))
p=d/'src/resp/inline.rs'
s=p.read_text()
assert s.count('        Args {')==1
p.write_text(s.replace('''        Args {
            bytes: &self.data,
            spans: &self.spans,
        }''','''        Args::from_spans(&self.data, &self.spans)'''))
p=d/'src/embedded.rs'
s=p.read_text()
s=s.replace('    /// Execute a command with binary-safe arguments.', '    /// Borrow binary-safe arguments for this call. Queued work owns its inputs.\n    ///')
s=s.replace('        let mut spans = Vec::with_capacity(argv.len());\n','').replace('            let start = bytes;\n','').replace('crate::resp::MAX_FRAME - start','crate::resp::MAX_FRAME - bytes')
i=s.index('            spans.push((start, bytes));')
j=s.index('\n    }',i)
p.write_text(s[:i]+'''        }
        self.execute(Args::Borrowed(argv))'''+s[j:])
p=d/'tests/embedded_commands.rs'
p.write_text(p.read_text()+'\n'+Path('extra.rs').read_text())

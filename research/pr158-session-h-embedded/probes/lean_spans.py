from pathlib import Path
p=Path('src/byte_edit.rs')
s=p.read_text()
def edit(a,b):
    global s
    assert s.count(a)==1,a
    s=s.replace(a,b)
edit('    spans: SmallVec<[(usize, usize, usize); 3]>,\n    bytes: Vec<u8>,','''    // Segments consume the source in order, so only the destination and
    // length are independent. Use the saved space for small edits.
    spans: SmallVec<[(usize, usize); 3]>,
    bytes: SmallVec<[u8; 32]>,''')
edit('bytes: Vec::new(),','bytes: SmallVec::new(),')
edit('        let first = self.bytes.len();\n','')
edit('self.spans.push((offset, first, self.bytes.len()));','self.spans.push((offset, bytes.len()));')
edit('|&(other, first, last)| offset < other + (last - first) && other < end','|&(other, n)| offset < other + n && other < end')
edit('patch.spans.push((offset, at, end));','patch.spans.push((offset, len));')
edit('patch.bytes = bytes;','patch.bytes = SmallVec::from_vec(bytes);')
i=s.index('        let base = self.bytes.len();')
j=s.index('        Ok(true)',i)
s=s[:i]+'''        self.bytes.extend_from_slice(&next.bytes);
        self.spans.extend_from_slice(&next.spans);
'''+s[j:]
edit('/// Prepared payload and span bookkeeping, excluding spare capacity.', '''/// Logical redo charge, excluding spare capacity. The budget still
    /// counts destination, source start and source end for each segment.''')
edit('all(|&(offset, _, _)| offset >= length)','all(|&(offset, _)| offset >= length)')
edit('''        self.spans
            .iter()
            .map(|&(offset, first, last)| (offset, &self.bytes[first..last]))''','''        let mut rest = self.bytes.as_slice();
        self.spans.iter().map(move |&(offset, n)| {
            let (bytes, tail) = rest.split_at(n);
            rest = tail;
            (offset, bytes)
        })''')
p.write_text(s)

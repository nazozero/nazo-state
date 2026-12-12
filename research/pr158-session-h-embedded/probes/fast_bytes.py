from pathlib import Path
def before(path,key,code):
    p=Path(path);s=p.read_text()
    assert s.count(key)==1, (path,key)
    p.write_text(s.replace(key,code+key))
before("src/byte_memory/access.rs","    fn memory_usage(&self) -> std::io::Result<super::MemoryUsage>;",'''    /// Query the committed allocation used for admission without aggregating live data.
    fn memory_allocated(&self) -> std::io::Result<usize> {
        Ok(self.memory_usage()?.allocated_bytes)
    }
''')
before("src/byte_memory/access.rs","    fn memory_usage(&self) -> std::io::Result<super::MemoryUsage> {",'''    fn memory_allocated(&self) -> std::io::Result<usize> {
        Ok(self.totals.allocated())
    }
''')
before("src/durable.rs","    fn memory_usage(&self) -> io::Result<crate::MemoryUsage> {",'''    fn memory_allocated(&self) -> io::Result<usize> {
        self.healthy()?;
        crate::MemoryIntrospection::memory_allocated(&self.inner)
    }
''')
before("src/durable/publish_first.rs","    fn memory_usage(&self) -> io::Result<crate::MemoryUsage> {",'''    fn memory_allocated(&self) -> io::Result<usize> {
        crate::MemoryIntrospection::memory_allocated(&self.0)
    }
''')
p=Path("crates/nazo-state-server/src/memory_controls.rs")
s=p.read_text()
i=s.index("    pub(crate) fn over_limit(")
s=s[:i]+'''    fn allocated(db: &impl Engine) -> io::Result<usize> {
        match db.memory_view() {
            Some(store) => store.memory_allocated(),
            None => Ok(db.memory_usage()?.allocated_bytes),
        }
    }
'''+s[i:].replace("db.memory_usage()?.allocated_bytes","Self::allocated(db)?").replace("let usage = db.memory_usage()?;\n            if usage.allocated_bytes <= options.limit {","if Self::allocated(db)? <= options.limit {")
assert s.count("Self::allocated(db)?")==4
p.write_text(s)

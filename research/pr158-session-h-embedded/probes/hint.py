from pathlib import Path
p=Path('src/byte_memory/mod.rs')
s=p.read_text()
i=s.index('if self.search.generation() != 0 {',s.index('    pub(crate) fn try_native_put'))
s=s[:i]+'''// An observation is a reason to take the normal route immediately.
        // Admission still rechecks the table under its own guard.
        if self.search.generation() != 0 || self.access.config().mode != AccessMode::Disabled {'''+s[i+len('if self.search.generation() != 0 {'):]
p.write_text(s)

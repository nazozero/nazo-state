"""Controlled metadata identity reuse on the frozen A tree. No shared global cache."""
from pathlib import Path
import re,sys
src=Path(sys.argv[1])/'crates/nazo-state-server/src'
p=src/'client.rs'
s=p.read_text()
def change(a,b):
    global s
    assert s.count(a)==1,a
    s=s.replace(a,b)
change('    last_command: AtomicU64,','    last_command: AtomicUsize,')
change('            last_command: AtomicU64::new(0),','            last_command: AtomicUsize::new(usize::MAX),')
change("    command: &'static str,\n",'')
change('                command: "NULL",\n','')
start=s.index('    pub(crate) fn note_command(')
stop=s.index('    pub(crate) fn reset_options(',start)
aliases=re.findall('b"([a-z]+)"',s[start:stop])
assert len(aliases)==50 and 'ping' in aliases
s=s[:start]+'''    // The immutable command catalog is also the dictionary for CLIENT LIST.
    // Recheck the complete spelling before using the index for observations:
    // scripts and transactions can report a different, nested command. Never
    // reuse a family identity for one of its subcommands or for admission.
    #[inline]
    fn matching_verb(&self, verb: &[u8]) -> Option<(usize, &'static metadata::Metadata)> {
        let index = self.last_command.load(Ordering::Relaxed);
        let entry = metadata::names().get(index)?;
        (!entry.family && entry.lookup.as_bytes().eq_ignore_ascii_case(verb)).then_some((index, entry))
    }

    pub(crate) fn observed_command(&self, args: Args<'_>) -> Option<(usize, &'static metadata::Metadata)> {
        self.matching_verb(args.at(0)).or_else(|| metadata::resolve(args))
    }

    pub(crate) fn note_command(&self, args: Args<'_>) {
        if self.matching_verb(args.at(0)).is_some() {
            return;
        }
        if let Some((index, _)) = metadata::resolve(args) {
            self.last_command.store(index, Ordering::Release);
            return;
        }
        #[cfg(feature = "sentinel")]
        if crate::sentinel::enabled()
            && let Some(index) = SENTINEL_ATTEMPTS.iter().position(|s| s.as_bytes().eq_ignore_ascii_case(args.at(0)))
        {
            self.last_command.store(metadata::names().len() + index, Ordering::Release);
        }
    }

    fn command_name(&self) -> &'static str {
        let index = self.last_command.load(Ordering::Acquire);
        let catalog = metadata::names();
        if let Some(entry) = catalog.get(index) {
            return entry.lookup;
        }
        #[cfg(feature = "sentinel")]
        if let Some(name) = SENTINEL_ATTEMPTS.get(index - catalog.len()) {
            return name;
        }
        "NULL"
    }
''' +s[stop:]
start=s.index('        let packed = self.last_command.load(Ordering::Acquire);')
stop=s.index('        let redir = ',start)
s=s[:start]+'''        let command = self.command_name();
''' +s[stop:]
change('#[derive(Default)]\npub(crate) struct Registry', '''use crate::commands::metadata;

// Preserve the historical CLIENT LIST description of these attempts even
// when Sentinel rejects them. They never become registered commands.
#[cfg(feature = "sentinel")]
const SENTINEL_ATTEMPTS: &[&str] = &[''' +', '.join('"'+v+'"' for v in aliases)+'''];

#[derive(Default)]
pub(crate) struct Registry''')
p.write_text(s)
p=src/'diagnostics.rs'
s=p.read_text()
change('''fn command_index(args: Args<'_>) -> Option<usize> {
    let (index, metadata) = crate::commands::metadata::resolve(args)?;''', '''fn command_index(
    args: Args<'_>,
    resolved: Option<(usize, &'static crate::commands::metadata::Metadata)>,
) -> Option<usize> {
    let (index, metadata) = resolved?;''')
change('''        if reply.first() == Some(&b'-')
            && crate::commands::metadata::resolve(args).is_some_and(|(_, metadata)| {''','''        let resolved = client.observed_command(args);
        if reply.first() == Some(&b'-')
            && resolved.is_some_and(|(_, metadata)| {''')
assert s.count('let Some(index) = command_index(args) else {')==2
s=s.replace('let Some(index) = command_index(args) else {','let Some(index) = command_index(args, resolved) else {',1)
change('let Some(index) = command_index(args) else {','let Some(index) = command_index(args, crate::commands::metadata::resolve(args)) else {')
p.write_text(s)

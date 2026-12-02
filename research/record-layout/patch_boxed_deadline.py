#!/usr/bin/env python3
"""Ablation only. First TTL incurs a heap allocation; retain public source untouched."""
from pathlib import Path

def edit(file, changes):
    p=Path(file)
    text=p.read_text()
    for before, after in changes:
        assert text.count(before)==1,(p,before,text.count(before))
        text=text.replace(before,after)
    p.write_text(text)

edit("src/store.rs", [
    ("    pub(crate) expires_at: Option<Instant>,","    expires_at: Option<Box<Instant>>,"),
    ("""impl<K, V> Record<K, V> {
    #[inline]""", """impl<K, V> Record<K, V> {
    #[inline]
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.expires_at.as_deref().copied()
    }
    #[inline]
    fn set_deadline(&mut self, expires_at: Option<Instant>) {
        if let (Some(old), Some(new)) = (self.expires_at.as_deref_mut(), expires_at) {
            *old = new;
        } else {
            self.expires_at = expires_at.map(Box::new);
        }
    }
    #[inline]"""),
    ("""        self.expires_at
            .is_none_or(|deadline| Instant::now() < deadline)""","""        self.deadline()
            .is_none_or(|deadline| Instant::now() < deadline)"""),
    ("""        self.expires_at
            .is_none_or(|deadline| now < deadline)
            .then_some(EntryRef {
                value: &self.value,
                expires_at: self.expires_at,
            })""","""        let expires_at = self.deadline();
        expires_at
            .is_none_or(|deadline| now < deadline)
            .then_some(EntryRef {
                value: &self.value,
                expires_at,
            })"""),
    ("                e.expires_at\n                    .is_none_or","                e.deadline()\n                    .is_none_or"),
    ("        entry.expires_at = expires_at;\n        Ok(true)","        entry.set_deadline(expires_at);\n        Ok(true)"),
    ("            expires_at: e.expires_at,","            expires_at: e.deadline(),"),
    ("                    entry.expires_at = expires_at;","                    entry.set_deadline(expires_at);"),
    ("                            expires_at,\n                        },\n                        |e| e.hash,",
     "                            expires_at: expires_at.map(Box::new),\n                        },\n                        |e| e.hash,"),
    ("                        entry.expires_at = *expires_at;","                        entry.set_deadline(*expires_at);"),
    ("                                expires_at,\n                            },\n                            |e| e.hash,",
     "                                expires_at: expires_at.map(Box::new),\n                            },\n                            |e| e.hash,"),
    ("                    if let Some(deadline) = e.expires_at {","                    if let Some(deadline) = e.deadline() {"),
    ("(record.key, record.expires_at)","(record.key, record.deadline())"),
])
edit("src/store/batch.rs", [
    ("                previous.expires_at = None;", "                previous.set_deadline(None);"),
    ("(r.key, r.value, r.expires_at)", "(r.key, r.value, r.deadline())"),
])
edit("src/durable.rs", [
    ("                    .expires_at\n                    .is_some_and","                    .deadline()\n                    .is_some_and"),
    ("absolute_deadline(record.expires_at, wall, monotonic)?","absolute_deadline(record.deadline(), wall, monotonic)?"),
])

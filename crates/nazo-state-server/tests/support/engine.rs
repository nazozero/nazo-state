// Count every access and prevent decay while measuring internal reads.
pub(crate) const COUNT_ACCESSES: nazo_state::AccessConfig = nazo_state::AccessConfig {
    mode: nazo_state::AccessMode::Lfu,
    lfu_log_factor: 0,
    lfu_decay_minutes: 0,
};

// Pure forwarding only. Observation, role changes, admission and failures
// stay explicit in the individual test engines.
macro_rules! forward_mutations_and_reads {
    ($field:ident) => {
        fn update<R>(
            &self,
            key: &[u8],
            f: impl FnOnce(Option<nazo_state::EntryRef<'_, [u8]>>) -> (nazo_state::Change<Vec<u8>>, R),
        ) -> io::Result<R> {
            Engine::update(&self.$field, key, f)
        }
        fn put(&self, key: &[u8], val: &[u8], deadline: Option<std::time::Instant>) -> io::Result<()> {
            Engine::put(&self.$field, key, val, deadline)
        }
        fn delete(&self, key: &[u8]) -> io::Result<bool> {
            Engine::delete(&self.$field, key)
        }
        fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
            Engine::replace_many(&self.$field, entries)
        }
        fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
            Engine::remove_many(&self.$field, keys)
        }
        fn expire(&self, key: &[u8], deadline: Option<std::time::Instant>) -> io::Result<bool> {
            Engine::expire(&self.$field, key, deadline)
        }
        fn expire_if(
            &self,
            key: &[u8],
            at: Option<std::time::Instant>,
            accept: impl FnOnce(Option<std::time::Instant>) -> bool,
        ) -> io::Result<bool> {
            Engine::expire_if(&self.$field, key, at, accept)
        }
        fn sweep(&self) -> io::Result<()> {
            Engine::sweep(&self.$field)
        }
        fn read_many_dyn<R>(
            &self,
            keys: &[&[u8]],
            read: impl FnOnce(&[Option<&[u8]>]) -> R,
        ) -> io::Result<R> {
            Engine::read_many_dyn(&self.$field, keys, read)
        }
    };
}
pub(crate) use forward_mutations_and_reads;

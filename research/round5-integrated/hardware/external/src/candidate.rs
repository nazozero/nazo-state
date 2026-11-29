use crate::backend::{Backend, BenchResult, Job, Key, Outcome, Worker};
use crate::config::{Config, Workload};
use integrated_state::Store;
use std::collections::hash_map::RandomState;
use std::sync::Arc;
use std::time::Instant;

type Native<const F: bool, const C: bool, const S: bool, const P: bool, const H: u8> =
    Store<Key, Vec<u8>, RandomState, F, C, S, P, H>;

pub struct Candidate<
    const F: bool,
    const C: bool,
    const S: bool = false,
    const P: bool = false,
    const H: u8 = 0,
>(Arc<Native<F, C, S, P, H>>);
pub struct CandidateWorker<const F: bool, const C: bool, const S: bool, const P: bool, const H: u8>(
    Arc<Native<F, C, S, P, H>>,
);

impl<const F: bool, const C: bool, const S: bool, const P: bool, const H: u8>
    Candidate<F, C, S, P, H>
{
    pub fn new(c: &Config, keys: &[Key], payload: &[u8]) -> Self {
        let store = Store::with_shards(c.keys, c.shards);
        for key in keys {
            if c.workload == Workload::TtlRead {
                store.insert_until(*key, payload.to_vec(), Instant::now() + c.live_ttl());
            } else {
                store.insert(*key, payload.to_vec());
            }
        }
        Self(Arc::new(store))
    }
}

impl<const F: bool, const C: bool, const S: bool, const P: bool, const H: u8> Worker
    for CandidateWorker<F, C, S, P, H>
{
    #[inline]
    fn apply(&mut self, job: Job<'_>) -> BenchResult<Outcome> {
        let mut out = Outcome::default();
        match job.workload {
            Workload::Read | Workload::TtlRead => {
                out.checksum = self
                    .0
                    .read(job.key, |value| {
                        value.map(|v| v.len() as u64 + u64::from(v[0]) + u64::from(v[v.len() - 1]))
                    })
                    .ok_or("unexpected read miss")?;
            }
            Workload::Mixed50 if !job.write => {
                out.checksum = self
                    .0
                    .read(job.key, |value| {
                        value.map(|v| v.len() as u64 + u64::from(v[0]) + u64::from(v[v.len() - 1]))
                    })
                    .ok_or("unexpected read miss")?;
            }
            Workload::Write | Workload::Mixed50 => {
                self.0.insert(*job.key, job.payload.to_vec());
            }
            _ => return Err("unsupported external candidate operation".into()),
        }
        Ok(out)
    }
}

impl<const F: bool, const C: bool, const S: bool, const P: bool, const H: u8> Backend
    for Candidate<F, C, S, P, H>
{
    type Worker = CandidateWorker<F, C, S, P, H>;
    fn worker(&self) -> BenchResult<Self::Worker> {
        Ok(CandidateWorker(self.0.clone()))
    }
    fn maintain(&self) -> BenchResult<()> {
        self.0.sweep(self.0.shard_count());
        Ok(())
    }
    fn integer_sum(&self, _keys: &[Key]) -> BenchResult<i128> {
        Err("this screen compares byte operations only".into())
    }
}

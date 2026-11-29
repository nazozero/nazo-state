//! Monomorphic volatile byte baseline: same wrapper shape as candidate.rs.
use crate::backend::{Backend, BenchResult, Job, Key, Outcome, Worker};
use crate::config::{Config, Workload};
use nazo_state::Store;
use std::sync::Arc;
use std::time::Instant;

pub struct Baseline(Arc<Store<Key, Vec<u8>>>);
pub struct BaselineWorker(Arc<Store<Key, Vec<u8>>>);

impl Baseline {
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

impl Worker for BaselineWorker {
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
            _ => return Err("unsupported external baseline operation".into()),
        }
        Ok(out)
    }
}

impl Backend for Baseline {
    type Worker = BaselineWorker;
    fn worker(&self) -> BenchResult<Self::Worker> {
        Ok(BaselineWorker(self.0.clone()))
    }
    fn maintain(&self) -> BenchResult<()> {
        // This byte screen never starts maintenance; the operation is present
        // solely to satisfy the inherited generic Backend interface.
        Ok(())
    }
    fn integer_sum(&self, _keys: &[Key]) -> BenchResult<i128> {
        Err("this screen compares byte operations only".into())
    }
}

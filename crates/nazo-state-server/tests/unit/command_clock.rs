use super::*;
use crate::engine::{Engine, EngineSource, Memory, Persisted};
use crate::test_directory::Directory;
use std::{io, time::Duration};

#[test]
fn expiration_observes_the_command_instant_on_every_backend() -> io::Result<()> {
    fn check(db: &impl Engine) -> io::Result<()> {
        // Both observations are in the future relative to the host. A second
        // sample of Instant::now() would incorrectly see a live key at expiry.
        let at = Instant::now() + Duration::from_secs(3600);
        db.put(b"k", b"v", Some(at))?;
        let _clock = CommandClock::enter();
        for (sample, expected) in [(at - Duration::from_millis(1), Some(Some(at))), (at, None)] {
            CLOCK.set(State {
                active: true,
                sampled: Some(sample),
            });
            assert_eq!(db.expiration(b"k")?, expected);
        }
        Ok(())
    }
    let dir = Directory::new();
    check(&Memory::new(1))?;
    Persisted::<false>::open(dir.0.join("write"))?.with_engine(check)?;
    Persisted::<true>::open(dir.0.join("sync"))?.with_engine(check)
}

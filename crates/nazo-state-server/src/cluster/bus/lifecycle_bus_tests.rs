//! Local TCP/config-lock controls complement the owner/TLS tests. These are
//! candidate-only APIs; no parent implementation is fabricated for comparison.
use super::{Cluster, State, Wire, packet, receive, start_with_listener};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
const WAIT: Duration = Duration::from_secs(10);

struct Fixture {
    cluster: Option<Arc<Cluster>>,
    shared: Arc<crate::session::Waiters>,
    directory: PathBuf,
}
impl Fixture {
    fn new(address: SocketAddr) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nazo-cluster-lifecycle-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join("nodes.conf");
        let lock = std::fs::File::create(directory.join("nodes.lock")).unwrap();
        lock.try_lock().unwrap();
        let cluster = Arc::new(Cluster {
            state: Mutex::new(State::restore(&file, address, address.port()).unwrap()),
            bus: Arc::default(),
            file,
            timeout: Duration::from_secs(3600),
            broker: Default::default(),
            shards: Default::default(),
            _lock: lock,
            primary: Arc::default(),
            follower: Arc::default(),
        });
        cluster.save(&mut cluster.state.lock().unwrap()).unwrap();
        let shared = Arc::new(crate::session::Waiters::default());
        cluster.bind_service(&shared).unwrap();
        Self {
            cluster: Some(cluster),
            shared,
            directory,
        }
    }
    fn cluster(&self) -> &Arc<Cluster> {
        self.cluster.as_ref().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(cluster) = self.cluster.take() {
            cluster.request_stop();
            self.shared.reaper.request_stop();
            let _ = self.shared.reaper.join();
            let _ = cluster.join();
            drop(cluster);
        }
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn idle_listener_exits_with_external_arc_and_config_lock_has_separate_owner() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let mut fixture = Fixture::new(address);
    let external = fixture.cluster().clone();
    let (entered, ready) = mpsc::channel();
    *external.bus.accept_wait.lock().unwrap() = Some(entered);
    start_with_listener(&external, listener).unwrap();
    ready.recv_timeout(WAIT).unwrap();
    external.request_stop();
    let joined = external.join();
    let rebound = TcpListener::bind(address);
    let probe = std::fs::OpenOptions::new()
        .write(true)
        .open(fixture.directory.join("nodes.lock"))
        .unwrap();
    let still_locked = probe.try_lock().is_err();
    let repeated = external.join();
    drop(fixture.cluster.take());
    drop(external);
    let unlocked = probe.try_lock();
    drop(probe);
    assert!(joined.is_ok() && repeated.is_ok() && rebound.is_ok());
    assert!(still_locked && unlocked.is_ok());
}

#[test]
fn real_incoming_frames_stop_and_join_while_cluster_arc_is_retained() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = Fixture::new(address);
    start_with_listener(fixture.cluster(), listener).unwrap();
    let mut peer = TcpStream::connect_timeout(&address, WAIT).unwrap();
    peer.set_read_timeout(Some(WAIT)).unwrap();
    peer.set_write_timeout(Some(WAIT)).unwrap();
    // Ordinary self-identity heartbeat: it uses production framing/accept but
    // needs neither a synthetic engine nor a fresh routing/election scenario.
    let heartbeat = packet(fixture.cluster(), 0, false).unwrap();
    let observation = (|| -> io::Result<usize> {
        let mut replies = 0;
        for _ in 0..3 {
            peer.write_all(&heartbeat)?;
            let _ = receive(&mut peer)?;
            replies += 1;
        }
        Ok(replies)
    })();
    fixture.cluster().request_stop();
    let joined = fixture.cluster().join();
    let mut byte = [0];
    let eof = peer.read(&mut byte);
    assert_eq!(observation.unwrap(), 3);
    assert!(joined.is_ok());
    assert!(
        matches!(eof, Ok(0))
            || eof.is_err_and(|e| matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ))
    );
}

#[test]
fn real_outgoing_worker_joins_and_releases_socket_with_external_arc() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = Fixture::new(address);
    let mut poll = crate::native_io::Poller::new(1).unwrap();
    poll.add(
        crate::native_io::raw_socket(&listener),
        0,
        crate::native_io::READ,
    )
    .unwrap();
    let running = Arc::new(Mutex::new(std::collections::BTreeSet::new()));
    let weak = Arc::downgrade(fixture.cluster());
    let owner = fixture.cluster().bus.clone();
    fixture
        .cluster()
        .bus
        .spawn_dynamic(|launch| {
            super::spawn_outgoing(launch, &running, address, || {
                move || {
                    let _ = super::outgoing_loop(address, weak, owner);
                }
            })
        })
        .unwrap();
    let observation = (|| -> io::Result<TcpStream> {
        if poll.wait(WAIT.as_millis() as i32)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "outgoing connect oracle",
            ));
        }
        let (mut peer, _) = listener.accept()?;
        peer.set_nonblocking(false)?;
        peer.set_read_timeout(Some(WAIT))?;
        peer.set_write_timeout(Some(WAIT))?;
        let _ = receive(&mut peer)?;
        peer.write_all(&packet(fixture.cluster(), 1, false)?)?;
        // The second heartbeat proves the production outgoing loop advanced
        // through one complete reply before stop, retaining the same socket.
        let _ = receive(&mut peer)?;
        Ok(peer)
    })();
    fixture.cluster().request_stop();
    let joined = fixture.cluster().join();
    let mut peer = observation.unwrap();
    let eof = peer.read(&mut [0]);
    assert!(joined.is_ok() && running.lock().unwrap().is_empty());
    assert!(
        matches!(eof, Ok(0))
            || eof.is_err_and(|e| matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ))
    );
}

#[test]
fn failed_second_manager_is_joined_and_terminal_start_cannot_reopen_listener() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = Fixture::new(address);
    let failed = super::launch_tests::reject_next("nazo-cluster-gossip", || {
        start_with_listener(fixture.cluster(), listener)
    });
    // Observe ownership at the failed-start return boundary, before a second
    // join can repair a missing rollback join in the startup implementation.
    let immediate_rebind = TcpListener::bind(address);
    let released_before_cleanup = immediate_rebind.is_ok();
    let joined = fixture.cluster().join();
    let listener = immediate_rebind.unwrap_or_else(|_| TcpListener::bind(address).unwrap());
    let rejected = start_with_listener(fixture.cluster(), listener);
    let rebound = TcpListener::bind(address);
    assert!(
        failed.is_err()
            && released_before_cleanup
            && rejected.is_err()
            && joined.is_ok()
            && rebound.is_ok()
    );
}

#[test]
fn failed_manager_start_retries_successfully_on_the_same_cluster() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = Fixture::new(address);
    let failed = super::launch_tests::reject_next("nazo-cluster-gossip", || {
        start_with_listener(fixture.cluster(), listener)
    });
    // No supplemental stop/join or replacement Cluster precedes this retry.
    let retried = (|| -> io::Result<()> {
        let listener = TcpListener::bind(address)?;
        start_with_listener(fixture.cluster(), listener)?;
        let mut peer = TcpStream::connect_timeout(&address, WAIT)?;
        peer.set_read_timeout(Some(WAIT))?;
        peer.set_write_timeout(Some(WAIT))?;
        peer.write_all(&packet(fixture.cluster(), 0, false)?)?;
        let _ = receive(&mut peer)?;
        Ok(())
    })();
    fixture.cluster().request_stop();
    let joined = fixture.cluster().join();
    assert!(failed.is_err() && retried.is_ok() && joined.is_ok());
}

#[test]
fn continuing_tcp_frames_cancel_inside_read_exact_without_timeout_shortening() {
    struct Observe<'a> {
        wire: Wire<'a>,
        entered: Option<mpsc::Sender<()>>,
        release: mpsc::Receiver<()>,
    }
    impl Read for Observe<'_> {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let result = self.wire.read(bytes);
            if let Some(entered) = self.entered.take() {
                let _ = entered.send(());
                let _ = self.release.recv();
            }
            result
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = Fixture::new(address);
    let mut peer = TcpStream::connect_timeout(&address, WAIT).unwrap();
    peer.set_write_timeout(Some(WAIT)).unwrap();
    let (socket, _) = listener.accept().unwrap();
    let heartbeat = packet(fixture.cluster(), 0, false).unwrap();
    peer.write_all(&heartbeat).unwrap();
    peer.write_all(&heartbeat).unwrap();
    let (entered, ready) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let (report, reports) = mpsc::channel();
    let owner = fixture.cluster().bus.clone();
    fixture
        .cluster()
        .bus
        .spawn(|| {
            super::spawn_worker("nazo-cluster-wire-test", move || {
                let result = (|| -> io::Result<bool> {
                    let mut wire = Wire::new(socket, &owner)?;
                    wire.timeouts(Duration::from_secs(3), Duration::from_secs(3))?;
                    let _ = receive(&mut wire)?;
                    let mut observed = Observe {
                        wire,
                        entered: Some(entered),
                        release: released,
                    };
                    let stopped = receive(&mut observed)
                        .is_err_and(|error| error.kind() == io::ErrorKind::ConnectionAborted);
                    Ok(stopped)
                })();
                let _ = report.send(result);
            })
            .map(Some)
        })
        .unwrap();
    // Both valid frames are already available. Stop after the second header's
    // actual socket read, before read_exact's next underlying body read.
    let reached = ready.recv_timeout(WAIT);
    fixture.cluster().request_stop();
    drop(release); // also guarantees cleanup if the probe reports an error.
    let joined = fixture.cluster().join();
    let observed = reports.recv_timeout(WAIT);
    assert!(reached.is_ok() && joined.is_ok());
    assert!(observed.unwrap().unwrap());
}

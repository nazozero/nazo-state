//! Distribute newly accepted connections; all later I/O stays with their owner.
use super::*;
use native_io::{RawSocket, raw_socket};
#[cfg(windows)]
pub(super) use std::net::TcpStream as WakeStream;
#[cfg(unix)]
pub(super) use std::os::unix::net::UnixStream as WakeStream;
use std::sync::{
    Arc,
    atomic::{
        AtomicUsize,
        Ordering::{Relaxed, SeqCst},
    },
    mpsc,
};
use std::thread;

pub(super) struct Permit {
    total: Arc<AtomicUsize>,
    worker: Option<Arc<AtomicUsize>>,
}
// Reserved workers cannot receive another socket during a solitary sync.
// Assignment increments total before comparing worker loads. SeqCst pairs
// that order with reservation followed by the check of total below.
const RESERVED: usize = usize::MAX / 2;
pub(super) struct Reservation<'a>(&'a AtomicUsize);
impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(RESERVED, SeqCst);
    }
}
impl Permit {
    pub(super) fn reserve(&self) -> Option<Reservation<'_>> {
        let active = self.worker.as_deref()?;
        if self.total.load(Relaxed) != 1 {
            return None;
        }
        active
            .compare_exchange(1, RESERVED + 1, SeqCst, Relaxed)
            .ok()?;
        let reserved = Reservation(active);
        (self.total.load(SeqCst) == 1).then_some(reserved)
    }
    pub(super) fn acquire(waiters: &session::Waiters) -> Option<Self> {
        let total = &waiters.clients.active;
        total
            .try_update(SeqCst, Relaxed, |active| {
                (active < waiters.config.max_clients()).then_some(active + 1)
            })
            .ok()?;
        Some(Self {
            total: total.clone(),
            worker: None,
        })
    }
    fn assign(mut self, worker: &Arc<AtomicUsize>) -> Self {
        worker.fetch_add(1, Relaxed);
        self.worker = Some(worker.clone());
        self
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.total.fetch_sub(1, Relaxed);
        if let Some(worker) = &self.worker {
            worker.fetch_sub(1, Relaxed);
        }
    }
}

pub(super) fn reject(mut stream: TcpStream) {
    #[cfg(feature = "tls")]
    if crate::tls::enabled() {
        return;
    }
    let _ = stream.write_all(b"-ERR max number of clients reached\r\n");
}

type Admission = (TcpStream, Option<Permit>);

pub(super) enum Source {
    Listener(TcpListener),
    Assigned(WakeStream, mpsc::Receiver<(TcpStream, Permit)>),
}

impl Source {
    pub(super) fn fd(&self) -> RawSocket {
        match self {
            Self::Listener(s) => raw_socket(s),
            Self::Assigned(s, _) => raw_socket(s),
        }
    }

    pub(super) fn accept(&mut self) -> io::Result<Option<Admission>> {
        match self {
            Self::Listener(s) => s.accept().map(|(s, _)| Some((s, None))),
            Self::Assigned(wake, rx) => {
                // The dispatcher enqueues the socket before writing its wake byte.
                if wake.read(&mut [0])? == 0 {
                    return Ok(None);
                }
                let (stream, permit) = rx.try_recv().map_err(io::Error::other)?;
                Ok(Some((stream, Some(permit))))
            }
        }
    }
}

struct Worker {
    #[cfg(target_os = "linux")]
    tid: libc::pid_t,
    tx: mpsc::SyncSender<(TcpStream, Permit)>,
    wake: WakeStream,
    active: Arc<AtomicUsize>,
    last_assigned: u64,
    #[cfg(target_os = "linux")]
    nearby: Vec<i32>,
}

#[cfg(target_os = "linux")]
struct StopAccept<'a>(&'a TcpListener);
#[cfg(target_os = "linux")]
impl Drop for StopAccept<'_> {
    fn drop(&mut self) {
        // Wake the dispatcher on worker failure, including unwinding.
        unsafe {
            libc::shutdown(raw_socket(self.0), libc::SHUT_RD);
        }
    }
}

#[cfg(target_os = "linux")]
fn worker_cpus(count: usize) -> Vec<usize> {
    let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    if unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&mask), &mut mask) } != 0 {
        return Vec::new();
    }
    let cpus: Vec<_> = (0..libc::CPU_SETSIZE as usize)
        .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &mask) })
        .collect();
    if cpus.len() == count {
        cpus
    } else {
        Vec::new()
    }
}
#[cfg(target_os = "linux")]
fn bind_worker(cpus: &[usize]) -> bool {
    let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    unsafe {
        for &cpu in cpus {
            libc::CPU_SET(cpu, &mut mask);
        }
        libc::sched_setaffinity(0, std::mem::size_of_val(&mask), &mask) == 0
    }
}
#[cfg(target_os = "linux")]
fn siblings(cpu: usize) -> Vec<i32> {
    let mut result = vec![cpu as i32];
    if let Ok(text) = std::fs::read_to_string(format!(
        "/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list"
    )) {
        for range in text.trim().split(',') {
            let (start, end) = range.split_once('-').unwrap_or((range, range));
            if let (Ok(start), Ok(end)) = (start.parse::<i32>(), end.parse::<i32>()) {
                result.extend(start..=end);
            }
        }
    }
    result
}
#[cfg(target_os = "linux")]
fn incoming_cpu(stream: &TcpStream) -> i32 {
    let mut cpu: libc::c_int = -1;
    let mut len = std::mem::size_of_val(&cpu) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            raw_socket(stream),
            libc::SOL_SOCKET,
            libc::SO_INCOMING_CPU,
            (&mut cpu as *mut libc::c_int).cast(),
            &mut len,
        )
    } == 0
    {
        cpu
    } else {
        -1
    }
}

#[cfg(unix)]
pub(super) fn wake_pair() -> io::Result<(WakeStream, WakeStream)> {
    WakeStream::pair()
}

#[cfg(windows)]
pub(super) fn wake_pair() -> io::Result<(WakeStream, WakeStream)> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let writer = TcpStream::connect(listener.local_addr()?)?;
    writer.set_nodelay(true)?;
    let local = writer.local_addr()?;
    loop {
        let (reader, peer) = listener.accept()?;
        if peer == local {
            return Ok((writer, reader));
        }
    }
}

// On systems where shutdown(listener) cannot interrupt accept, the dispatcher
// monitors a separate socket. Any exiting worker signals EOF to the dispatcher.
#[cfg(not(target_os = "linux"))]
struct StopAccept<'a>(&'a WakeStream);
#[cfg(not(target_os = "linux"))]
impl Drop for StopAccept<'_> {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

pub(super) fn serve<E: EngineSource + Send + std::marker::Sync + 'static>(
    listener: TcpListener,
    db: E,
    limit: usize,
) -> io::Result<()> {
    let count = thread::available_parallelism()
        .map_or(1, usize::from)
        .max(if db.with_engine(|db| db.commit_port().is_some()) {
            2
        } else {
            1
        })
        .min(limit);
    if count == 1 {
        return reactor::serve(listener, db, limit);
    }
    #[cfg(target_os = "linux")]
    let cpus: Arc<[usize]> = worker_cpus(count).into();
    #[cfg(feature = "vector")]
    let linkers = (count >= 3).then(|| {
        #[cfg(target_os = "linux")]
        let allowed = cpus.clone();
        use nazo_state::native::vector::{Link, Linkers};
        Linkers::new(move || {
            #[cfg(target_os = "linux")]
            let allowed = allowed.clone();
            // The producer links inline on saturation. Leave one core for it.
            let helpers = (count - 1).min(3);
            start_workers("vector-link", helpers, 2 * helpers, move || {
                // Helpers otherwise inherit just the initiating reactor's CPU.
                #[cfg(target_os = "linux")]
                if !allowed.is_empty() {
                    bind_worker(&allowed);
                }
                Link::run
            })
        })
    });
    #[cfg(target_os = "linux")]
    let stop = &listener;
    #[cfg(not(target_os = "linux"))]
    let (signal, stopped) = wake_pair()?;
    #[cfg(not(target_os = "linux"))]
    let stop = &signal;
    #[cfg(not(target_os = "linux"))]
    let mut accept_poll = {
        listener.set_nonblocking(true)?;
        let mut poll = native_io::Poller::new(2)?;
        poll.add(raw_socket(&listener), 0, native_io::READ)?;
        poll.add(raw_socket(&stopped), 1, native_io::READ)?;
        poll
    };
    let broker = nazo_state::pubsub::PubSub::default();
    let (db, waiters) = crate::runtime::bind(db, listener.local_addr()?, broker.clone())?;
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(count);
        let mut joins = Vec::with_capacity(count);
        for id in 0..count {
            #[cfg(target_os = "linux")]
            let cpu = cpus.get(id).copied();
            #[cfg(all(target_os = "linux", target_pointer_width = "64", feature = "search"))]
            let placement = cpus.clone();
            let capacity = limit / count + usize::from(id < limit % count);
            let (tx, rx) = mpsc::sync_channel(capacity);
            let (wake, reader) = wake_pair()?;
            reader.set_nonblocking(true)?;
            let source = Source::Assigned(reader, rx);
            let (initialized, ready) = mpsc::sync_channel(0);
            let db = &*db;
            let broker = &broker;
            let waiters = &waiters;
            #[cfg(feature = "vector")]
            let linkers = linkers.clone();
            joins.push(
                thread::Builder::new()
                    .name(format!("nazo-io-{id}"))
                    .spawn_scoped(scope, move || {
                        let _stop = StopAccept(stop);
                        #[cfg(feature = "vector")]
                        if let Some(group) = linkers {
                            group.install();
                        }
                        #[cfg(target_os = "linux")]
                        let bound = cpu.is_some_and(|cpu| bind_worker(&[cpu]));
                        #[cfg(all(
                            target_os = "linux",
                            target_pointer_width = "64",
                            feature = "search"
                        ))]
                        if bound {
                            nazo_state::native::search::set_build_placement(count, move |offset| {
                                bind_worker(&[placement[(id + offset) % count]]);
                            });
                        }
                        db.with_engine(|db| {
                            reactor::run(source, db, broker, waiters, capacity, id == 0, || {
                                #[cfg(target_os = "linux")]
                                let placement = (bound, unsafe { libc::gettid() });
                                #[cfg(not(target_os = "linux"))]
                                let placement = ();
                                initialized.send(placement).map_err(io::Error::other)
                            })
                        })
                    })?,
            );
            // If startup failed, report the underlying OS error from this worker.
            let startup_error = |_| match joins.pop().expect("new worker").join() {
                Ok(Err(e)) => e,
                Ok(Ok(())) => io::Error::other("I/O worker exited during startup"),
                Err(_) => io::Error::other("I/O worker panicked during startup"),
            };
            #[cfg(target_os = "linux")]
            let (bound, tid) = ready.recv().map_err(startup_error)?;
            #[cfg(not(target_os = "linux"))]
            ready.recv().map_err(startup_error)?;
            workers.push(Worker {
                #[cfg(target_os = "linux")]
                tid,
                tx,
                wake,
                #[cfg(target_os = "linux")]
                nearby: cpu.filter(|_| bound).map(siblings).unwrap_or_default(),
                active: Arc::default(),
                last_assigned: 0,
            });
        }
        println!("{}", listener.local_addr()?);
        io::stdout().flush()?;
        #[cfg(target_os = "linux")]
        let next_socket = || listener.accept().map(|(s, _)| s);
        #[cfg(not(target_os = "linux"))]
        let next_socket = || loop {
            let count = accept_poll.wait(-1)?;
            let events = accept_poll.events().take(count);
            if events.into_iter().any(|(index, _)| index == 1) {
                return Err(io::Error::other("I/O worker stopped"));
            }
            match listener.accept() {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                result => break result.map(|(s, _)| s),
            }
        };
        let result = dispatch::<E::View<'static>>(next_socket, &mut workers, &waiters);
        drop(workers); // EOF wakes every surviving worker.
        for join in joins {
            join.join()
                .map_err(|_| io::Error::other("I/O worker panicked"))??;
        }
        result
    })
}

// A running service can lose its original CPU set. Several nonblocking
// reactors on one CPU only add runnable threads. Check placement at admission;
// existing sockets retain their owner and blocking engines retain parallel I/O.
#[cfg(target_os = "linux")]
fn colocated(workers: &[Worker]) -> bool {
    fn affinity(tid: libc::pid_t) -> Option<libc::cpu_set_t> {
        let mut mask = unsafe { std::mem::zeroed() };
        (unsafe { libc::sched_getaffinity(tid, std::mem::size_of_val(&mask), &mut mask) } == 0)
            .then_some(mask)
    }
    let Some(mask) = affinity(0) else {
        return false;
    };
    (unsafe { libc::CPU_COUNT(&mask) == 1 })
        && workers
            .iter()
            .all(|w| affinity(w.tid).is_some_and(|m| unsafe { libc::CPU_EQUAL(&m, &mask) }))
}

fn select_worker(
    workers: &[Worker],
    sync_each_write: bool,
    is_remote: impl Fn(&Worker) -> bool,
) -> Option<usize> {
    (0..workers.len()).min_by_key(|&i| {
        let w = &workers[i];
        let active = w.active.load(SeqCst);
        let remote = is_remote(w);
        // A Sync worker can be in fdatasync. Prefer a less loaded
        // worker before considering receive-CPU locality.
        let load = active + usize::from(!sync_each_write && remote);
        // A short-lived connection can move a round-robin cursor past an
        // idle owner. Break ties by when each worker last received a socket.
        (load, remote, active, w.last_assigned)
    })
}

fn dispatch<E: Engine>(
    mut next_socket: impl FnMut() -> io::Result<TcpStream>,
    workers: &mut [Worker],
    waiters: &session::Waiters,
) -> io::Result<()> {
    let mut ordinal = 0u64;
    loop {
        let stream = match next_socket() {
            Ok(s) => s,
            Err(_) if waiters.shutdown.stopped() => return Ok(()),
            Err(e) if native_io::accept_retry(&e) => continue,
            Err(e) if native_io::resource_pressure(&e) => {
                thread::sleep(MAINTENANCE);
                continue;
            }
            Err(e) => return Err(e),
        };
        let Some(permit) = Permit::acquire(waiters) else {
            reject(stream);
            continue;
        };
        #[cfg(target_os = "linux")]
        let selected = if !E::MAY_BLOCK && colocated(workers) {
            Some(0)
        } else {
            let incoming = incoming_cpu(&stream);
            select_worker(workers, E::SYNC_EACH_WRITE, |w| {
                !w.nearby.contains(&incoming)
            })
        };
        #[cfg(not(target_os = "linux"))]
        let selected = select_worker(workers, false, |_| false);
        if let Some(i) = selected {
            let w = &mut workers[i];
            ordinal = ordinal.wrapping_add(1);
            w.last_assigned = ordinal;
            let permit = permit.assign(&w.active);
            w.tx.send((stream, permit))
                .map_err(|_| io::Error::other("I/O worker stopped"))?;
            w.wake.write_all(&[1])?;
        }
    }
}

#[cfg(any(
    feature = "lua",
    feature = "vector",
    feature = "timeseries",
    all(feature = "search", feature = "cluster")
))]
/// Each service owns its pool. Release the receiver lock before executing
/// a task so workers can run concurrently.
pub(crate) fn start_workers<T: Send + 'static, F: Fn(T)>(
    name: &str,
    count: usize,
    capacity: usize,
    init: impl FnOnce() -> F + Clone + Send + 'static,
) -> std::io::Result<std::sync::mpsc::SyncSender<T>> {
    let (send, receive) = std::sync::mpsc::sync_channel(capacity);
    let receive = Arc::new(std::sync::Mutex::new(receive));
    for index in 0..count {
        let receive = receive.clone();
        let init = init.clone();
        std::thread::Builder::new()
            .name(format!("{name}-{index}"))
            .spawn(move || {
                let run = init();
                loop {
                    let task = receive.lock().unwrap().recv();
                    let Ok(task) = task else {
                        break;
                    };
                    run(task);
                }
            })?;
    }
    Ok(send)
}

#[cfg(test)]
#[path = "../tests/unit/admission.rs"]
mod tests;

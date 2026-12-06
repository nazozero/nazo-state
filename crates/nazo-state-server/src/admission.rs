//! Distribute newly accepted connections; all later I/O stays with their owner.
use super::*;
use std::os::fd::RawFd;
use std::os::unix::net::UnixStream;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
    mpsc,
};
use std::thread;

pub(super) struct Permit(Arc<AtomicUsize>);
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

type Admission = (TcpStream, Option<Permit>);

pub(super) enum Source {
    Listener(TcpListener),
    Assigned(UnixStream, mpsc::Receiver<(TcpStream, Permit)>),
}

impl Source {
    pub(super) fn fd(&self) -> RawFd {
        match self {
            Self::Listener(s) => s.as_raw_fd(),
            Self::Assigned(s, _) => s.as_raw_fd(),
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
    tid: libc::pid_t,
    tx: mpsc::SyncSender<(TcpStream, Permit)>,
    wake: UnixStream,
    active: Arc<AtomicUsize>,
    capacity: usize,
    nearby: Vec<i32>,
}

struct StopAccept<'a>(&'a TcpListener);
impl Drop for StopAccept<'_> {
    fn drop(&mut self) {
        // Wake the dispatcher on worker failure, including unwinding.
        unsafe {
            libc::shutdown(self.0.as_raw_fd(), libc::SHUT_RD);
        }
    }
}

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
fn bind_worker(cpu: usize) -> bool {
    let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::CPU_SET(cpu, &mut mask);
        libc::sched_setaffinity(0, std::mem::size_of_val(&mask), &mask) == 0
    }
}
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
fn incoming_cpu(stream: &TcpStream) -> i32 {
    let mut cpu: libc::c_int = -1;
    let mut len = std::mem::size_of_val(&cpu) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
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

pub(super) fn serve<E: Engine + std::marker::Sync>(
    listener: TcpListener,
    db: E,
    limit: usize,
) -> io::Result<()> {
    let count = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(limit);
    if count == 1 {
        return reactor::serve(listener, db, limit);
    }
    let cpus = worker_cpus(count);
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(count);
        let mut joins = Vec::with_capacity(count);
        for id in 0..count {
            let cpu = cpus.get(id).copied();
            let capacity = limit / count + usize::from(id < limit % count);
            let (tx, rx) = mpsc::sync_channel(capacity);
            let (wake, reader) = UnixStream::pair()?;
            reader.set_nonblocking(true)?;
            let source = Source::Assigned(reader, rx);
            let (initialized, ready) = mpsc::sync_channel(0);
            let (listener, db) = (&listener, &db);
            joins.push(
                thread::Builder::new()
                    .name(format!("nazo-io-{id}"))
                    .spawn_scoped(scope, move || {
                        if E::MAY_BLOCK {
                            crate::sync_group::bind_worker(id);
                        }
                        let _stop = StopAccept(listener);
                        let bound = cpu.is_some_and(bind_worker);
                        reactor::run(source, db, capacity, id == 0, || {
                            initialized
                                .send((bound, unsafe { libc::gettid() }))
                                .map_err(io::Error::other)
                        })
                    })?,
            );
            let (bound, tid) = ready.recv().map_err(io::Error::other)?;
            workers.push(Worker {
                tid,
                tx,
                wake,
                nearby: cpu.filter(|_| bound).map(siblings).unwrap_or_default(),
                active: Arc::default(),
                capacity,
            });
        }
        println!("{}", listener.local_addr()?);
        io::stdout().flush()?;
        let result = dispatch(&listener, &mut workers, !E::MAY_BLOCK);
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

fn dispatch(listener: &TcpListener, workers: &mut [Worker], nonblocking: bool) -> io::Result<()> {
    let mut next = 0;
    loop {
        let stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if reactor::accept_retry(&e) => continue,
            Err(e) if reactor::resource_pressure(&e) => {
                thread::sleep(MAINTENANCE);
                continue;
            }
            Err(e) => return Err(e),
        };
        let selected = if nonblocking && colocated(workers) {
            workers
                .iter()
                .position(|w| w.active.load(Relaxed) < w.capacity)
        } else {
            let incoming = incoming_cpu(&stream);
            (0..workers.len())
                .map(|i| (next + i) % workers.len())
                .filter_map(|i| {
                    let w = &workers[i];
                    let active = w.active.load(Relaxed);
                    let remote = !w.nearby.contains(&incoming);
                    // A blocking worker can be in fdatasync. Prefer a less loaded
                    // worker before considering receive-CPU locality.
                    let load = active + usize::from(nonblocking && remote);
                    (active < w.capacity).then_some((i, (load, remote, active)))
                })
                .min_by_key(|&(_, active)| active)
                .map(|(i, _)| i)
        };
        if let Some(i) = selected {
            next = (i + 1) % workers.len();
            let w = &mut workers[i];
            w.active.fetch_add(1, Relaxed);
            let permit = Permit(w.active.clone());
            w.tx.send((stream, permit))
                .map_err(|_| io::Error::other("I/O worker stopped"))?;
            w.wake.write_all(&[1])?;
        }
    }
}

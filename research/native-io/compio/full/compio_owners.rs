//! Fixed, independently attached runtime owners. Complete Accept on the admission
//! runtime before handing an unattached socket to its destination owner.
use super::*;
use compio_driver::{ToSharedFd, op::Accept};
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
use std::thread;

async fn accept_unattached(listener: &Listener) -> io::Result<TcpStream> {
    let fd = listener.to_shared_fd();
    #[cfg(unix)]
    {
        let op = Accept::new(fd.clone());
        let (result, extra) = compio_runtime::submit(op).with_extra().await;
        result.0?;
        extra.update_socket_state(&*fd);
        Ok(result.1.into_inner().0.into())
    }
    #[cfg(windows)]
    {
        use socket2::{Domain, Protocol, Socket, Type};
        let socket = Socket::new(Domain::for_address(listener.local_addr()?), Type::STREAM, Some(Protocol::TCP))?;
        let op = Accept::new(fd, socket);
        let result = compio_runtime::submit(op).await;
        result.0?;
        result.1.update_context()?;
        Ok(result.1.into_addr()?.0.into())
    }
}

struct Owner {
    active: Arc<AtomicUsize>,
    capacity: usize,
    tx: flume::Sender<TcpStream>,
}

struct OwnerExit(flume::Sender<usize>, usize);
impl Drop for OwnerExit {
    fn drop(&mut self) {
        // Wake a parked acceptor even when there are no further connection attempts.
        let _ = self.0.try_send(self.1);
    }
}

struct Permit(Arc<AtomicUsize>);

impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(super) fn serve<E: Engine + Send + Sync + 'static>(
    listener: TcpListener, db: E, limit: usize, workers: usize,
    driver: ProactorBuilder, want: Option<DriverType>, lazy: bool,
) -> io::Result<()> {
    let db = Arc::new(db);
    thread::scope(|scope| -> io::Result<()> {
        let mut owners = Vec::with_capacity(workers);
        let (exits, stopped) = flume::bounded::<usize>(1);
        for index in 0..workers {
            let capacity = limit / workers + usize::from(index < limit % workers);
            let active = Arc::new(AtomicUsize::new(0));
            let (tx, rx) = flume::bounded::<TcpStream>(capacity);
            owners.push(Owner {active: active.clone(), capacity, tx});
            let resident = db.clone();
            let worker_driver = driver.clone();
            let exit_tx = exits.clone();
            let (started, startup) = std::sync::mpsc::sync_channel(0);
            scope.spawn(move || {
                let runtime = match make_runtime(worker_driver, want) {
                    Err(err) => { let _ = started.send(Err(err)); return; }
                    Ok(rt) => rt,
                };
                if started.send(Ok(())).is_err() { return; }
                let _exit = OwnerExit(exit_tx, index);
                if E::MAY_BLOCK { crate::sync_group::bind_worker(index); }
                runtime.block_on(async move {
                    if index == 0 {
                        let maint = resident.clone();
                        spawn(async move {
                            loop {
                                time::sleep(MAINTENANCE).await;
                                if let Err(e) = maint.sweep() { eprintln!("maintenance: {e}"); break; }
                            }
                        }).detach();
                    }
                    let local = Rc::new(Cell::new(0));
                    while let Ok(socket) = rx.recv_async().await {
                        let permit = Permit(active.clone());
                        let socket = match Stream::from_std(socket) {
                            Ok(socket) => socket,
                            Err(e) if native_io::accept_retry(&e) || native_io::resource_pressure(&e) => continue,
                            Err(e) => { eprintln!("Compio owner {index} attaching accepted socket: {e}"); return; }
                        };
                        if socket.set_nodelay(true).is_err() { continue; }
                        local.set(local.get() + 1);
                        let local = local.clone();
                        let db = resident.clone();
                        spawn(async move {
                            let mut peer = Connection::from_socket(socket);
                            let _ = connection(&mut peer, db.as_ref(), &local, lazy).await;
                            let _ = peer.socket.close().await;
                            local.set(local.get() - 1);
                            drop(permit);
                        }).detach();
                    }
                });
            });
            startup.recv().map_err(io::Error::other)??;
        }
        drop(exits);
        let runtime = make_runtime(driver, want)?;
        eprintln!("Compio runtime {:?}, owners={workers}, lazy_timer={lazy}", runtime.driver_type());
        runtime.block_on(async move {
            let listen = Listener::from_std(listener)?;
            println!("{}", listen.local_addr()?);
            io::stdout().flush()?;
            let mut accepting = std::pin::pin!(async {
                loop {
                    let socket = match accept_unattached(&listen).await {
                        Ok(socket) => socket,
                        Err(e) if native_io::accept_retry(&e) => continue,
                        Err(e) if native_io::resource_pressure(&e) => { time::sleep(MAINTENANCE).await; continue; }
                        Err(e) => return Err(e),
                    };
                    let selected = owners.iter().filter_map(|o| {
                        let load = o.active.load(Ordering::Relaxed);
                        (load < o.capacity).then_some((load, o))
                    }).min_by_key(|(load, _)| *load);
                    if let Some((_, owner)) = selected {
                        owner.active.fetch_add(1, Ordering::Relaxed);
                        if owner.tx.try_send(socket).is_err() {
                            owner.active.fetch_sub(1, Ordering::Relaxed);
                            return Err(io::Error::other("fixed Compio owner stopped"));
                        }
                    }
                }
            });
            let mut stopped = std::pin::pin!(stopped.recv_async());
            std::future::poll_fn(|cx| {
                use std::task::Poll;
                if let Poll::Ready(exit) = stopped.as_mut().poll(cx) {
                    return Poll::Ready(Err(io::Error::other(format!("Compio owner exited: {exit:?}"))));
                }
                accepting.as_mut().poll(cx)
            }).await
        })
    })
}

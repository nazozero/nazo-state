//! Single-owner end-to-end Compio runtime study; shared protocol and storage execution.
#[path = "compio_owners.rs"]
mod owners;
use super::*;
use compio_buf::{IntoInner, IoBufExt};
use compio_driver::{DriverType, ProactorBuilder};
use compio_io::{AsyncRead, AsyncWrite};
use compio_net::{TcpListener as Listener, TcpStream as Stream};
use compio_runtime::{Runtime, spawn, time};
use std::{cell::Cell, future::Future, rc::Rc};

async fn limited<T>(deadline: Option<Instant>, future: impl Future<Output = T>) -> io::Result<T> {
    match deadline {
        Some(at) => time::timeout_at(at, future)
            .await
            .map_err(|_| io::ErrorKind::TimedOut.into()),
        None => Ok(future.await),
    }
}

async fn recv(peer: &mut Connection<Stream>, size: usize) -> io::Result<bool> {
    let len = peer.rx.len();
    if len + size > peer.rx.capacity() && peer.rx.capacity() >= MAX_FRAME / 2 {
        peer.rx.reserve_exact(MAX_FRAME - len);
    } else {
        peer.rx.reserve(size);
    }
    let buf = std::mem::take(&mut peer.rx).slice(len..len + size);
    let result = limited(
        peer.partial.map(|at| at + WAIT_LIMIT),
        (&peer.socket).read(buf),
    ).await?;
    peer.rx = result.1.into_inner();
    match result.0 {
        Ok(0) => peer.closing = true,
        Ok(n) => return Ok(n == size),
        Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
        Err(err) => return Err(err),
    }
    Ok(false)
}

async fn write_guard<T>(lazy: bool, deadline: &mut Option<Instant>, operation: impl Future<Output = T>) -> io::Result<T> {
    let mut op = std::pin::pin!(operation);
    if lazy && deadline.is_none() {
        use std::task::Poll;
        let first = std::future::poll_fn(|cx| Poll::Ready(op.as_mut().poll(cx))).await;
        if let Poll::Ready(done) = first { return Ok(done); }
    }
    let at = *deadline.get_or_insert_with(|| Instant::now() + WAIT_LIMIT);
    limited(Some(at), op).await
}

async fn connection<E: Engine>(peer: &mut Connection<Stream>, db: &E, active: &Cell<usize>, lazy: bool) -> io::Result<()> {
    loop {
        if !peer.buffered && !peer.closing {
            if let Some(size) = peer.receive_size()
                && recv(peer, size).await?
                && active.get() == 1 && db.grouped_input()
            {
                let cap = collect::BATCH_BYTES.saturating_sub(peer.rx.len() - peer.decoder.start)
                    .min(MAX_FRAME - peer.rx.len()).min(REPLY_BATCH);
                if cap != 0 && let Ok(available) = native_io::bytes_available(&peer.socket)
                    && available != 0 && recv(peer, cap.min(available)).await.is_err() {
                    peer.closing = true;
                }
            }
        }
        // Borrowed values are encoded into the connection's owned reply before awaiting SEND.
        peer.execute(db, |_| None)?;
        let mut sent = 0;
        let mut deadline = (!lazy).then(|| Instant::now() + WAIT_LIMIT);
        while sent < peer.tx.len() {
            let result = write_guard(lazy, &mut deadline, (&peer.socket).write(std::mem::take(&mut peer.tx).slice(sent..))).await?;
            peer.tx = result.1.into_inner();
            match result.0 {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    sent += n;
                    deadline = (!lazy).then(|| Instant::now() + WAIT_LIMIT);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        if peer.tx.capacity() > RETAIN_BUFFER {
            peer.tx = Vec::new();
        } else {
            peer.tx.clear();
        }
        if peer.closing {
            return Ok(());
        }
        if peer.buffered {
            // Preserve the command budget when the driver completes immediately.
            let mut yielded = false;
            std::future::poll_fn(|cx| {
                if std::mem::replace(&mut yielded, true) {
                    std::task::Poll::Ready(())
                } else {
                    cx.waker().wake_by_ref();
                    std::task::Poll::Pending
                }
            }).await;
        }
    }
}

fn make_runtime(driver: ProactorBuilder, want: Option<DriverType>) -> io::Result<Runtime> {
    let runtime = Runtime::builder().with_proactor(driver).build()?;
    if want.is_some_and(|w| w != runtime.driver_type()) {
        return Err(io::Error::other("forced Compio driver unavailable"));
    }
    Ok(runtime)
}

pub(crate) fn serve<E: Engine + Send + Sync + 'static>(listener: TcpListener, db: E, limit: usize) -> io::Result<()> {
    let mut driver = ProactorBuilder::new();
    let forced = std::env::var("NAZO_COMPIO_DRIVER").ok();
    let want = match forced.as_deref() {
        None | Some("auto") => None,
        Some("poll") => Some(DriverType::Poll),
        Some("uring") => Some(DriverType::IoUring),
        Some("iocp") => Some(DriverType::IOCP),
        Some(_) => return Err(io::ErrorKind::InvalidInput.into()),
    };
    if let Some(want) = want { driver.driver_type(want); }
    let lazy = match std::env::var("NAZO_COMPIO_TIMER").as_deref() {
        Ok("lazy") => true,
        Err(_) | Ok("eager") => false,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let requested = std::env::var("NAZO_COMPIO_OWNERS").unwrap_or_else(|_| "1".into());
    let count = if requested == "auto" {
        std::thread::available_parallelism()?.get()
    } else {
        requested.parse::<usize>().map_err(io::Error::other)?
    };
    if count == 0 { return Err(io::ErrorKind::InvalidInput.into()); }
    let count = count.min(limit);
    if count > 1 {
        return owners::serve(listener, db, limit, count, driver, want, lazy);
    }
    let runtime = make_runtime(driver, want)?;
    eprintln!("Compio runtime {:?}, owners=1, lazy_timer={lazy}", runtime.driver_type());
    runtime.block_on(async move {
        let listener = Listener::from_std(listener)?;
        let db = Rc::new(db);
        let maintenance = db.clone();
        spawn(async move {
            loop {
                time::sleep(MAINTENANCE).await;
                if let Err(e) = maintenance.sweep() {
                    eprintln!("maintenance: {e}");
                    return;
                }
            }
        }).detach();
        let active = Rc::new(Cell::new(0usize));
        println!("{}", listener.local_addr()?);
        io::stdout().flush()?;
        loop {
            let socket = match listener.accept().await {
                Ok((socket, _)) => socket,
                Err(e) if native_io::accept_retry(&e) => continue,
                Err(e) if native_io::resource_pressure(&e) => {
                    time::sleep(MAINTENANCE).await;
                    continue;
                }
                Err(e) => return Err(e),
            };
            if active.get() == limit || socket.set_nodelay(true).is_err() {
                let _ = socket.close().await;
                continue;
            }
            active.set(active.get() + 1);
            let owners = active.clone();
            let db = db.clone();
            spawn(async move {
                let mut peer = Connection::from_socket(socket);
                let _ = connection(&mut peer, db.as_ref(), owners.as_ref(), lazy).await;
                // Completion, cancellation and socket ownership retire before admission is recycled.
                let _ = peer.socket.close().await;
                owners.set(owners.get() - 1);
            }).detach();
        }
    })
}

"""Apply the full Compio owner to the frozen #153 protocol and broker contract."""
import importlib.util
from pathlib import Path
import shutil
import sys


HERE = Path(__file__).resolve().parent


def change(path, before, after):
    s = path.read_text()
    if s.count(before) != 1:
        raise ValueError(f"unexpected source in {path.name}: {before!r}")
    path.write_text(s.replace(before, after))


def apply(tree, upstream):
    spec = importlib.util.spec_from_file_location("baseline", HERE.parent / "full" / "apply.py")
    old = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(old)
    old.apply(tree, upstream)
    src = tree / "crates/nazo-state-server/src"
    main = src / "main.rs"
    change(main, "if self.execute(db, |s| Some(s))?", "if self.execute(db, delivery, slot, |s| Some(s))?")
    change(main, "fn execute<E: Engine>(&mut self, db: &E, direct_socket:",
           "fn execute<E: Engine>(&mut self, db: &E, delivery: &mut session::Delivery<'_>, slot: usize, direct_socket:")
    change(main, "send_large_array(\n                                                &self.socket,",
                 "send_large_array(\n                                                socket,")

    session = src / "session.rs"
    change(session, "    pipe: Option<(WakeStream, Arc<Wake>)>,", """    pipe: Option<(WakeStream, Arc<Wake>)>,
    task: bool,
    signals: Option<(flume::Sender<()>, flume::Receiver<()>)>,""")
    change(session, "Self { broker, pipe: None }", "Self { broker, pipe: None, task: false, signals: None }")
    change(session, "    fn subscriber(&mut self, slot: usize) -> io::Result<Subscription> {", """
    pub(super) fn for_task(broker: &'a PubSub) -> Self {
        Self { task: true, ..Self::new(broker) }
    }
    pub(super) fn signals(&self) -> &flume::Receiver<()> {
        &self.signals.as_ref().expect("active subscriber has notifications").1
    }
    pub(super) fn release_signals(&mut self) { self.signals = None; }

    fn subscriber(&mut self, slot: usize) -> io::Result<Subscription> {
        if self.task {
            let tx = self.signals.get_or_insert_with(|| flume::bounded(1)).0.clone();
            // One wake per empty-to-ready transition. Production's bounded inbox
            // owns the payloads and enforces the slow-consumer policy.
            return Ok(self.broker.subscriber(resp::MAX_FRAME, move || { let _ = tx.try_send(()); }));
        }""")
    change(session, "    fn subscribed(&self) -> bool {", """    pub(super) fn has_inbox(&self) -> bool {
        self.sub.is_some()
    }
    fn subscribed(&self) -> bool {""")

    full = src / "compio_full.rs"
    change(full, "mod owners;", 'mod owners;\n#[path = "compio_subscriber.rs"]\nmod subscriber;')
    change(full, "db: &E, active: &Cell<usize>, lazy: bool) -> io::Result<()> {\n    loop {\n        if !peer.buffered && !peer.closing {",
           """db: &E, active: &Cell<usize>, lazy: bool, broker: &nazo_state::pubsub::PubSub) -> io::Result<()> {
    let mut delivery = session::Delivery::for_task(broker);
    let mut incoming = subscriber::Incoming::new();
    loop {
        peer.pushes = peer.session.drain(&mut peer.tx)?;
        if !peer.buffered && !peer.closing && peer.tx.is_empty() {
            if peer.session.has_inbox() {
                if !incoming.readable(&peer.socket, delivery.signals(), peer.partial.map(|at| at + WAIT_LIMIT)).await? {
                    continue;
                }
            } else {
                delivery.release_signals();
            }""")
    change(full, "    loop {\n        peer.pushes = peer.session.drain(&mut peer.tx)?;",
           """    loop {
        if peer.partial.is_some_and(|at| at.elapsed() >= WAIT_LIMIT) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        peer.pushes = peer.session.drain(&mut peer.tx)?;""")
    change(full, "deadline: &mut Option<Instant>, operation:", "deadline: &mut Option<Instant>, partial: Option<Instant>, operation:")
    change(full, "    limited(Some(at), op).await", "    limited(Some(partial.map_or(at, |p| p.min(at))), op).await")
    change(full, "write_guard(lazy, &mut deadline, (&peer.socket).write(",
                 "write_guard(lazy, &mut deadline, peer.partial.map(|at| at + WAIT_LIMIT), (&peer.socket).write(")
    change(full, "        peer.execute(db, |_| None)?;", """        if !peer.session.ack_pending() {
            peer.execute(db, &mut delivery, 0, |_| None)?;
        }""")
    change(full, "        if peer.buffered {", "        if peer.buffered || peer.pushes {")
    change(full, "        let db = Rc::new(db);", "        let db = Rc::new(db);\n        let broker = nazo_state::pubsub::PubSub::default();")
    change(full, "            let db = db.clone();", "            let db = db.clone();\n            let broker = broker.clone();")
    change(full, "owners.as_ref(), lazy).await;", "owners.as_ref(), lazy, &broker).await;")

    owners = src / "compio_owners.rs"
    change(owners, "    let db = Arc::new(db);", "    let db = Arc::new(db);\n    let broker = nazo_state::pubsub::PubSub::default();")
    change(owners, "            let resident = db.clone();", "            let resident = db.clone();\n            let broker = broker.clone();")
    change(owners, "                        let db = resident.clone();", "                        let db = resident.clone();\n                        let broker = broker.clone();")
    change(owners, "db.as_ref(), &local, lazy).await;", "db.as_ref(), &local, lazy, &broker).await;")
    shutil.copyfile(HERE / "subscriber.rs", src / "compio_subscriber.rs")


if __name__ == "__main__":
    apply(*(Path(x).resolve() for x in sys.argv[1:]))

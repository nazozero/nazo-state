use std::sync::{Mutex, Arc};
fn fence<R>(f: impl FnOnce() -> R) -> R { f() }
fn main() {
 let owner=Mutex::new(Some(Arc::new(13)));
 let mut factory=owner.lock().unwrap();
 let _shared=factory.as_ref().unwrap().clone();
 fence(|| {
  let starter=factory.as_mut().unwrap();
  let source=starter.clone();
  assert_eq!(*source,13);
  *factory=None;
 });
}

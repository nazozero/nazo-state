//! The row is addressed by an exact byte-prefix quotient and a lossless inline residue.
//! A prefix owns one row directly until a second distinct residue joins it.
use super::{Dictionary, Value};
use std::collections::HashMap;
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Tail<const R: usize> {
    bytes: [u8; R],
    len: u8,
}
impl<const R: usize> Tail<R> {
    fn split(key: &[u8]) -> (&[u8], Self) {
        let cut = key.len().saturating_sub(R);
        let (prefix, suffix) = key.split_at(cut);
        let mut bytes = [0; R];
        bytes[..suffix.len()].copy_from_slice(suffix);
        (
            prefix,
            Self {
                bytes,
                len: suffix.len() as u8,
            },
        )
    }
}
enum Group<const R: usize> {
    One(Tail<R>, Value),
    Many(Box<HashMap<Tail<R>, Value>>),
}
pub(super) struct Quotient<const R: usize> {
    groups: HashMap<Box<[u8]>, Group<R>>,
}
impl<const R: usize> Quotient<R> {
    pub fn new() -> Self {
        assert!(R > 0 && R <= 255);
        Self {
            groups: HashMap::new(),
        }
    }
}
impl<const R: usize> Dictionary for Quotient<R> {
    fn read<T>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> T) -> T {
        let (prefix, tail) = Tail::split(k);
        let Some(group) = self.groups.get(prefix) else {
            return f(None);
        };
        f(match group {
            Group::One(t, v) => (*t == tail).then_some(v.as_ref()),
            Group::Many(map) => map.get(&tail).map(AsRef::as_ref),
        })
    }
    fn put(&mut self, k: &[u8], v: Value) {
        let (prefix, tail) = Tail::split(k);
        let Some(group) = self.groups.get_mut(prefix) else {
            self.groups.insert(prefix.into(), Group::One(tail, v));
            return;
        };
        match group {
            Group::One(t, old) if *t == tail => *old = v,
            Group::One(t, old) => {
                let prev = std::mem::take(old);
                *group = Group::Many(Box::new(HashMap::from([(*t, prev), (tail, v)])));
            }
            Group::Many(map) => {
                map.insert(tail, v);
            }
        }
    }
    fn remove(&mut self, k: &[u8]) -> Option<Value> {
        let (prefix, tail) = Tail::split(k);
        let group = self.groups.get_mut(prefix)?;
        match group {
            Group::One(t, _) if *t != tail => None,
            Group::One(..) => match self.groups.remove(prefix)? {
                Group::One(_, v) => Some(v),
                _ => unreachable!(),
            },
            Group::Many(map) => {
                let retired = map.remove(&tail)?;
                if map.len() == 1 {
                    let (only, v) = map.drain().next().unwrap();
                    *group = Group::One(only, v);
                }
                Some(retired)
            }
        }
    }
    fn storage(&self) -> (usize, usize, usize) {
        let mut logical = 0;
        let mut cap = 0;
        for (prefix, group) in &self.groups {
            logical += prefix.len();
            cap += prefix.len();
            match group {
                Group::One(t, _) => {
                    logical += t.len as usize;
                    cap += R;
                }
                Group::Many(map) => {
                    logical += map.keys().map(|t| t.len as usize).sum::<usize>();
                    cap += R * map.capacity();
                }
            }
        }
        (logical, cap, self.groups.len())
    }
}

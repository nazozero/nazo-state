use super::{
    Change, Native, NativeBackend, invalid,
    ordered::{self, Ordered},
    packed::Pack,
};
use std::{collections::BTreeSet, io};
const SET: u8 = b's';
impl<B: NativeBackend> Native<B> {
    pub fn sadd(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        self.change_set(key, members, true)
    }
    pub fn srem(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        self.change_set(key, members, false)
    }
    fn change_set(&self, key: &[u8], members: &[&[u8]], add: bool) -> io::Result<usize> {
        if members.is_empty() {
            return Err(invalid("set operation requires at least one member"));
        }
        self.edit(key, |v| {
            let old = Ordered::open(v, SET)?;
            if let [member] = members {
                return old.edit_one(SET, member, add.then_some([*member]));
            }
            let mut data = old.pack;
            let mut all = BTreeSet::new();
            for _ in 0..data.count {
                all.insert(data.one()?);
            }
            data.done()?;
            let before = all.len();
            for &member in members {
                if add {
                    all.insert(member);
                } else {
                    all.remove(member);
                }
            }
            let changed = before.abs_diff(all.len());
            if changed == 0 {
                return Ok((Change::Keep, 0));
            }
            Ok((
                ordered::write(SET, all.len(), all.into_iter().map(|member| [member]))?,
                changed,
            ))
        })
    }
    pub fn scard(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |v| Ok(Ordered::open(v, SET)?.pack.count))?
    }
    pub fn sismember(&self, key: &[u8], member: &[u8]) -> io::Result<bool> {
        self.0.native_read(key, |v| {
            if Ordered::is_indexed(v, SET) {
                return Ok(Ordered::find_indexed::<1>(v, SET, member)?.is_some());
            }
            let mut data = Pack::open(v, SET)?;
            for _ in 0..data.count {
                let element = data.one()?;
                if element >= member {
                    return Ok(element == member);
                }
            }
            Ok(false)
        })?
    }
    pub fn visit_smembers(
        &self,
        key: &[u8],
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            let mut data = Ordered::open(v, SET)?.pack;
            for _ in 0..data.count {
                visit(data.one()?)?;
            }
            data.done()?;
            Ok(data.count)
        })?
    }
    pub fn smembers(&self, key: &[u8]) -> io::Result<Vec<Vec<u8>>> {
        let mut members = Vec::new();
        self.visit_smembers(key, |member| {
            members.push(member.to_vec());
            Ok(())
        })?;
        Ok(members)
    }
}

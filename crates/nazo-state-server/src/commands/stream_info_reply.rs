//! Bounded XINFO projection. The shared native visitor supplies typed fields,
//! and a compact arena keeps them valid across the script/Function boundary.
use super::InfoOutput;
use crate::{commands::ReplyLimits, resp, resp_codec::RespVersion};
use std::{io, ops::Range};
pub(crate) enum InfoAtom {
    Array(usize),
    Map(usize),
    Bytes(Range<usize>),
    Integer(i64),
    Nil,
}
pub(crate) struct InfoPage {
    pub(crate) atoms: Vec<InfoAtom>,
    pub(crate) bytes: Vec<u8>,
    wire: usize,
    limits: ReplyLimits,
}
impl InfoPage {
    pub(super) fn new(map: bool, limits: ReplyLimits) -> Self {
        Self {
            atoms: vec![if map {
                InfoAtom::Map(0)
            } else {
                InfoAtom::Array(0)
            }],
            bytes: Vec::new(),
            wire: 8,
            limits,
        }
    }
    fn room(&self) -> io::Result<()> {
        if self.atoms.len() > self.limits.nodes || self.wire > self.limits.frame_bytes {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR script command reply exceeds budget",
            ))
        } else {
            Ok(())
        }
    }
    fn push(&mut self, atom: InfoAtom, wire: usize) -> io::Result<()> {
        self.wire = self.wire.saturating_add(wire);
        self.room()?;
        if self.atoms.len() >= self.limits.nodes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR script command reply exceeds budget",
            ));
        }
        self.atoms.push(atom);
        Ok(())
    }
    pub(super) fn finish(&mut self, n: usize) -> io::Result<()> {
        self.atoms[0] = match self.atoms[0] {
            InfoAtom::Map(_) => InfoAtom::Map(n),
            _ => InfoAtom::Array(n),
        };
        self.room()
    }
    pub(crate) fn wire_bound(&self) -> usize {
        self.wire
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>, v: RespVersion) {
        for atom in &self.atoms {
            match atom {
                InfoAtom::Array(n) => resp::array(out, *n),
                InfoAtom::Map(n) => resp::aggregate_header(out, b'%', *n),
                InfoAtom::Bytes(span) => {
                    resp::bulk(out, Some(&self.bytes[span.clone()]));
                }
                InfoAtom::Integer(n) => super::int(out, *n),
                InfoAtom::Nil => out.extend_from_slice(resp::nil(v)),
            }
        }
    }
}
impl InfoOutput for InfoPage {
    fn header(&mut self, n: usize) -> io::Result<()> {
        self.push(InfoAtom::Array(n), resp::decimal_digits(n) + 3)
    }
    fn map(&mut self, v: RespVersion, n: usize) -> io::Result<()> {
        if v == RespVersion::Resp3 {
            self.push(InfoAtom::Map(n), resp::decimal_digits(n) + 3)
        } else {
            self.header(n * 2)
        }
    }
    fn bytes(&mut self, value: &[u8]) -> io::Result<()> {
        if value.len() > self.limits.value_bytes || self.atoms.len() >= self.limits.nodes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR script command reply exceeds budget",
            ));
        }
        let start = self.bytes.len();
        self.wire = self
            .wire
            .saturating_add(value.len() + resp::decimal_digits(value.len()) + 5);
        self.room()?;
        self.bytes.extend_from_slice(value);
        self.push(InfoAtom::Bytes(start..self.bytes.len()), 0)
    }
    fn number(&mut self, n: i64) -> io::Result<()> {
        self.push(InfoAtom::Integer(n), 24)
    }
    fn nil(&mut self, _: RespVersion) -> io::Result<()> {
        self.push(InfoAtom::Nil, 5)
    }
}

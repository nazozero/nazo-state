//! Query Engine index catalog and RESP command admission. Only FT commands take
//! the catalog lock. Schemas live in the same WAL as their source documents.
mod catalog;
mod definition;
mod info;
mod query;

use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::{DatabaseId, native::search::SearchIndex};
use std::{collections::BTreeMap, io, sync::Mutex};

// All logical keys beginning with ff have at least nine physical prefix bytes.
const CATALOG: &[u8] = b"\xffFT";
type Indices = BTreeMap<Vec<u8>, SearchIndex>;
#[derive(Default)]
pub(super) struct Catalog(Mutex<catalog::State>);

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}
fn parse_usize(raw: &[u8]) -> io::Result<usize> {
    std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| invalid("ERR expected positive integer"))
}

struct Cursor<'a> {
    a: Args<'a>,
    i: usize,
}
impl<'a> Cursor<'a> {
    fn get(&mut self) -> io::Result<&'a [u8]> {
        let v = self
            .a
            .get(self.i)
            .ok_or_else(|| invalid("ERR missing command argument"))?;
        self.i += 1;
        Ok(v)
    }
    fn eat(&mut self, name: &[u8]) -> bool {
        if self
            .a
            .get(self.i)
            .is_some_and(|v| v.eq_ignore_ascii_case(name))
        {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn number(&mut self) -> io::Result<usize> {
        parse_usize(self.get()?)
    }
    fn more(&self) -> bool {
        self.i < self.a.len()
    }
    fn end(&self, n: usize) -> io::Result<usize> {
        self.i
            .checked_add(n)
            .filter(|&end| end <= self.a.len())
            .ok_or_else(|| invalid("ERR invalid argument count"))
    }
}
fn header(out: &mut Vec<u8>, marker: u8, n: usize) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], marker, n as i64));
}
fn missing(name: &[u8]) -> io::Error {
    invalid(format!(
        "SEARCH_INDEX_NOT_FOUND Index not found: {}",
        String::from_utf8_lossy(name)
    ))
}
fn execute(
    db: &impl Engine,
    id: DatabaseId,
    a: Args<'_>,
    v: RespVersion,
    catalog: &Catalog,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let verb = a.at(0);
    let mut state = catalog.0.lock().unwrap_or_else(|p| p.into_inner());
    state.reload(db)?;
    if verb.eq_ignore_ascii_case(b"FT._LIST") {
        if a.len() != 1 {
            return Err(invalid(
                "ERR wrong number of arguments for 'ft._list' command",
            ));
        }
        header(
            out,
            if v == RespVersion::Resp3 { b'~' } else { b'*' },
            state.indices.len(),
        );
        for name in state.indices.keys() {
            out.push(b'+');
            out.extend(
                name.iter()
                    .map(|&c| if matches!(c, b'\r' | b'\n') { b' ' } else { c }),
            );
            out.extend_from_slice(b"\r\n");
        }
    } else {
        let Some(name) = a.get(1) else {
            resp::wrong_arity(out, verb);
            return Ok(());
        };
        if verb.eq_ignore_ascii_case(b"FT.CREATE") {
            if id.0 != 0 {
                return Err(invalid("Cannot create index on db != 0"));
            }
            if state.indices.contains_key(name) {
                return Err(invalid("SEARCH_INDEX_EXISTS Index already exists"));
            }
            let index = SearchIndex::new(definition::parse(name, Cursor { a, i: 2 })?)?;
            let aliases = state.aliases.clone();
            state.save(db, Some((name, index.schema())), None, &aliases)?;
            state.indices.insert(name.to_vec(), index);
            out.extend_from_slice(resp::OK);
        } else if verb.eq_ignore_ascii_case(b"FT.DROPINDEX") {
            if a.len() != 2 {
                return Err(invalid("ERR unsupported FT.DROPINDEX option"));
            }
            let canonical = state.resolve(name).to_vec();
            if !state.indices.contains_key(&canonical) {
                return Err(missing(name));
            }
            let mut aliases = state.aliases.clone();
            aliases.retain(|_, v| *v != canonical);
            state.save(db, None, Some(&canonical), &aliases)?;
            state.indices.remove(&canonical);
            state.aliases = aliases;
            out.extend_from_slice(resp::OK);
        } else if verb.eq_ignore_ascii_case(b"FT.ALIASADD")
            || verb.eq_ignore_ascii_case(b"FT.ALIASUPDATE")
            || verb.eq_ignore_ascii_case(b"FT.ALIASDEL")
        {
            let mut aliases = state.aliases.clone();
            if verb.eq_ignore_ascii_case(b"FT.ALIASDEL") {
                if a.len() != 2 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                if aliases.remove(name).is_none() {
                    if state.indices.contains_key(name) {
                        return Err(invalid(
                            "SEARCH_INDEX_NOT_FOUND Alias does not belong to provided spec",
                        ));
                    }
                    return Err(invalid("Alias does not exist"));
                }
            } else {
                if a.len() != 3 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                let target = a.at(2);
                if !state.indices.contains_key(target) {
                    if aliases.contains_key(target) {
                        return Err(invalid(
                            "SEARCH_INDEX_NOT_FOUND Unknown index name (or name is an alias itself)",
                        ));
                    }
                    return Err(missing(target));
                }
                if state.indices.contains_key(name) {
                    if verb.eq_ignore_ascii_case(b"FT.ALIASUPDATE") {
                        return Err(invalid(
                            "SEARCH_INDEX_NOT_FOUND Alias does not belong to provided spec",
                        ));
                    }
                    return Err(invalid(
                        "SEARCH_ALIAS_CONFLICT Alias conflicts with an existing index name",
                    ));
                }
                if verb.eq_ignore_ascii_case(b"FT.ALIASADD") && aliases.contains_key(name) {
                    return Err(invalid("SEARCH_INDEX_EXISTS Alias already exists"));
                }
                aliases.insert(name.to_vec(), target.to_vec());
            }
            state.save(db, None, None, &aliases)?;
            state.aliases = aliases;
            out.extend_from_slice(resp::OK);
        } else {
            let canonical = state.resolve(name).to_vec();
            let index = state
                .indices
                .get_mut(&canonical)
                .ok_or_else(|| missing(name))?;
            if verb.eq_ignore_ascii_case(b"FT.ALTER") {
                let mut c = Cursor { a, i: 2 };
                if !c.eat(b"SCHEMA") || !c.eat(b"ADD") {
                    return Err(invalid("ERR expected SCHEMA ADD"));
                }
                let mut schema = index.schema().clone();
                definition::fields(&canonical, &mut c, &mut schema)?;
                let replacement = SearchIndex::new(schema)?;
                let aliases = state.aliases.clone();
                state.save(
                    db,
                    Some((&canonical, replacement.schema())),
                    Some(&canonical),
                    &aliases,
                )?;
                state.indices.insert(canonical, replacement);
                out.extend_from_slice(resp::OK);
                return Ok(());
            }
            if verb.eq_ignore_ascii_case(b"FT.INFO") {
                if a.len() != 2 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                index.refresh(|s, visit| db.index_snapshot(s, visit))?;
                info::write(index, &canonical, v, out);
                return Ok(());
            }
            if verb.eq_ignore_ascii_case(b"FT.TAGVALS") {
                if a.len() != 3 {
                    resp::wrong_arity(out, verb);
                    return Ok(());
                }
                index.refresh(|s, visit| db.index_snapshot(s, visit))?;
                let tags = index.tags(a.at(2))?;
                header(
                    out,
                    if v == RespVersion::Resp3 { b'~' } else { b'*' },
                    tags.len(),
                );
                for tag in tags {
                    resp::bulk(out, Some(tag));
                }
                return Ok(());
            }
            if id.0 != 0 {
                return Err(invalid("ERR search queries require database 0"));
            }
            query::execute(db, index, Cursor { a, i: 2 }, v, out)?;
        }
    }
    Ok(())
}
pub(super) fn run(
    db: &impl Engine,
    id: DatabaseId,
    a: Args<'_>,
    v: RespVersion,
    catalog: &Catalog,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    let verb = a.at(0);
    if !verb.first().is_some_and(|c| c.eq_ignore_ascii_case(&b'F'))
        || ![
            b"FT.CREATE".as_slice(),
            b"FT.DROPINDEX",
            b"FT._LIST",
            b"FT.SEARCH",
            b"FT.ALIASADD",
            b"FT.ALIASDEL",
            b"FT.ALIASUPDATE",
            b"FT.TAGVALS",
            b"FT.INFO",
            b"FT.ALTER",
        ]
        .iter()
        .any(|s| verb.eq_ignore_ascii_case(s))
    {
        return Ok(false);
    }
    let start = out.len();
    let mut retries = 0;
    while let Err(e) = execute(db, id, a, v, catalog, out) {
        out.truncate(start);
        if e.kind() == io::ErrorKind::WouldBlock {
            if retries == 8 {
                resp::error(out, "-TRYAGAIN Search catalog modified concurrently");
                break;
            }
            retries += 1;
            continue;
        }
        if e.kind() != io::ErrorKind::InvalidInput && e.kind() != io::ErrorKind::InvalidData {
            return Err(e);
        }
        out.push(b'-');
        out.extend(
            e.to_string()
                .bytes()
                .map(|c| if matches!(c, b'\r' | b'\n') { b' ' } else { c }),
        );
        out.extend_from_slice(b"\r\n");
        break;
    }
    Ok(true)
}

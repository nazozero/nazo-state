//! Intern the RESP fragments shared by command documents. Only collection
//! headers differ across protocols. No JSON tree or reply cache at runtime.
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Documents {
    offsets: BTreeMap<String, u32>,
    bytes: Vec<u8>,
    ids: BTreeMap<[u32; 2], u16>,
    pieces: Vec<[u32; 2]>,
}

impl Documents {
    fn offset(&mut self, part: String) -> u32 {
        *self.offsets.entry(part).or_insert_with_key(|value| {
            let start = u32::try_from(self.bytes.len()).unwrap();
            let size = u16::try_from(value.len()).expect("command document fragment");
            self.bytes.extend(size.to_le_bytes());
            self.bytes.extend(value.as_bytes());
            start
        })
    }

    fn push(&mut self, tokens: &mut Vec<u16>, resp2: String, resp3: Option<String>) {
        let first = self.offset(resp2);
        let pair = [first, resp3.map_or(first, |v| self.offset(v))];
        let id = self.ids.entry(pair).or_insert_with(|| {
            let id = u16::try_from(self.pieces.len()).expect("document symbols");
            self.pieces.push(pair);
            id
        });
        tokens.push(*id);
    }

    fn bulk(&mut self, tokens: &mut Vec<u16>, value: &str) {
        self.push(tokens, format!("${}\r\n{value}\r\n", value.len()), None);
    }

    fn header(&mut self, tokens: &mut Vec<u16>, kind: char, len: usize) {
        let n = if kind == '%' { len * 2 } else { len };
        self.push(
            tokens,
            format!("*{n}\r\n"),
            (kind != '*').then(|| format!("{kind}{len}\r\n")),
        );
    }

    pub(super) fn encode(
        &mut self,
        tokens: &mut Vec<u16>,
        value: &Value,
        docs: &BTreeMap<String, Value>,
        catalog: &BTreeMap<String, Vec<Value>>,
    ) {
        match value {
            Value::String(s) => self.bulk(tokens, s),
            Value::Number(n) => self.push(tokens, format!(":{n}\r\n"), None),
            Value::Array(items) => {
                self.header(tokens, '*', items.len());
                for item in items {
                    self.encode(tokens, item, docs, catalog);
                }
            }
            Value::Object(fields) => {
                self.header(tokens, '%', fields.len());
                for (key, value) in fields {
                    self.bulk(tokens, key);
                    match key.as_str() {
                        "flags" | "doc_flags" | "history" => {
                            let items = value.as_array().unwrap();
                            self.header(tokens, '~', items.len());
                            for item in items {
                                if key == "history" {
                                    self.encode(tokens, item, docs, catalog);
                                } else {
                                    self.push(
                                        tokens,
                                        format!("+{}\r\n", item.as_str().unwrap()),
                                        None,
                                    );
                                }
                            }
                        }
                        "subcommands" => {
                            let children: Vec<_> = value
                                .as_array()
                                .unwrap()
                                .iter()
                                .filter_map(|child| {
                                    // Only feature filtering may remove a validated child.
                                    let name = child.as_str().unwrap().to_ascii_lowercase();
                                    let row = catalog.get(&name)?;
                                    Some((row[0].as_str().unwrap(), &docs[&name]))
                                })
                                .collect();
                            self.header(tokens, '%', children.len());
                            for (name, doc) in children {
                                self.bulk(tokens, name);
                                self.encode(tokens, doc, docs, catalog);
                            }
                        }
                        _ => self.encode(tokens, value, docs, catalog),
                    }
                }
            }
            _ => panic!("unsupported documentation value"),
        }
    }

    pub(super) fn finish(self, output: &std::path::Path, generated: &mut String) {
        use std::fmt::Write;
        std::fs::write(output.join("doc_fragments.bin"), self.bytes).unwrap();
        writeln!(
            generated,
            "static DOC_PIECES: &[[u32; 2]] = &{:?};",
            self.pieces
        )
        .unwrap();
    }
}

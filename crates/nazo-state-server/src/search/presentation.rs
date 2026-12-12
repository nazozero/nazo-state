use super::{Cursor, invalid};
use nazo_state::native::{
    DocumentPath,
    search::{DocumentKind, Schema, SummaryOptions, TextPresentation},
};
use std::io;

#[derive(Default)]
pub(super) struct Presentation<'a> {
    defaults: TextPresentation<'a>,
    fields: Vec<(&'a [u8], TextPresentation<'a>)>,
    requested: bool,
}
impl<'a> Presentation<'a> {
    pub(super) fn requested(&self) -> bool {
        self.requested
    }
    pub(super) fn fields(&self) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.fields.iter().map(|&(field, _)| field)
    }
    pub(super) fn settings(&self, name: &[u8]) -> TextPresentation<'a> {
        let mut options = self
            .fields
            .iter()
            .find(|(field, _)| *field == name)
            .map_or(TextPresentation::default(), |(_, options)| *options);
        options.highlight = options.highlight.or(self.defaults.highlight);
        options.summary = options.summary.or(self.defaults.summary);
        options
    }
    pub(super) fn parse(&mut self, cursor: &mut Cursor<'a>, highlight: bool) -> io::Result<()> {
        let bad = || {
            invalid(if highlight {
                "SEARCH_PARSE_ARGS Bad arguments for HIGHLIGHT"
            } else {
                "SEARCH_PARSE_ARGS Bad arguments for SUMMARIZE"
            })
        };
        let mut fields = Vec::new();
        if cursor.eat(b"FIELDS") {
            let count = cursor.number().map_err(|_| bad())?;
            let end = cursor.end(count).map_err(|_| bad())?;
            while cursor.i < end {
                fields.push(cursor.get()?);
            }
        }
        let (mut open, mut close) = (b"<b>".as_slice(), b"</b>".as_slice());
        let mut summary = SummaryOptions {
            context: 20,
            fragments: 3,
            separator: b"... ",
        };
        let unsigned = |cursor: &mut Cursor<'a>| {
            std::str::from_utf8(cursor.get()?)
                .ok()
                .and_then(|text| text.parse::<u32>().ok())
                .map(|n| n as usize)
                .ok_or_else(bad)
        };
        while cursor.more() {
            if highlight && cursor.eat(b"TAGS") {
                open = cursor.get().map_err(|_| bad())?;
                close = cursor.get().map_err(|_| bad())?;
            } else if !highlight && cursor.eat(b"LEN") {
                summary.context = unsigned(cursor)?;
            } else if !highlight && cursor.eat(b"FRAGS") {
                summary.fragments = unsigned(cursor)?;
            } else if !highlight && cursor.eat(b"SEPARATOR") {
                summary.separator = cursor.get().map_err(|_| bad())?;
            } else {
                break;
            }
        }
        let set = |options: &mut TextPresentation<'a>| {
            if highlight {
                options.highlight = Some((open, close));
            } else {
                options.summary = Some(summary);
            }
        };
        if fields.is_empty() {
            set(&mut self.defaults);
        }
        for field in fields {
            if let Some((_, options)) = self
                .fields
                .iter_mut()
                .find(|(existing, _)| *existing == field)
            {
                set(options);
            } else {
                let mut options = TextPresentation::default();
                set(&mut options);
                self.fields.push((field, options));
            }
        }
        self.requested = true;
        Ok(())
    }
    pub(super) fn validate(
        &self,
        schema: &Schema,
        returned: Option<&[(&[u8], &[u8])]>,
    ) -> io::Result<()> {
        if !self.requested {
            return Ok(());
        }
        if schema.source == DocumentKind::Json {
            let Some(fields) = returned.filter(|fields| !fields.is_empty()) else {
                return Err(invalid(
                    "SEARCH_QUERY_BAD HIGHLIGHT/SUMMARIZE on JSON indexes requires RETURN with explicit field names",
                ));
            };
            for &(source, name) in fields {
                let options = self.settings(name);
                if options.highlight.is_none() && options.summary.is_none() {
                    continue;
                }
                let field = schema
                    .fields
                    .iter()
                    .find(|field| field.name == name || field.name == source);
                let path = field.map_or(source, |field| field.source.as_slice());
                if DocumentPath::parse(path).is_ok_and(|path| !path.has_defined_order()) {
                    return Err(invalid(
                        "SEARCH_QUERY_BAD HIGHLIGHT/SUMMARIZE is not supported for JSON fields with multi-value JSONPath",
                    ));
                }
            }
        }
        if schema.options.no_highlight || schema.options.no_offsets {
            return Err(invalid(
                "SEARCH_QUERY_BAD Cannot use HIGHLIGHT/SUMMARIZE because NOOFSETS was specified at index level",
            ));
        }
        for name in self.fields() {
            // RETURN excludes lookup slots before the highlighter is built.
            if returned.is_some_and(|fields| !fields.iter().any(|(_, alias)| *alias == name)) {
                continue;
            }
            let source = returned
                .and_then(|fields| fields.iter().find(|(_, alias)| *alias == name))
                .map(|&(source, _)| source);
            if !schema
                .fields
                .iter()
                .any(|field| field.name == name || source == Some(field.name.as_slice()))
            {
                return Err(invalid(format!(
                    "SEARCH_PROP_NOT_FOUND No such property `{}`",
                    String::from_utf8_lossy(name)
                )));
            }
        }
        if let Some(fields) = returned {
            for &(source, name) in fields {
                let options = self.settings(name);
                if (options.highlight.is_some() || options.summary.is_some())
                    && !schema
                        .fields
                        .iter()
                        .any(|field| field.name == name || field.name == source)
                {
                    return Err(invalid(format!(
                        "SEARCH_QUERY_BAD Property `{}` is not in schema",
                        String::from_utf8_lossy(name)
                    )));
                }
            }
        }
        Ok(())
    }
}

//! A catalog description owns its schema until the query runtime is needed.
use super::{Language, Lexicon, Schema, SearchIndex, statistics::Counters};
use std::io;

/// A validated catalog entry with one schema owner and a demand-built runtime.
/// Metadata reads do not construct normalized stopwords or reverse synonyms.
/// Direct callers of [`SearchIndex::new`] retain its eager construction contract.
pub struct CatalogIndex(Entry);

// Keep the already active SearchIndex inline: metadata laziness must not add a
// heap allocation or pointer chase to every active index. The discriminant's
// layout cost is an explicit candidate measurement, not hidden by this lint.
#[allow(clippy::large_enum_variant)]
enum Entry {
    Stored {
        schema: Option<Schema>,
        stemmer: Language,
        admin: u64,
    },
    Loaded(SearchIndex),
}

impl CatalogIndex {
    pub fn new(schema: Schema) -> io::Result<Self> {
        let stemmer = SearchIndex::validate_schema(&schema)?;
        Ok(Self(Entry::Stored {
            schema: Some(schema),
            stemmer,
            admin: 1,
        }))
    }

    pub fn schema(&self) -> &Schema {
        match &self.0 {
            Entry::Stored { schema, .. } => schema.as_ref().expect("stored catalog schema"),
            Entry::Loaded(index) => index.schema(),
        }
    }

    /// Whether this entry has constructed its query runtime.
    pub fn is_loaded(&self) -> bool {
        matches!(&self.0, Entry::Loaded(_))
    }

    /// Construct text resources before moving the one owned schema. No fallible
    /// or allocating work remains between taking it and installing the runtime.
    pub fn activate(&mut self) -> &mut SearchIndex {
        if let Entry::Stored {
            schema,
            stemmer,
            admin,
        } = &mut self.0
        {
            let lexicon = Lexicon::new(schema.as_ref().expect("stored catalog schema"));
            let index = SearchIndex::prepared(
                schema.take().expect("stored catalog schema"),
                *stemmer,
                lexicon,
                Counters::with_admin(*admin),
            );
            self.0 = Entry::Loaded(index);
        }
        match &mut self.0 {
            Entry::Loaded(index) => index,
            Entry::Stored { .. } => unreachable!("catalog runtime was activated"),
        }
    }

    /// Preserve the same counter arithmetic before and after activation.
    pub fn observe_admin(&mut self) {
        match &mut self.0 {
            Entry::Stored { admin, .. } => *admin = admin.wrapping_add(1),
            Entry::Loaded(index) => index.observe_admin(),
        }
    }

    pub fn invalidate_snapshot(&mut self) {
        if let Entry::Loaded(index) = &mut self.0 {
            index.invalidate_snapshot();
        }
    }

    /// Retain the existing native rules for live document/graph/failure state.
    /// Catalog reload prepares an already loaded replacement before taking its
    /// previous map, so this transition does no allocation during publication.
    pub fn retain_documents(&mut self, previous: Self) {
        match previous.0 {
            Entry::Loaded(previous) => self.activate().retain_documents(previous),
            Entry::Stored { schema, admin, .. } => {
                let previous = schema.expect("stored catalog schema");
                if self.schema().identity == previous.identity
                    && self.schema().incarnation == previous.incarnation
                {
                    match &mut self.0 {
                        Entry::Stored { admin: current, .. } => *current = admin,
                        Entry::Loaded(index) => index.counters = Counters::with_admin(admin),
                    }
                }
            }
        }
    }
}

impl From<SearchIndex> for CatalogIndex {
    fn from(index: SearchIndex) -> Self {
        Self(Entry::Loaded(index))
    }
}

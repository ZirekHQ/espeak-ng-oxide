//! Plain text, read a clause at a time as C's `ReadClause` cuts it.
use super::ssml_driver::{SsmlDocument, SsmlSettings};
use super::start::Reading;
use super::Translator;
use crate::error::Result;
use crate::synthesize::cgen::phlist::ClauseCodes;

impl Translator {
    /// The clauses of plain `text`, each translated as C's `TranslateClause` translates it.
    pub(crate) fn plain_document(&self, text: &str) -> Result<SsmlDocument<'_>> {
        let reading = Reading {
            ssml: false,
            start: None,
        };
        self.translate_message(text, SsmlSettings::default(), reading, &|_| None, None)
    }

    /// The clauses of plain `text`, ready to synthesize.
    pub(crate) fn translate_plain_clauses(&self, text: &str) -> Result<Vec<ClauseCodes>> {
        Ok(self.plain_document(text)?.clause_codes())
    }
}

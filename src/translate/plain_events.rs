//! Plain text, read a clause at a time as C's `ReadClause` cuts it.
use super::ssml_driver::{SsmlDocument, SsmlSettings};
use super::start::Reading;
use super::Translator;
use crate::error::Result;
use crate::synthesize::cgen::phlist::ClauseCodes;

impl Translator {
    /// The clauses of plain `text`, each translated as C's `TranslateClause` translates it.
    pub(crate) fn plain_document(&self, text: &str) -> Result<SsmlDocument<'_>> {
        self.plain_document_at(text, SsmlSettings::default().rate_wpm)
    }

    /// As [`plain_document`](Self::plain_document), for a call that starts with C's
    /// `embedded_value[EMBED_S]` at `embedded_speed`.
    pub(crate) fn plain_document_at(
        &self,
        text: &str,
        embedded_speed: i32,
    ) -> Result<SsmlDocument<'_>> {
        let reading = Reading {
            ssml: false,
            start: None,
        };
        let settings = SsmlSettings {
            embedded_speed: Some(embedded_speed),
            ..SsmlSettings::default()
        };
        self.translate_message(text, settings, reading, &|_| None, None)
    }

    /// The clauses of plain `text`, ready to synthesize, for a call that starts with C's
    /// `embedded_value[EMBED_S]` at `embedded_speed`.
    pub(crate) fn translate_plain_clauses(
        &self,
        text: &str,
        embedded_speed: i32,
    ) -> Result<Vec<ClauseCodes>> {
        Ok(self.plain_document_at(text, embedded_speed)?.clause_codes())
    }
}

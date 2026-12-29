//! One clause per call, as `espeak_TextToPhonemes` walks a text.

use super::readclause::{ClauseReader, NoTags, ReaderCarry, ReaderOptions, Terminator};
use super::ssml_driver::{ClauseCarry, ClauseLang, SsmlSettings, INTONATION_NONE};
use super::Translator;
use crate::engine::PhonemeTrace;
use crate::error::Result;

/// The first clause of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClauseStep {
    /// The clause's phoneme string.
    pub phonemes: String,
    /// The terminator `ReadClause` returned for it.
    pub terminator: Terminator,
    /// Characters of the text read; one more than it holds once its end is read.
    pub consumed: usize,
    /// What the call on the rest of the text resumes from.
    pub carry: ReaderCarry,
}

impl Translator {
    /// Read and translate one clause of plain `text` (`espeak_TextToPhonemes`).
    ///
    /// # Errors
    /// When the dictionary or phoneme data cannot be loaded.
    pub fn translate_next_clause(
        &self,
        text: &str,
        carry: ReaderCarry,
        format: PhonemeTrace,
    ) -> Result<ClauseStep> {
        let options = ReaderOptions {
            ssml: false,
            phoneme_input: self.phoneme_input,
            ..self.reader_options()
        };
        let mut reader = ClauseReader::new(text, options, NoTags).resume(carry);
        let lang = ClauseLang {
            translator: self,
            embedded_speed: SsmlSettings::default().rate_wpm,
        };
        let mut clause = reader.next_clause(&lang);
        let terminator = clause.terminator;
        // C prints these phonemes before `CalcPitches`, so no syllable is the tonic one.
        clause.tone_override = Some(INTONATION_NONE);
        let mut statics = ClauseCarry {
            last_word: self.last_word(),
            ..ClauseCarry::default()
        };
        let translated = self.translate_source_clause(clause, 0, &mut statics)?;
        self.set_last_word(statics.last_word);
        let phonemes = self.clause_line(&translated.codes, format)?;
        Ok(ClauseStep {
            phonemes,
            terminator,
            consumed: reader.consumed(),
            carry: reader.carry(),
        })
    }
}

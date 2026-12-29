//! C's `word_phonemes`: the phonemes of the last word translated, which a `_^_name` switch to an
//! unknown phoneme table speaks again. C keeps the buffer across clauses and calls; a word without
//! phonemes empties it.

use std::collections::HashMap;

use super::letters::{decode, plain_bytes};
use super::{
    is_underscore, names_unknown_table, parse_inline_phonemes, switch_target, word_to_phonemes,
    Token, TranslateEntry, TranslateEntryKind, Translator,
};
use crate::phoneme::{PhonemeData, PHON_PAUSE_VSHORT};

/// The last word that a translation left behind, for the next one to start from.
/// The default holds no word, as when the library starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastWord(Sounds);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Sounds {
    #[default]
    Nothing,
    /// A word of `[[ ]]` input and the phoneme table in force there.
    Typed {
        text: String,
        table: String,
    },
    /// A word that the dictionary gives to the language `target`.
    Switched {
        target: String,
        word: String,
    },
    Codes(Vec<u8>),
}

/// One word of phoneme input: its mnemonics, or the phoneme codes of a repeated word.
#[derive(Clone, Copy)]
pub(super) enum PhonemeWord<'a> {
    Text(&'a str),
    Codes(&'a [u8]),
}

impl<'a> PhonemeWord<'a> {
    /// The name in a `_^_name` switch.
    pub(super) fn switch_name(self) -> Option<&'a str> {
        match self {
            Self::Text(text) => text.strip_prefix("_^_"),
            Self::Codes(_) => None,
        }
    }
}

impl LastWord {
    pub(super) fn is_empty(&self) -> bool {
        self.0 == Sounds::Nothing
    }

    /// The table whose mnemonics the word is typed in.
    pub(super) fn typed_table(&self) -> Option<&str> {
        match &self.0 {
            Sounds::Typed { text, table } if !text.starts_with("_^_") => Some(table),
            _ => None,
        }
    }

    /// The word as a `_^_name` switch, when it is one.
    pub(super) fn switch(&self) -> Option<&str> {
        match &self.0 {
            Sounds::Typed { text, .. } if text.starts_with("_^_") => Some(text),
            _ => None,
        }
    }

    /// The word's phoneme codes; `typed` holds the phonemes of [`Self::typed_table`].
    pub(super) fn codes(&self, tr: &Translator, typed: &PhonemeData) -> Vec<u8> {
        let mut codes = self.stored_codes(tr, typed);
        codes.truncate(codes.iter().position(|&c| c == 0).unwrap_or(codes.len()));
        codes
    }

    fn stored_codes(&self, tr: &Translator, typed: &PhonemeData) -> Vec<u8> {
        match &self.0 {
            Sounds::Nothing => Vec::new(),
            Sounds::Typed { text, .. } => parse_inline_phonemes(text, typed),
            Sounds::Switched { target, word } => switched_codes(tr, target, word),
            Sounds::Codes(codes) => codes.clone(),
        }
    }

    fn of_entry(entry: &TranslateEntry) -> Self {
        Self(match entry.kind {
            TranslateEntryKind::LangSwitch => Sounds::Switched {
                target: switch_target(&entry.phonemes),
                word: switched_text(entry),
            },
            TranslateEntryKind::Stream => Sounds::Codes(plain_bytes(&decode(&entry.phonemes))),
            _ => Sounds::Codes(entry.phonemes.clone()),
        })
    }
}

fn switched_text(entry: &TranslateEntry) -> String {
    let raw = entry.switched_word.as_deref();
    raw.map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .or_else(|| entry.word_lower.clone())
        .unwrap_or_default()
}

fn switched_codes(tr: &Translator, target: &str, word: &str) -> Vec<u8> {
    let Some(tr) = tr.switch_translator(target) else {
        return Vec::new();
    };
    let Ok(loaded) = tr.loaded_data() else {
        return Vec::new();
    };
    let (dict, phdata) = (&loaded.dict, &loaded.phdata);
    word_to_phonemes(word, dict, phdata, &loaded.stress_opts, &tr.options).phonemes
}

/// Follows the last word through the tokens of one clause.
pub(super) struct WordTrail<'a> {
    phdata: &'a PhonemeData,
    table: String,
    last: LastWord,
    before: HashMap<usize, LastWord>,
}

impl<'a> WordTrail<'a> {
    pub(super) fn new(phdata: &'a PhonemeData, entering: LastWord) -> Self {
        Self {
            phdata,
            table: phdata.active_table_name().unwrap_or_default().to_string(),
            last: entering,
            before: HashMap::new(),
        }
    }

    /// The last word of the clause, and the word before each token that opens with an unknown
    /// switch, by token index.
    pub(super) fn finish(self) -> (LastWord, HashMap<usize, LastWord>) {
        (self.last, self.before)
    }

    /// Whether `token` opens with a switch to an unknown table and has no word to speak again.
    pub(super) fn has_none_to_repeat(&self, token: Option<&Token>) -> bool {
        self.last.is_empty() && self.opens_with_unknown_switch(token)
    }

    fn opens_with_unknown_switch(&self, token: Option<&Token>) -> bool {
        matches!(token, Some(Token::InlinePhonemes(content, _))
            if content.split_whitespace().next().is_some_and(|w| names_unknown_table(w, self.phdata)))
    }

    /// Reads the token at `ix`. `silent` marks a word without phonemes. `carries` says that the
    /// word takes the pause C writes for an embedded command, also into its `word_phonemes`.
    pub(super) fn read(
        &mut self,
        ix: usize,
        token: &Token,
        entry: &TranslateEntry,
        (silent, carries): (bool, bool),
    ) {
        if carries {
            self.last = LastWord(Sounds::Codes(vec![PHON_PAUSE_VSHORT]));
        }
        if self.opens_with_unknown_switch(Some(token)) {
            self.before.insert(ix, self.last.clone());
        }
        match token {
            Token::InlinePhonemes(content, _) => self.read_typed(content),
            _ if carries => {}
            _ => self.last = self.spoken(token, entry, silent),
        }
    }

    fn spoken(&mut self, token: &Token, entry: &TranslateEntry, silent: bool) -> LastWord {
        let empty = entry.phonemes.is_empty();
        let spoken_before = entry.is_swallowed();
        match token {
            Token::Space | Token::Embedded(_) | Token::WordJoin | Token::ClauseBoundary(_) => {
                std::mem::take(&mut self.last)
            }
            _ if silent || is_underscore(token) => LastWord::default(),
            Token::Word(_) | Token::Number(_) if empty && !spoken_before => LastWord::default(),
            _ if empty => std::mem::take(&mut self.last),
            _ => LastWord::of_entry(entry),
        }
    }

    fn read_typed(&mut self, content: &str) {
        if content.trim().is_empty() {
            self.last = LastWord::default();
        }
        for word in content.split_whitespace() {
            if names_unknown_table(word, self.phdata) {
                continue;
            }
            if let Some(name) = word.strip_prefix("_^_") {
                self.table = name.to_ascii_lowercase();
            }
            self.last = LastWord(Sounds::Typed {
                text: word.to_string(),
                table: self.table.clone(),
            });
        }
    }
}

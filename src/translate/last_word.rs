//! C's `word_phonemes`: the phonemes of the last word translated, which a `_^_name` switch to an
//! unknown phoneme table speaks again. C keeps the buffer across clauses and calls; a word without
//! phonemes empties it.

use std::collections::HashMap;

use super::letters::{decode, plain_bytes};
use super::{
    digits_before_switched, is_underscore, keeps_apostrophe, lone_char, names_unknown_table,
    parse_inline_phonemes, switch_target, typed_words, PhonemeCode, Token, TranslateEntry,
    TranslateEntryKind, Translator,
};
use crate::phoneme::{PhonemeData, PHON_END_WORD, PHON_PAUSE_VSHORT};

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
    /// A word that the dictionary gives to the language `target`, its
    /// [`switched_word`](TranslateEntry::switched_word) bytes, and the digits before it.
    Switched {
        target: String,
        word: String,
        raw: Option<Vec<u8>>,
        after: Option<String>,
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
            Sounds::Switched {
                target,
                word,
                raw,
                after,
            } => switched_codes(tr, target, (word, raw.as_deref()), after.as_deref())
                .unwrap_or_default(),
            Sounds::Codes(codes) => codes.clone(),
        }
    }

    fn of_codes(codes: &[u8]) -> Self {
        match codes.first() {
            None | Some(0) => Self::default(),
            Some(_) => Self(Sounds::Codes(codes.to_vec())),
        }
    }

    fn continued(&self, more: &[u8]) -> Self {
        let mut codes = match &self.0 {
            Sounds::Codes(codes) => codes.iter().copied().take_while(|&c| c != 0).collect(),
            _ => Vec::new(),
        };
        codes.push(PHON_END_WORD);
        codes.extend(more);
        Self::of_codes(&codes)
    }

    fn of_entry(entry: &TranslateEntry, digits_before: impl Fn() -> Option<String>) -> Self {
        Self(match entry.kind {
            TranslateEntryKind::LangSwitch => Sounds::Switched {
                target: switch_target(&entry.phonemes),
                word: entry.word_lower.clone().unwrap_or_default(),
                raw: entry.switched_word.clone(),
                after: digits_before(),
            },
            TranslateEntryKind::Stream => Sounds::Codes(plain_bytes(&decode(&entry.phonemes))),
            _ => Sounds::Codes(entry.phonemes.clone()),
        })
    }
}

fn switched_codes(
    tr: &Translator,
    target: &str,
    (word, raw): (&str, Option<&[u8]>),
    after: Option<&str>,
) -> Option<Vec<u8>> {
    let mut tr = tr.switch_translator(target)?;
    if let Some(named) = word.strip_prefix('_').and_then(lone_char) {
        return tr.char_name_phonemes(named);
    }
    tr.options.switched = true;
    tr.options.switched_after = after.map(str::to_string);
    raw.map_or_else(|| word_codes(&tr, word), |raw| raw_codes(&tr, raw))
}

fn raw_codes(tr: &Translator, raw: &[u8]) -> Option<Vec<u8>> {
    let (codes, _) = tr.switched_raw_codes(raw)?;
    Some(unmarked_codes(&codes))
}

fn word_codes(tr: &Translator, word: &str) -> Option<Vec<u8>> {
    if keeps_apostrophe(word) {
        return tr.kept_apostrophe_word(word);
    }
    let built = tr.build_switched_word(word).ok()?;
    Some(unmarked_codes(&built.codes.0))
}

fn unmarked_codes(codes: &[PhonemeCode]) -> Vec<u8> {
    let sounds = |c: &&PhonemeCode| !c.is_boundary && c.marker.is_none();
    codes.iter().filter(sounds).map(|c| c.code).collect()
}

/// Whether C translates no word for `token`.
fn leaves_last_word(token: &Token) -> bool {
    matches!(
        token,
        Token::Space | Token::Embedded(_) | Token::WordJoin | Token::ClauseBoundary(_)
    ) || is_underscore(token)
}

/// Follows the last word through the tokens of one clause.
pub(super) struct WordTrail<'a> {
    phdata: &'a PhonemeData,
    table: String,
    last: LastWord,
    before: HashMap<usize, LastWord>,
    kept: HashMap<usize, Kept>,
    /// The first token that speaks; C translates none of the words before it.
    from: usize,
}

/// What C keeps of a token that it translates as more than one word.
#[derive(Clone, Copy)]
pub(super) enum Kept {
    /// The last of the words has no phonemes.
    Nothing,
    /// The last of the words is a word break alone.
    Break,
    /// The phonemes of its entry from this byte on.
    From(usize),
    /// The word of the token before it, continued.
    Joined,
}

impl<'a> WordTrail<'a> {
    pub(super) fn new(
        phdata: &'a PhonemeData,
        entering: LastWord,
        kept: HashMap<usize, Kept>,
    ) -> Self {
        Self {
            phdata,
            table: phdata.active_table_name().unwrap_or_default().to_string(),
            last: entering,
            before: HashMap::new(),
            kept,
            from: 0,
        }
    }

    /// Leaves out the tokens before `from`.
    pub(super) fn starting_at(self, from: usize) -> Self {
        Self { from, ..self }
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
            if typed_words(content).next().is_some_and(|w| names_unknown_table(w, self.phdata)))
    }

    /// Reads the token at `ix`. `silent` marks a word without phonemes. `carries` says that the
    /// word takes the pause C writes for an embedded command, also into its `word_phonemes`.
    pub(super) fn read(
        &mut self,
        ix: usize,
        tokens: &[Token],
        entry: &TranslateEntry,
        (silent, carries): (bool, bool),
    ) {
        let Some(token) = tokens.get(ix).filter(|_| ix >= self.from) else {
            return;
        };
        self.open(ix, token, carries);
        match token {
            Token::InlinePhonemes(content, _) => self.read_typed(content),
            _ if carries || leaves_last_word(token) => {}
            _ => self.read_spoken(ix, tokens, entry, silent),
        }
    }

    /// Takes the carried pause as the last word, then keeps the last word that an unknown switch
    /// at the start of `token` speaks again.
    fn open(&mut self, ix: usize, token: &Token, carries: bool) {
        if carries {
            self.last = LastWord(Sounds::Codes(vec![PHON_PAUSE_VSHORT]));
        }
        if self.opens_with_unknown_switch(Some(token)) {
            self.before.insert(ix, self.last.clone());
        }
    }

    fn read_spoken(&mut self, ix: usize, tokens: &[Token], entry: &TranslateEntry, silent: bool) {
        let empty = entry.phonemes.is_empty();
        let is_word = matches!(tokens.get(ix), Some(Token::Word(_) | Token::Number(_)));
        let clears = silent
            || matches!(self.kept.get(&ix), Some(Kept::Nothing))
            || (empty && is_word && !entry.is_swallowed());
        if clears {
            self.last = LastWord::default();
        } else if !empty {
            self.last = self.written(ix, tokens, entry);
        }
    }

    fn written(&self, ix: usize, tokens: &[Token], entry: &TranslateEntry) -> LastWord {
        match self.kept.get(&ix) {
            None => LastWord::of_entry(entry, || digits_before_switched(tokens, ix)),
            Some(Kept::Nothing) => LastWord::default(),
            Some(Kept::Break) => LastWord::of_codes(&[PHON_END_WORD]),
            Some(Kept::From(start)) => {
                LastWord::of_codes(entry.phonemes.get(*start..).unwrap_or_default())
            }
            Some(Kept::Joined) => self.last.continued(&entry.phonemes),
        }
    }

    fn read_typed(&mut self, content: &str) {
        for word in typed_words(content) {
            if !names_unknown_table(word, self.phdata) {
                self.read_typed_word(word);
            }
        }
    }

    fn read_typed_word(&mut self, word: &str) {
        if let Some(name) = word.strip_prefix("_^_") {
            self.table = name.to_ascii_lowercase();
        }
        self.last = LastWord(Sounds::Typed {
            text: word.to_string(),
            table: self.table.clone(),
        });
    }
}

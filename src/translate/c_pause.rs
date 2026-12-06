//! The pause C's `TranslateClause` hands from word to word (`words[].pre_pause`): quotes and
//! dashes leave one pending, and a word's bracket pauses the word after it.

use super::{
    dash_leaves_a_pause, is_apostrophe, is_bracket, is_char_plus_apostrophe, is_cjk_ideograph,
    lowercase_for_lang, plural_possessive_quote, punct_covers, readclause::ANNOUNCED_BRACKET,
    LangOptions, NumberGrammar, Token, TranslateEntry,
};

/// C's `pre_pause_add` for a blanked quote or dash.
const BLANKED_MARK_UNITS: u8 = 4;

pub(super) struct PauseClause<'a> {
    pub tokens: &'a [Token],
    pub entries: &'a [TranslateEntry],
    pub swallowed: &'a [bool],
    pub options: &'a LangOptions,
    pub grammar: &'a NumberGrammar,
    pub text: &'a str,
}

/// A token's part in the C words: a clause end, nothing, a blank that adds a pause, a mark
/// that joins its neighbouring marks into one word, or a word of its own.
enum Part {
    End,
    Nothing,
    Blank(u8),
    Mark(u8),
    Word(u8),
}

#[derive(Default)]
struct Carry {
    pending: u8,
    open_mark: Option<u8>,
    started: bool,
}

impl Carry {
    /// Moves to the next token and returns the pause units of the C word it starts, if any.
    fn step(&mut self, part: Part) -> u8 {
        match part {
            Part::End => *self = Self::default(),
            Part::Nothing => {}
            Part::Blank(units) => {
                self.close_mark();
                self.pending = self.pending.max(units);
            }
            Part::Mark(units) => match self.open_mark.as_mut() {
                Some(open) => *open = (*open).max(units),
                None => {
                    let taken = self.start_word();
                    self.open_mark = Some(units);
                    return taken;
                }
            },
            Part::Word(units) => {
                self.close_mark();
                let taken = self.start_word();
                self.pending = units;
                return taken;
            }
        }
        0
    }

    fn close_mark(&mut self) {
        if let Some(units) = self.open_mark.take() {
            self.pending = self.pending.max(units);
        }
    }

    /// C's `words[0].pre_pause = 0` drops what is pending at the first word.
    fn start_word(&mut self) -> u8 {
        let taken = if self.started { self.pending } else { 0 };
        self.pending = 0;
        self.started = true;
        taken
    }
}

/// For each token, the pause units C puts before the word it starts.
pub(super) fn pause_units(clause: &PauseClause) -> Vec<u8> {
    let mut carry = Carry::default();
    (0..clause.tokens.len())
        .map(|ix| {
            if clause.swallowed.get(ix) == Some(&true) {
                carry.pending = 0;
                return 0;
            }
            let units = carry.step(clause.part(ix));
            if clause.drops_pause(ix) { 0 } else { units }
        })
        .collect()
}

impl PauseClause<'_> {
    fn part(&self, ix: usize) -> Part {
        match &self.tokens[ix] {
            Token::ClauseBoundary(_) => Part::End,
            Token::Embedded(_) | Token::DotEndsClause | Token::MinutePad(_) => Part::Nothing,
            Token::Spelled { continues: true, .. } => Part::Nothing,
            Token::Space if self.joins_previous_word(ix) => Part::Nothing,
            Token::Space | Token::WordJoin => Part::Blank(0),
            Token::Punctuation(c) | Token::Operator(c) if self.joins_previous_word(ix) => {
                Part::Blank(self.bracket_units(*c))
            }
            Token::Punctuation(c) | Token::Operator(c) => self.mark(ix, *c),
            Token::Word(w) => Part::Word(self.word_units(w)),
            _ => Part::Word(0),
        }
    }

    /// C skips the blank after a `char_plus_apostrophe` word (`σ' (`), which joins the
    /// marks that follow to that word.
    fn joins_previous_word(&self, ix: usize) -> bool {
        let before = self.tokens.get(..ix).unwrap_or_default();
        let unmarked = before
            .iter()
            .rposition(|t| !matches!(t, Token::Punctuation(_) | Token::Operator(_)))
            .and_then(|at| before.get(..=at))
            .unwrap_or_default();
        let word = match unmarked {
            [.., word, Token::Space] | [.., word] => word,
            [] => return false,
        };
        matches!(word, Token::Word(w) if w
            .strip_suffix('\'')
            .is_some_and(|letter| is_char_plus_apostrophe(letter, &self.options.number_grammar)))
    }

    fn mark(&self, ix: usize, c: char) -> Part {
        if !self.entries[ix].phonemes.is_empty() {
            return Part::Mark(0);
        }
        match c {
            '_' => Part::Blank(0),
            '-' if dash_leaves_a_pause(self.tokens, ix) => Part::Blank(BLANKED_MARK_UNITS),
            // A hyphen glued before a word is a blank; after a blank it is a character.
            '-' if matches!(self.tokens.get(ix + 1), Some(Token::Word(_)))
                && !matches!(self.tokens.get(ix.wrapping_sub(1)), None | Some(Token::Space)) =>
            {
                Part::Blank(0)
            }
            c if is_apostrophe(c) || c == '\u{2032}' => {
                let possessive = plural_possessive_quote(self.tokens, ix);
                Part::Blank(if possessive { 0 } else { BLANKED_MARK_UNITS })
            }
            c => Part::Mark(self.bracket_units(c)),
        }
    }

    fn bracket_units(&self, c: char) -> u8 {
        let (plain, announced) = self.options.bracket_pause;
        let spoken_name = !self.grammar.clause_text && punct_covers(self.options, c);
        if c == ANNOUNCED_BRACKET || is_bracket(c) && spoken_name {
            announced
        } else if is_bracket(c) {
            plain
        } else {
            0
        }
    }

    /// A word whose rules left a bracket or quote unread pauses the word after it.
    fn word_units(&self, word: &str) -> u8 {
        let lower = lowercase_for_lang(word, &self.options.lang);
        if crate::dictionary::rules::word_hit_uncovered_bracket(&lower) {
            self.options.bracket_pause.0
        } else {
            0
        }
    }

    /// C drops the pause of a word it respells letter by letter.
    fn drops_pause(&self, ix: usize) -> bool {
        self.entries.get(ix).is_some_and(|e| {
            e.word_group == Some(ix) || e.spelled && self.starts_an_ideograph_run(ix)
        })
    }

    /// Ideographs written together are one C word, which the tokenizer splits, unless the
    /// language splits them too.
    fn starts_an_ideograph_run(&self, ix: usize) -> bool {
        let ideograph = |at: usize| match self.tokens.get(at) {
            Some(Token::Word(w)) => w.chars().next().filter(|&c| is_cjk_ideograph(c)),
            _ => None,
        };
        !self.grammar.tone_numbers
            && ideograph(ix)
                .zip(ideograph(ix + 2))
                .is_some_and(|(a, b)| self.text.contains(&String::from_iter([a, b])))
    }
}

//! Markup mode as C `SpeakNextClause` runs it: the clause reader ends each clause, the
//! translator of the current voice translates it, and a voice change takes effect after the
//! clause that carried it.
use crate::cast::{sat, wrap_u16};

use super::readclause::ssml_tag::{
    NameData, SsmlEnv, SsmlState, N_SPEECH_PARAM, P_CAPITALS, P_PITCH, P_PUNCTUATION, P_RANGE,
    P_RATE, P_SSML_BREAK_MUL, P_VOLUME,
};
use super::readclause::voice_stack::{BaseVoice, EntryCatalog};
use super::readclause::{
    CharMap, ClauseReader, ReaderLang, ReaderOptions, SourceClause, SsmlTags, Terminator,
};
use super::start::{self, Reading, StartAt};
use super::{CodeMarker, PhonemeCode, Result, Token, Translator};
use crate::synthesize::cgen::phlist::{ClauseCodes, ClauseCounters};
use crate::voices::{list_catalog, list_voices, select_voice_by_name, VoiceEntry};

pub(super) const INTONATION_NONE: u8 = 4;

/// The translator statics C keeps across the clauses of one text (`option_emphasis` and
/// `word_emphasis`, reset only by `InitText`), and `last_word`, which also outlives the text.
#[derive(Clone, Debug, Default)]
pub(crate) struct ClauseCarry {
    pub emphasis: i32,
    pub say_as: super::say_as::SayAs,
    pub counts: MessageCounts,
    pub dot_after_last_word: bool,
    /// C's `word_phonemes` as the clauses read so far leave it.
    pub last_word: super::LastWord,
    /// The word the message starts speaking at, 0 for its first.
    pub start_word: u32,
}

impl ClauseCarry {
    /// How many words of the next clause stay unspoken before the word start.
    pub(super) fn unspoken_words(&self) -> usize {
        self.start_word.saturating_sub(self.counts.words + 1) as usize
    }
}

/// `count_words`, `count_sentences` and `new_sentence`: kept for the whole message, across
/// voice changes, and reset only by `InitText`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MessageCounts {
    words: u32,
    sentences: u32,
    new_sentence: bool,
}

impl Default for MessageCounts {
    fn default() -> Self {
        MessageCounts {
            words: 0,
            sentences: 0,
            new_sentence: true,
        }
    }
}

impl MessageCounts {
    /// `TranslateClause`'s bookkeeping around one clause.  A clause of blanks is no sentence
    /// and hands its sentence start on to the next clause.
    fn clause(
        &mut self,
        source: &SourceClause,
        terminator: Terminator,
        codes: &[PhonemeCode],
        words: u32,
    ) -> ClauseCounters {
        // C's `isspace2`, unlike `char::is_whitespace`, takes only bytes up to the space.
        let blank = source.text.bytes().all(|b| (1..=b' ').contains(&b));
        let opens = self.new_sentence && !blank;
        self.sentences += u32::from(opens);
        let counters = ClauseCounters {
            start_char: source.start_char.max(0) as u32,
            start_word: self.words + 1,
            sentences: self.sentences,
            new_sentence: opens,
            end_char: source.end_char.max(0) as u32,
            end_ix: closing_pause_ix(source, codes),
        };
        self.words += words;
        self.new_sentence = terminator.is_sentence() || (blank && self.new_sentence);
        counters
    }
}

/// `sourceix` of the clause's closing pauses, which carry a mark after the last word.
/// `TranslateClause` leaves `source_index` one past the clause text's NUL.  A mark in a
/// clause with no word sits on the dummy phoneme of the empty `words[0]` (`sourceix` 0),
/// which the closing pause stands in for here.
fn closing_pause_ix(source: &SourceClause, codes: &[PhonemeCode]) -> u16 {
    let has_word = codes.iter().any(|c| !c.is_boundary && c.marker.is_none());
    if has_word || !carries_a_mark(&source.text) {
        wrap_u16((source.text.len() + 1) & 0x7ff)
    } else {
        0
    }
}

/// Whether the clause text holds the reader's embedded `<mark>` command.
fn carries_a_mark(text: &str) -> bool {
    text.split('\u{1}').skip(1).any(|command| {
        command
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with('M')
    })
}

/// Character of the [`Token::ClauseBoundary`] that ends a clause the reader or the length
/// limit cut, and that the driver adds when a clause text has none of its own.  The tokenizer
/// never maps it from text, where it is an ordinary private-use character as in C.
pub(crate) const TAG_CLAUSE_END: char = '\u{E002}';

/// Character of the [`Token::ClauseBoundary`] that ends the clause at an embedded voice change,
/// which C ends with `CLAUSE_VOICE`: no pause, no intonation, no sentence.
pub(crate) const VOICE_CLAUSE_END: char = '\u{E003}';

/// The text is one clause already: only a closing boundary ends it.
pub(super) fn single_clause(mut tokens: Vec<Token>) -> Vec<Token> {
    let last = tokens.iter().rposition(|t| !matches!(t, Token::Space));
    let closing = last.filter(|&i| matches!(tokens.get(i), Some(Token::ClauseBoundary(_))));
    let kept_dots: Vec<bool> = (0..tokens.len())
        .map(|i| {
            super::follows_colon_digits(&tokens, i)
                || super::unread_digit_at_end(tokens.get(..i).unwrap_or_default()).is_some()
        })
        .collect();
    for (i, (t, kept_dot)) in tokens.iter_mut().zip(kept_dots).enumerate() {
        match *t {
            Token::ClauseBoundary(_) if Some(i) == closing => {}
            Token::ClauseBoundary('.') if kept_dot => *t = Token::Punctuation(' '),
            Token::ClauseBoundary('.') => *t = Token::Space,
            Token::ClauseBoundary(c) => *t = Token::Punctuation(c),
            _ => {}
        }
    }
    if closing.is_none() {
        tokens.push(Token::ClauseBoundary(TAG_CLAUSE_END));
    }
    tokens
}

/// Index of the first sounding code of each word group, words being what the boundary codes
/// delimit.
fn word_group_starts(codes: &[PhonemeCode]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut open = true;
    for (i, c) in codes.iter().enumerate() {
        if c.is_boundary {
            open = true;
        } else if open && (c.marker.is_none() || c.own_word) {
            starts.push(i);
            open = false;
        }
    }
    starts
}

/// C gives a word whose `CalcWordLength` read no `charix` (the alias text of `<sub>` past the
/// reader's `charix_top`) a `sourceix` of 0: it starts no word in the phoneme list. A group
/// with a source on any code was read from the clause, so it is never sourceless.
pub(super) fn mark_sourceless_words(codes: &mut [PhonemeCode], cut: &[super::c_words::CutWord]) {
    let starts = word_group_starts(codes);
    if starts.len() != cut.len() {
        return;
    }
    for (&at, word) in starts.iter().zip(cut) {
        if word.sourceix != 0 || word.length != 0 {
            continue;
        }
        if let Some(group) = codes.get_mut(at..).filter(|g| !group_has_source(g)) {
            if let Some(first) = group.first_mut() {
                first.source = Some(super::SourceIx::default());
            }
        }
    }
}

/// Removes the `-g` gap before each word that has no source. C's `MakePhonemeList` puts the gap only
/// before a list entry with a `sourceix`, which the pause that ends the clause has: with no gap
/// left behind the word, the gap moves there. `from_dict` stays in step with `codes`.
pub(super) fn drop_sourceless_word_gaps(codes: &mut Vec<PhonemeCode>, from_dict: &mut Vec<bool>) {
    let mut gaps: Vec<usize> = (codes.iter().enumerate())
        .filter(|&(at, c)| c.is_sourceless() && !super::letters::in_inserted_gap(codes, at))
        .filter_map(|(at, _)| gap_before(codes, first_after_pauses(codes, at)))
        .collect();
    gaps.dedup();
    let last_gap = codes.iter().rposition(is_gap_marker);
    let moves = last_gap.is_some_and(|last| gaps.last() == Some(&last));
    let mut moved = Vec::new();
    for &gap in gaps.iter().rev() {
        let removed: Vec<PhonemeCode> = codes.drain(gap..(gap + 2).min(codes.len())).collect();
        from_dict.drain(gap.min(from_dict.len())..(gap + 2).min(from_dict.len()));
        if moves && moved.is_empty() {
            moved = removed;
        }
    }
    let silent =
        |c: &PhonemeCode| c.is_boundary || matches!(c.marker, Some(CodeMarker::Punctuation(_)));
    let end = codes.len() - codes.iter().rev().take_while(|c| silent(c)).count();
    if end <= from_dict.len() {
        from_dict.splice(end..end, moved.iter().map(|_| false));
    }
    codes.splice(end..end, moved);
}

/// The code at `at`, or the first one behind it that is no pause: the pause that opens a clause is
/// in one group with the word after it.
fn first_after_pauses(codes: &[PhonemeCode], at: usize) -> usize {
    let pause = |&i: &usize| {
        super::letters::in_inserted_gap(codes, i)
            || (codes.get(i))
                .is_some_and(|c| c.marker.is_some() || c.code == crate::phoneme::PHON_PAUSE)
    };
    let word = (at..codes.len()).find(|i| !pause(i));
    word.filter(|&i| codes.get(i).is_some_and(|c| !c.is_boundary))
        .unwrap_or(at)
}

fn is_gap_marker(c: &PhonemeCode) -> bool {
    matches!(c.marker, Some(CodeMarker::InsertedPause(n)) if n != 0)
}

/// The marker of the `-g` gap between the code at `at` and the phoneme before it.
fn gap_before(codes: &[PhonemeCode], at: usize) -> Option<usize> {
    let is_gap = |i: usize| codes.get(i).is_some_and(is_gap_marker);
    let between = |i: usize| {
        let after_marker = i.checked_sub(1).is_some_and(is_gap);
        after_marker
            || codes.get(i).is_some_and(|c| {
                c.code == super::PHON_END_WORD || c.is_boundary || c.marker.is_some()
            })
    };
    (0..at)
        .rev()
        .take_while(|&i| between(i))
        .find(|&i| is_gap(i))
}

fn group_has_source(group: &[PhonemeCode]) -> bool {
    group
        .iter()
        .take_while(|c| !c.is_boundary)
        .any(|c| c.source.is_some())
}

/// Replaces each token's own rendering with its words of the clause `line`, which is
/// authoritative, when the word counts add up to it.
fn cut_from_line(spoken: &mut [(bool, &str, String)], line: &str) {
    let pieces: Vec<&str> = line.split_whitespace().collect();
    let words = |phonemes: &str| phonemes.split_whitespace().count();
    if spoken.iter().map(|(_, _, p)| words(p)).sum::<usize>() != pieces.len() {
        return;
    }
    let mut rest = pieces.as_slice();
    for (_, _, phonemes) in spoken {
        let (own, tail) = rest.split_at(words(phonemes).min(rest.len()));
        *phonemes = own.join(" ");
        rest = tail;
    }
}

fn variant_gender(gender: char) -> i32 {
    match gender {
        'M' => 1,
        'F' => 2,
        _ => 0,
    }
}

/// What C's phoneme list does with the word start of a word.
#[derive(Clone, Copy)]
enum WordStart {
    Kept,
    Lost,
}

/// What the code `c` does with its word's start: a deleted or sourceless code loses it, and the
/// first listed phoneme or language switch keeps it. None leaves it to a later code.
fn word_start(c: &PhonemeCode) -> Option<WordStart> {
    let listed = !c.is_boundary
        && super::is_sound_code(c.code)
        && ![
            crate::phoneme::PHON_LENGTHEN,
            crate::phoneme::PHON_SYLLABIC,
            super::PHON_END_WORD,
        ]
        .contains(&c.code);
    match c.marker {
        Some(super::CodeMarker::Deleted) => Some(WordStart::Lost),
        Some(super::CodeMarker::LangSwitch(_)) => Some(WordStart::Kept),
        Some(_) => None,
        None if c.is_sourceless() => Some(WordStart::Lost),
        None => listed.then_some(WordStart::Kept),
    }
}

/// The word breaks C writes no space for: before a `-g` gap, before a word that lost its start, and,
/// when a clause opens with such words, before the first word that keeps one (`MakePhonemeList`).
#[derive(Default)]
struct UnwrittenSpaces {
    open: Vec<usize>,
    unwritten: Vec<usize>,
    awaiting: bool,
    started: bool,
    lost: bool,
    /// How many of the last `unwritten` breaks come before a `-g` gap with no break behind it yet:
    /// a word that starts there needs them. None when no such gap is open.
    before_gap: Option<usize>,
    /// An unread digit follows a word with no boundary: C's space before its pause word is
    /// the port's next break.
    glued_digits: bool,
    /// A stress mark holds the source of the word whose first phoneme comes next.
    source_on_mark: bool,
}

impl UnwrittenSpaces {
    fn read(mut self, codes: &[PhonemeCode], at: usize, c: &PhonemeCode) -> Self {
        if super::is_clause_end(c) {
            return Self::next_clause(self.unwritten);
        }
        if c.code == super::PHON_END_WORD {
            self.end_word(at);
        } else if is_gap_marker(c) {
            self.open_gap();
        } else if matches!(c.marker, Some(super::CodeMarker::Punctuation(d)) if d.is_numeric()) {
            self.open_digit_word();
        } else if let Some(start) = word_start(c) {
            self.start_word(start, c, is_silent_word_pause(codes, at));
            self.source_on_mark = false;
        } else if c.source.is_some() && super::is_stress_mark(c) {
            self.source_on_mark = true;
        }
        self
    }

    fn end_word(&mut self, at: usize) {
        self.open.push(at);
        self.awaiting = true;
        self.before_gap = None;
        self.source_on_mark = false;
    }

    fn open_gap(&mut self) {
        self.before_gap = Some(self.open.len());
        self.unwritten.append(&mut self.open);
        self.awaiting = false;
        self.source_on_mark = false;
    }

    fn start_word(&mut self, start: WordStart, c: &PhonemeCode, before_mark: bool) {
        if self.awaiting {
            self.settle(start);
        } else if before_mark || (c.source.is_none() && c.code == crate::phoneme::PHON_PAUSE) {
            // The text writer puts the word's space behind a bracket pause.
            self.before_gap = None;
        } else if (c.source.is_some() || self.source_on_mark) && matches!(start, WordStart::Kept) {
            self.start_behind_gap();
        }
    }

    fn start_behind_gap(&mut self) {
        if let Some(breaks) = self.before_gap.take() {
            let unwritten = self.unwritten.len().saturating_sub(breaks);
            self.unwritten.truncate(unwritten);
            self.started = true;
        }
    }

    fn next_clause(unwritten: Vec<usize>) -> Self {
        Self {
            unwritten,
            awaiting: true,
            ..Self::default()
        }
    }

    fn open_digit_word(&mut self) {
        // C writes a space after an unread digit's pause word. The port has no boundary
        // there, so the break before the digit stands for it and stays.
        if self.awaiting {
            self.open.clear();
        } else {
            self.glued_digits = true;
        }
        self.awaiting = true;
        self.started = true;
    }

    fn settle(&mut self, start: WordStart) {
        self.awaiting = false;
        if self.glued_digits && !self.open.is_empty() {
            self.glued_digits = false;
            self.open.clear();
        }
        let first_after_lost = !self.started && self.lost;
        match start {
            WordStart::Kept if !first_after_lost => self.open.clear(),
            _ => self.unwritten.append(&mut self.open),
        }
        self.lost |= matches!(start, WordStart::Lost);
        self.started |= matches!(start, WordStart::Kept);
    }
}

fn unwritten_spaces(codes: &[PhonemeCode]) -> Vec<usize> {
    let clause = UnwrittenSpaces::next_clause(Vec::new());
    (codes.iter().enumerate())
        .filter(|&(at, _)| !is_pre_pause(codes, at))
        .fold(clause, |spaces, (at, c)| spaces.read(codes, at, c))
        .unwritten
}

/// Whether the code at `at` opens the double pause of a bracket behind a phoneme word without a
/// sound, whose source it holds. C gives that word no entry, so the pause starts no word.
fn is_silent_word_pause(codes: &[PhonemeCode], at: usize) -> bool {
    let is_pause = |k: &PhonemeCode| !k.is_boundary && k.code == crate::phoneme::PHON_PAUSE;
    let Some([first, second, end, mark]) = codes.get(at..at + 4) else {
        return false;
    };
    is_pause(first)
        && is_pause(second)
        && second.source.is_none()
        && end.code == super::PHON_END_WORD
        && matches!(mark.marker, Some(super::CodeMarker::Punctuation(p)) if !p.is_numeric())
}

/// Whether the code at `at` is a pause C inserts in front of a bracket or quote, which carries no
/// word start (`SetPlist2`).
fn is_pre_pause(codes: &[PhonemeCode], at: usize) -> bool {
    let is_pause = |k: &PhonemeCode| {
        let pauses = [
            crate::phoneme::PHON_PAUSE,
            crate::phoneme::PHON_PAUSE_NOLINK,
        ];
        !k.is_boundary && pauses.contains(&k.code)
    };
    codes
        .get(at)
        .is_some_and(|k| is_pause(k) && k.source.is_none())
        && (codes
            .iter()
            .skip(at)
            .find(|k| !is_pause(k) && !super::is_phoneme_flag(k)))
        .is_some_and(
            |k| matches!(k.marker, Some(super::CodeMarker::Punctuation(p)) if !p.is_numeric()),
        )
}

/// The codes without the word boundaries C writes no space for: before each word whose `sourceix`
/// is 0, and those of [`UnwrittenSpaces`].
fn without_sourceless_gaps(codes: &[PhonemeCode]) -> Vec<PhonemeCode> {
    let sourceless = Some(super::SourceIx::default());
    let mut gap = vec![false; codes.len()];
    let is_gap = |k: &PhonemeCode| k.is_boundary && k.code == super::PHON_END_WORD;
    let starts_word = |k: &PhonemeCode| k.own_word && k.source.is_some() && k.source != sourceless;
    for at in unwritten_spaces(codes) {
        if let Some(flag) = gap.get_mut(at) {
            *flag = true;
        }
    }
    for at in (0..codes.len()).filter(|&i| codes.get(i).is_some_and(|c| c.source == sourceless)) {
        let run = codes
            .iter()
            .take(at)
            .rev()
            .take_while(|k| (k.marker.is_some() && !starts_word(k)) || is_gap(k))
            .count();
        let start = at - run;
        for (flag, k) in gap.iter_mut().zip(codes).skip(start).take(run) {
            *flag |= is_gap(k);
        }
    }
    let kept = codes
        .iter()
        .zip(gap)
        .filter(|(_, g)| !g)
        .map(|(c, _)| c.clone())
        .collect();
    gaps_behind_pauses(kept)
}

/// The codes with each `-g` gap behind the bracket pauses that follow it, where C writes it.
fn gaps_behind_pauses(mut codes: Vec<PhonemeCode>) -> Vec<PhonemeCode> {
    for at in 0..codes.len() {
        let is_gap = codes.get(at).is_some_and(is_gap_marker);
        let end = is_gap.then(|| bracket_pauses_end(&codes, at + 2));
        if let Some(run) = end.and_then(|end| codes.get_mut(at..end)) {
            run.rotate_left(2);
        }
    }
    codes
}

/// The end of the bracket pauses that stand in the same word at `from`, or `from` when none do. A
/// typed `-` between or behind them lands on a pause, so it belongs to them.
fn bracket_pauses_end(codes: &[PhonemeCode], from: usize) -> usize {
    let mut end = from;
    for (at, c) in codes.iter().enumerate().skip(from) {
        let passed = end > from;
        let is_syllabic = c.marker.is_none() && c.code == crate::phoneme::PHON_SYLLABIC;
        if is_mark(c) || (is_syllabic && !passed && c.source.is_none()) {
            continue;
        }
        if !(is_syllabic && passed || is_bracket_pause(codes, at, passed)) {
            break;
        }
        end = at + 1;
    }
    end
}

fn is_mark(c: &PhonemeCode) -> bool {
    matches!(c.marker, Some(super::CodeMarker::Punctuation(_)))
}

/// Whether the code at `at` is a pause of a bracket or quote. Behind another one, which `follows`
/// says, it may hold the source of a word without a sound.
fn is_bracket_pause(codes: &[PhonemeCode], at: usize, follows: bool) -> bool {
    let is_pause = |c: &PhonemeCode| c.marker.is_none() && c.code == crate::phoneme::PHON_PAUSE;
    codes.get(at).is_some_and(|c| {
        is_pause(c)
            && (follows || c.source.is_none() || is_silent_word_pause(codes, at))
            && !is_typed_after_syllabic(codes, at)
    })
}

/// Whether the pause at `at` is typed behind a `-` that holds the source of their word. No mark
/// follows such a pause.
fn is_typed_after_syllabic(codes: &[PhonemeCode], at: usize) -> bool {
    let repeats = |c: &PhonemeCode| matches!(c.marker, Some(super::CodeMarker::Syllabic));
    let before = (0..at)
        .rev()
        .filter(|&i| !super::letters::in_inserted_gap(codes, i))
        .filter_map(|i| codes.get(i))
        .find(|c| !is_mark(c) && !repeats(c));
    let in_run = |c: &&PhonemeCode| {
        c.marker.is_none() && [crate::phoneme::PHON_PAUSE, super::PHON_END_WORD].contains(&c.code)
    };
    let after = codes.iter().skip(at).find(|c| !in_run(c));
    before.is_some_and(|c| c.code == crate::phoneme::PHON_SYLLABIC && c.source.is_some())
        && !after.is_some_and(is_mark)
}

/// Speech settings the SSML parameter stack starts from (C `param_stack[0]`).
#[derive(Clone, Debug)]
pub struct SsmlSettings {
    pub rate_wpm: i32,
    /// `espeakSSML_BREAK_MUL` as a percentage.
    pub break_mul: i32,
    /// `espeakVOLUME`, the amplitude that `<prosody volume>` scales.
    pub volume: i32,
    /// `espeakPITCH`, the base pitch that `<prosody pitch>` scales.
    pub pitch: i32,
    /// `espeakRANGE`, the pitch range that `<prosody range>` scales.
    pub range: i32,
    /// The `+variant` of the base voice as it was named (`m3`, `whisper`, `3`); empty for none.
    pub base_variant: String,
    /// C's `embedded_value[EMBED_S]` as the text starts: the speed an earlier embedded command
    /// left, which `ReadClause` reads. `None` starts it at `rate_wpm`: no render came before, or
    /// the rate was set since.
    pub embedded_speed: Option<i32>,
}

impl Default for SsmlSettings {
    fn default() -> Self {
        SsmlSettings {
            rate_wpm: 175,
            break_mul: 100,
            volume: 100,
            pitch: 50,
            range: 50,
            base_variant: String::new(),
            embedded_speed: None,
        }
    }
}

/// One clause after `TranslateClause`.
#[derive(Clone, Debug)]
pub struct TranslatedClause {
    pub codes: Vec<PhonemeCode>,
    pub terminator: Terminator,
    pub eof: bool,
    /// The voice id to switch to once this clause is spoken.
    pub voice_after: Option<String>,
    /// Index into [`SsmlDocument::voices`] of the voice that translated the clause.
    pub voice: usize,
    pub counters: ClauseCounters,
    /// The `sourceix` of each entry of C's `words[]`, which word numbers count.
    pub(super) word_ix: Vec<u32>,
    /// Which source token `codes` came from, span by span.
    pub(super) tokens: Vec<super::TokenCodes>,
    /// [`SourceClause::end_mark`].
    pub(super) end_mark: Option<char>,
    /// [`SourceClause::mark`].
    mark: Option<char>,
    /// The last word translated once this clause is.
    last_word: super::LastWord,
}

/// The clause mark with `terminator`'s intonation, for a clause that no ASCII mark ended.
fn mark_of(terminator: Terminator) -> char {
    match u32::from(terminator.intonation()) << 12 {
        0x1000 => ',',
        0x2000 => '?',
        0x3000 => '!',
        _ => '.',
    }
}

fn boundary(mark: char) -> PhonemeCode {
    PhonemeCode {
        is_boundary: true,
        clause_char: Some(mark),
        ..Default::default()
    }
}

/// What one `espeak_Synth` call leaves for the next: the voice the translator stays on and C's
/// process-wide `option_tone_flags`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entering {
    pub voice: Option<String>,
    pub tone_flags: Option<i32>,
}

/// The voice C's `espeak_SetVoiceByName` selected, for a translator on the voice that a `<voice>`
/// in an earlier call left in effect. C's `InitText2` keeps the selected voice as the bottom of
/// the markup stack, so closing tags go back to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedVoice {
    pub lang: String,
    /// The variant's name without the `+`; empty for none.
    pub variant: String,
    /// The id (`file` or `file+variant`) of the voice in effect.
    pub in_effect: String,
}

/// What an earlier call left for the one that starts.
#[derive(Clone, Copy, Default)]
struct Opening<'a> {
    entering: Option<&'a Entering>,
    selected: Option<&'a SelectedVoice>,
}

/// The clauses of a markup text and the voices that translated them; voice 0 is the base.
pub struct SsmlDocument<'a> {
    base: &'a Translator,
    /// The base with the capitals emphasis of the entering tone flags, when that differs.
    carried_base: Option<Translator>,
    others: Vec<(String, Translator)>,
    pub clauses: Vec<TranslatedClause>,
    names: NameData,
    /// The clause the reader was in at each URI callback, in call order.
    pub uri_clauses: Vec<usize>,
    skipped: usize,
    /// The last `intonation` keyword of the voices the text selected, C's `option_tone_flags`.
    pub tone_flags: Option<i32>,
    /// `tone_flags` once the reader had read each clause.
    clause_tone_flags: Vec<Option<i32>>,
    /// A `<voice>` was selected by the text: C's new translator has no intonation group.
    voice_switched: bool,
    /// `voice_switched` once the reader had read each clause.
    clause_voice_switched: Vec<bool>,
    /// The last voice selected by the entering voice or a `<voice>`; `None` when neither did.
    ending_voice: Option<String>,
    /// `ending_voice` once the reader had read each clause.
    clause_voices: Vec<Option<String>>,
    /// C's `embedded_value[EMBED_S]` after the clauses read so far.
    embedded_speed: i32,
}

impl SsmlDocument<'_> {
    /// C's `embedded_value[EMBED_S]` once every clause is spoken, which a following text starts
    /// with unless the rate was set in between (see [`SsmlSettings::embedded_speed`]).
    pub fn embedded_speed(&self) -> i32 {
        self.embedded_speed
    }

    /// The voice the translator stays on after the call, which the next call to
    /// `espeak_Synth` starts in; `None` when no voice was ever selected.
    pub fn ending_voice(&self) -> Option<&str> {
        self.ending_voice.as_deref()
    }

    /// [`ending_voice`](Self::ending_voice) once the reader has read clause `clause`: the voice
    /// a call that the synth callback stops in that clause leaves. Past the last clause it is the
    /// ending voice.
    pub fn voice_through(&self, clause: usize) -> Option<&str> {
        self.clause_voices
            .get(clause)
            .map_or(self.ending_voice(), Option::as_deref)
    }

    /// The voice and tone flags the next call starts with.
    pub fn ending(&self) -> Entering {
        Entering {
            voice: self.ending_voice.clone(),
            tone_flags: self.tone_flags,
        }
    }

    /// C's `option_tone_flags` once the reader has read clause `clause`: the last `intonation`
    /// keyword of the voices selected up to and including it.  A call the synth callback stops
    /// in that clause leaves this, not [`tone_flags`](Self::tone_flags).
    pub fn tone_flags_through(&self, clause: usize) -> Option<i32> {
        self.clause_tone_flags
            .get(clause)
            .copied()
            .unwrap_or(self.tone_flags)
    }

    /// Whether the text selected a `<voice>`, or the call started in a carried voice.
    pub fn has_voice_switch(&self) -> bool {
        self.voice_switched
    }

    /// Whether the reader had selected a `<voice>`, or the call started in a carried voice,
    /// once it had read clause `clause`.
    pub fn voice_switched_through(&self, clause: usize) -> bool {
        self.clause_voice_switched
            .get(clause)
            .copied()
            .unwrap_or(self.voice_switched)
    }

    /// How many leading clauses come before the start position and are not spoken.
    pub fn skipped_clauses(&self) -> usize {
        self.skipped
    }

    /// The `<mark>` name a marker's value addresses (`namedata + value`).
    pub fn mark_name(&self, value: i32) -> Option<&str> {
        self.names.get(usize::try_from(value).ok()?)
    }

    pub fn translator(&self, voice: usize) -> &Translator {
        voice
            .checked_sub(1)
            .and_then(|ix| self.others.get(ix))
            .map_or(self.base_translator(), |(_, translator)| translator)
    }

    fn base_translator(&self) -> &Translator {
        self.carried_base.as_ref().unwrap_or(self.base)
    }

    /// The voice ids in the order of [`TranslatedClause::voice`]; the base voice is `None`.
    pub fn voice_id(&self, voice: usize) -> Option<&str> {
        voice
            .checked_sub(1)
            .and_then(|ix| self.others.get(ix))
            .map(|(id, _)| id.as_str())
    }

    /// The `Replace:` lines of each clause; empty unless the translation ran traced.
    pub fn replace_lines(&self) -> Vec<Vec<String>> {
        let lines = |c: &TranslatedClause| {
            c.codes
                .iter()
                .filter_map(|code| match &code.marker {
                    Some(CodeMarker::Replaced(line)) => Some(line.clone()),
                    _ => None,
                })
                .collect()
        };
        self.clauses.iter().map(lines).collect()
    }

    /// One `--ipa` line per clause, empty clauses included (C prints `"%s\n"` per clause).
    pub fn ipa_lines(&self, preserve_punctuation: bool) -> Result<Vec<String>> {
        let mut tables = super::SwitchTables::default();
        let line = |c: &TranslatedClause| {
            let t = self.translator(c.voice);
            t.clause_ipa(
                &c.codes,
                preserve_punctuation,
                t.options.ipa_separator,
                t.options.ipa_tie,
                &mut tables,
            )
        };
        self.clauses.iter().map(line).collect()
    }

    /// Each source token that was spoken: whether the text holds it, its word, and its part of
    /// its clause's `--ipa` line.
    pub(super) fn token_ipa(&self) -> Result<Vec<(bool, &str, String)>> {
        let mut tables = super::SwitchTables::default();
        let mut out = Vec::new();
        for clause in &self.clauses {
            out.extend(self.clause_token_ipa(clause, &mut tables)?);
        }
        Ok(out)
    }

    fn clause_token_ipa<'c>(
        &self,
        clause: &'c TranslatedClause,
        tables: &mut super::SwitchTables,
    ) -> Result<Vec<(bool, &'c str, String)>> {
        let t = self.translator(clause.voice);
        let mut render = |codes: &[PhonemeCode]| {
            let (sep, tie) = (t.options.ipa_separator, t.options.ipa_tie);
            t.clause_ipa(codes, false, sep, tie, tables)
        };
        let line = render(&clause.codes)?;
        let mut spoken = Vec::with_capacity(clause.tokens.len());
        for token in &clause.tokens {
            let codes = clause.codes.get(token.codes.clone()).unwrap_or_default();
            let ipa = render(codes)?.trim().to_string();
            spoken.push((token.written, token.text.as_str(), ipa));
        }
        cut_from_line(&mut spoken, &line);
        spoken.retain(|(_, _, phonemes)| !phonemes.is_empty());
        Ok(spoken)
    }

    /// The clauses for synthesis.  A clause of another voice reads its phonemes from that
    /// voice's table, the way a `phonSWITCH` word does.
    pub fn clause_codes(&self) -> Vec<ClauseCodes> {
        self.clauses.iter().map(|c| self.synth_clause(c)).collect()
    }

    fn synth_clause(&self, clause: &TranslatedClause) -> ClauseCodes {
        let spoken: Vec<PhonemeCode> = clause
            .codes
            .iter()
            .filter(|c| !(c.code == 0 && c.is_boundary && c.marker.is_none()))
            .cloned()
            .collect();
        ClauseCodes {
            codes: spoken,
            terminator: clause.terminator,
            eof: clause.eof,
            voice_after: clause.voice_after.clone(),
            counters: Some(clause.counters),
            last_word: Some(clause.last_word.clone()),
        }
    }

    /// The codes of every clause, each closed by a boundary code with its mark.  The last
    /// clause takes one only when a mark ends it.
    pub(super) fn joined_codes(&self) -> Vec<PhonemeCode> {
        let last = self.clauses.len().saturating_sub(1);
        let mut out = Vec::new();
        for (n, clause) in self.clauses.iter().enumerate() {
            out.extend(self.synth_clause(clause).codes);
            // The space the reader left before the mark ends no word of its own.
            if out.last().is_some_and(super::is_end_word) {
                out.pop();
            }
            let mark = clause
                .mark
                .or_else(|| (n < last).then(|| mark_of(clause.terminator)));
            out.extend(mark.map(boundary));
        }
        out
    }

    /// The boundary that closes a last clause with nothing to say, when no mark ended it.
    pub(super) fn empty_close(&self) -> Option<PhonemeCode> {
        let (last, earlier) = self.clauses.split_last()?;
        let silent = |c: &PhonemeCode| c.is_boundary || c.marker.is_some();
        let empty = !earlier.is_empty()
            && last.end_mark.is_none()
            && self.synth_clause(last).codes.iter().all(silent);
        empty.then(|| boundary(mark_of(last.terminator)))
    }

    /// One `-x` line per clause.
    pub fn mnemonic_lines(&self, sep: Option<char>, tie: Option<char>) -> Result<Vec<String>> {
        let mut tables = super::SwitchTables::default();
        self.clauses
            .iter()
            .map(|c| {
                self.translator(c.voice)
                    .clause_mnemonics(&c.codes, sep, tie, &mut tables)
            })
            .collect()
    }
}

impl Translator {
    /// Read and translate a markup text clause by clause.
    pub fn translate_ssml(&self, text: &str, settings: SsmlSettings) -> Result<SsmlDocument<'_>> {
        self.translate_ssml_with_sounds(text, settings, &|_| None)
    }

    /// As [`translate_ssml`](Self::translate_ssml); `load_sound` is `LoadSoundFile2`: the
    /// sound-icon index of an `<audio src>` file, or `None` when it cannot be loaded.
    pub fn translate_ssml_with_sounds(
        &self,
        text: &str,
        settings: SsmlSettings,
        load_sound: &dyn Fn(&str) -> Option<i32>,
    ) -> Result<SsmlDocument<'_>> {
        self.translate_ssml_with_hooks(text, settings, load_sound, None)
    }

    /// As [`translate_ssml_with_sounds`](Self::translate_ssml_with_sounds); `uri_callback` is the
    /// `espeak_SetUriCallback` hook: `<audio src>` goes to it as `(uri, xmlbase)` and a result of 0
    /// accepts the audio as a PLAY event.
    pub fn translate_ssml_with_hooks(
        &self,
        text: &str,
        settings: SsmlSettings,
        load_sound: &dyn Fn(&str) -> Option<i32>,
        uri_callback: Option<&super::readclause::ssml_tag::UriCallback>,
    ) -> Result<SsmlDocument<'_>> {
        self.translate_ssml_continuing(
            text,
            settings,
            load_sound,
            uri_callback,
            &Entering::default(),
        )
    }

    /// As [`translate_ssml_with_hooks`](Self::translate_ssml_with_hooks) for a call that follows
    /// one which left the translator on the voice `entering.voice` and `option_tone_flags` at
    /// `entering.tone_flags`: C's `InitText2` resets the markup stack but not the translator or
    /// the flags. Pass `Entering::default()` when no call has selected a voice yet.
    pub fn translate_ssml_continuing(
        &self,
        text: &str,
        settings: SsmlSettings,
        load_sound: &dyn Fn(&str) -> Option<i32>,
        uri_callback: Option<&super::readclause::ssml_tag::UriCallback>,
        entering: &Entering,
    ) -> Result<SsmlDocument<'_>> {
        let reading = Reading {
            ssml: true,
            start: None,
        };
        let opening = Opening {
            entering: Some(entering),
            selected: None,
        };
        self.translate_message_from(text, settings, reading, load_sound, uri_callback, opening)
    }

    /// As [`translate_ssml_with_hooks`](Self::translate_ssml_with_hooks), for markup or
    /// plain text, speaking from `reading.start`: the clauses before it keep their counts
    /// but have no phonemes (see [`SsmlDocument::skipped_clauses`]).
    pub fn translate_message(
        &self,
        text: &str,
        settings: SsmlSettings,
        reading: Reading<'_>,
        load_sound: &dyn Fn(&str) -> Option<i32>,
        uri_callback: Option<&super::readclause::ssml_tag::UriCallback>,
    ) -> Result<SsmlDocument<'_>> {
        self.translate_message_from(
            text,
            settings,
            reading,
            load_sound,
            uri_callback,
            Opening::default(),
        )
    }

    /// As [`translate_message`](Self::translate_message), where `self` is the translator of the
    /// voice an earlier call left in effect and closing tags go back to the `selected` voice.
    pub fn translate_message_in_effect(
        &self,
        text: &str,
        settings: SsmlSettings,
        reading: Reading<'_>,
        load_sound: &dyn Fn(&str) -> Option<i32>,
        uri_callback: Option<&super::readclause::ssml_tag::UriCallback>,
        selected: Option<&SelectedVoice>,
    ) -> Result<SsmlDocument<'_>> {
        let opening = Opening {
            entering: None,
            selected,
        };
        self.translate_message_from(text, settings, reading, load_sound, uri_callback, opening)
    }

    fn translate_message_from(
        &self,
        text: &str,
        settings: SsmlSettings,
        reading: Reading<'_>,
        load_sound: &dyn Fn(&str) -> Option<i32>,
        uri_callback: Option<&super::readclause::ssml_tag::UriCallback>,
        opening: Opening<'_>,
    ) -> Result<SsmlDocument<'_>> {
        // Only markup selects voices, and listing them reads every voice file.
        let (voices, all_voices) = if reading.ssml {
            (list_voices(&self.data_dir), list_catalog(&self.data_dir))
        } else {
            Default::default()
        };
        let catalog = EntryCatalog(&all_voices);
        let env = self.ssml_env(&catalog, load_sound, uri_callback);
        let mut state = self.opening_state(&voices, &catalog, &settings, opening.selected);
        state.skip_marker = start::skip_marker(reading.start);
        let options = ReaderOptions {
            ssml: reading.ssml,
            phoneme_input: self.phoneme_input,
            ..self.reader_options()
        };
        let mut reader = ClauseReader::new(text, options, SsmlTags::new(state, env));
        start::arm(reading.start, &mut reader);
        let mut doc = SsmlDocument::empty(self);
        doc.embedded_speed = settings.embedded_speed.unwrap_or(settings.rate_wpm);
        let entering = opening.entering.cloned().unwrap_or_default();
        let catalogs = (voices.as_slice(), all_voices.as_slice());
        doc.read(&mut reader, reading.start, catalogs, &entering)?;
        Ok(doc)
    }

    fn ssml_env<'e>(
        &self,
        voices: &'e EntryCatalog<'e>,
        load_sound: &'e dyn Fn(&str) -> Option<i32>,
        uri_callback: Option<&'e super::readclause::ssml_tag::UriCallback>,
    ) -> SsmlEnv<'e> {
        SsmlEnv {
            voices,
            tone_language: crate::dictionary::rules::tone_language(&self.options.lang),
            n_outbuf: ReaderOptions::default().n_buf,
            pause_factors: &pause_factors,
            load_sound,
            uri_callback,
        }
    }

    /// The reader's markup state as a message starts.
    fn opening_state(
        &self,
        voices: &[VoiceEntry],
        catalog: &EntryCatalog<'_>,
        settings: &SsmlSettings,
        selected: Option<&SelectedVoice>,
    ) -> SsmlState {
        let (lang, variant) = selected.map_or(
            (self.options.lang.as_str(), settings.base_variant.as_str()),
            |s| (s.lang.as_str(), s.variant.as_str()),
        );
        let base = self.base_voice(voices, lang, variant);
        let variant = crate::voices::variant_file_name(variant);
        let mut state = SsmlState::new(self.speech_defaults(settings), base, &variant);
        state.voice.current_voice_id = state.voice.voice_from_stack(catalog, 1);
        if let Some(id) = selected.map(|s| s.in_effect.as_str()) {
            if let Some(entry) = voice_file_entry(catalog.0, id) {
                state.voice.voice_loaded(language_names(entry), id);
            }
        }
        state
    }

    pub(super) fn translate_source_clause(
        &self,
        clause: SourceClause,
        voice: usize,
        carry: &mut ClauseCarry,
    ) -> Result<TranslatedClause> {
        let terminator = match clause.tone_override {
            Some(tone) => Terminator::from_bits(
                (clause.terminator.bits() & !0x7000) | (u32::from(tone) << 12),
            ),
            None => clause.terminator,
        };
        let no_tonic = u32::from(terminator.intonation()) == u32::from(INTONATION_NONE);
        let say_as = carry.say_as;
        let cut = self.cut_clause_words(&clause.text, &clause.charix, say_as.mode, say_as.digits());
        carry.dot_after_last_word = clause.terminator.dot_after_last_word();
        let mut tokens = Vec::new();
        let codes =
            self.translate_clause(&clause.text, no_tonic, carry, &cut, Some(&mut tokens))?;
        let abbreviated = clause.terminator.dot_after_last_word()
            && codes
                .iter()
                .any(|c| matches!(c.marker, Some(CodeMarker::AbbreviationDot)));
        let terminator = if abbreviated {
            terminator.after_abbreviation()
        } else {
            terminator
        };
        let counters = carry
            .counts
            .clause(&clause, terminator, &codes, sat(cut.len()));
        let word_ix = cut.iter().map(|w| w.sourceix.max(0) as u32).collect();
        Ok(TranslatedClause {
            codes,
            terminator,
            eof: clause.eof,
            voice_after: clause.voice_change,
            voice,
            counters,
            word_ix,
            tokens,
            end_mark: clause.end_mark,
            mark: clause.mark,
            last_word: carry.last_word.clone(),
        })
    }

    fn speech_defaults(&self, settings: &SsmlSettings) -> [i32; N_SPEECH_PARAM] {
        let mut d = [0; N_SPEECH_PARAM];
        d[P_RATE] = settings.rate_wpm;
        d[P_VOLUME] = settings.volume;
        d[P_PITCH] = settings.pitch;
        d[P_RANGE] = settings.range;
        d[P_PUNCTUATION] = i32::from(self.options.punct.is_some());
        d[P_CAPITALS] = i32::from(self.options.capitals);
        d[P_SSML_BREAK_MUL] = settings.break_mul;
        d
    }

    fn own_voice_entry<'v>(&self, voices: &'v [VoiceEntry]) -> Option<&'v VoiceEntry> {
        voice_entry_for(voices, &self.options.lang)
    }

    /// `SetVoiceStack` after `espeak_ng_SetVoiceByName`: the name as given, the identifier of the
    /// voice file that `LoadVoice` loaded and its language. The variant file's `gender` line sets
    /// the gender `espeak_GetCurrentVoice` reports.
    fn base_voice(&self, voices: &[VoiceEntry], lang: &str, variant: &str) -> BaseVoice {
        let entry = voice_entry_for(voices, lang);
        let languages = entry
            .map(|v| v.languages.iter().map(|(l, _)| l.clone()).collect())
            .unwrap_or_else(|| vec![lang.to_string()]);
        let with_variant = |stem: &str, v: &str| {
            if variant.is_empty() {
                stem.to_string()
            } else {
                format!("{stem}+{v}")
            }
        };
        let file =
            crate::voices::load_variant(&self.data_dir, variant).filter(|_| !variant.is_empty());
        BaseVoice {
            identifier: entry
                .map(|v| with_variant(&v.file, &crate::voices::variant_file_name(variant))),
            name: with_variant(lang, variant),
            languages,
            current_gender: file.map(|v| variant_gender(v.gender)),
            ..BaseVoice::default()
        }
    }

    pub(super) fn reader_options(&self) -> ReaderOptions {
        let punctlist = self.options.punct.clone().unwrap_or_default();
        ReaderOptions {
            ssml: true,
            punctuation: match &self.options.punct {
                Some(list) if list.is_empty() => 1,
                Some(_) => 2,
                None => 0,
            },
            punctlist,
            capitals: u32::from(self.options.capitals),
            ..ReaderOptions::default()
        }
    }

    /// The phoneme string of one clause in `format`.
    pub(super) fn clause_line(
        &self,
        codes: &[PhonemeCode],
        format: crate::engine::PhonemeTrace,
    ) -> Result<String> {
        let tables = &mut super::SwitchTables::default();
        if format.ipa {
            self.clause_ipa(codes, false, format.separator, format.tie, tables)
        } else {
            self.clause_mnemonics(codes, format.separator, format.tie, tables)
        }
    }

    fn clause_ipa(
        &self,
        codes: &[PhonemeCode],
        preserve_punctuation: bool,
        separator: Option<char>,
        tie: Option<char>,
        tables: &mut super::SwitchTables,
    ) -> Result<String> {
        let loaded = self.loaded_data()?;
        let codes = self.lowered_codes(codes, &loaded.phdata);
        let ipa = super::phoneme_ipa::codes_to_ipa_with(
            &codes,
            &loaded.phdata,
            &self.data_dir,
            &self.options.lang,
            super::phoneme_ipa::IpaMarks {
                preserve_punctuation,
                tie,
                sep: separator,
            },
            tables,
        );
        Ok(ipa.trim_end_matches('\n').replace('\n', " "))
    }

    fn clause_mnemonics(
        &self,
        codes: &[PhonemeCode],
        sep: Option<char>,
        tie: Option<char>,
        tables: &mut super::SwitchTables,
    ) -> Result<String> {
        let loaded = self.loaded_data()?;
        let codes = self.lowered_codes(codes, &loaded.phdata);
        let x = crate::phoneme_text::format_mnemonics_with(
            &codes,
            &loaded.phdata,
            sep,
            tie,
            &self.data_dir,
            &self.options.lang,
            tables,
        );
        Ok(x.trim_end_matches('\n').replace('\n', " "))
    }

    fn lowered_codes(
        &self,
        codes: &[PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
    ) -> Vec<PhonemeCode> {
        let codes = without_sourceless_gaps(codes);
        if crate::dictionary::rules::tone_language(&self.options.lang) {
            return codes.to_vec();
        }
        super::lower_stress_before_emphasis(&codes, phdata, &self.data_dir, &self.options.lang)
    }
}

impl<'a> SsmlDocument<'a> {
    fn empty(base: &'a Translator) -> SsmlDocument<'a> {
        SsmlDocument {
            base,
            carried_base: None,
            others: Vec::new(),
            clauses: Vec::new(),
            names: NameData::default(),
            uri_clauses: Vec::new(),
            skipped: 0,
            tone_flags: None,
            clause_tone_flags: Vec::new(),
            voice_switched: false,
            clause_voice_switched: Vec::new(),
            ending_voice: None,
            clause_voices: Vec::new(),
            embedded_speed: SsmlSettings::default().rate_wpm,
        }
    }

    /// `SpeakNextClause` until the reader is at the end; `voices` are the language
    /// voices and the whole catalog.
    fn read(
        &mut self,
        reader: &mut ClauseReader<SsmlTags<'_>>,
        start: Option<&StartAt>,
        catalogs: (&[VoiceEntry], &[VoiceEntry]),
        entering: &Entering,
    ) -> Result<()> {
        let mut carry = ClauseCarry {
            last_word: self.base.last_word(),
            start_word: start::word_number(start),
            ..ClauseCarry::default()
        };
        let mut voice = self.restore(reader, entering, catalogs);
        while !reader.at_end() {
            let translated = self.next_clause(reader, start, voice, &mut carry)?;
            if let Some(id) = &translated.voice_after {
                voice = self.select_voice(reader, id, catalogs);
            }
            self.clauses.push(translated);
            self.clause_tone_flags.push(self.tone_flags);
            self.clause_voice_switched.push(self.voice_switched);
            self.clause_voices.push(self.ending_voice.clone());
            crate::dictionary::rules::trace_clause_end();
        }
        self.names = reader.tags_mut().state.names.clone();
        self.uri_clauses = std::mem::take(&mut reader.tags_mut().state.uri_clauses);
        self.base.set_last_word(carry.last_word);
        Ok(())
    }

    /// Continues from the state an earlier call left. Carried tone flags win over the
    /// `intonation` keyword of the carried voice; without them the voice's flags apply.
    fn restore(
        &mut self,
        reader: &mut ClauseReader<SsmlTags<'_>>,
        entering: &Entering,
        catalogs: (&[VoiceEntry], &[VoiceEntry]),
    ) -> usize {
        self.tone_flags = entering.tone_flags;
        match entering.voice.as_deref() {
            Some(id) if entering.tone_flags.is_some() => self.enter_voice(reader, id, catalogs),
            Some(id) => self.select_voice(reader, id, catalogs),
            None => {
                let caps = self.emphasizes_caps();
                self.carried_base = (caps != self.base.options.emphasize_allcaps)
                    .then(|| self.base.with_emphasize_allcaps(caps));
                0
            }
        }
    }

    /// C's voice change: the translator and reader state move to the voice `id`. Its files'
    /// `intonation` keyword replaces the tone flags; without one the flags stay.
    fn select_voice(
        &mut self,
        reader: &mut ClauseReader<SsmlTags<'_>>,
        id: &str,
        catalogs: (&[VoiceEntry], &[VoiceEntry]),
    ) -> usize {
        let flags = self.voice_tone_flags(id, catalogs.1);
        self.tone_flags = flags.or(self.tone_flags);
        self.enter_voice(reader, id, catalogs)
    }

    /// Moves the translator and reader state to the voice `id`, which the document records as
    /// switched to and as its ending voice. The tone flags stay.
    fn enter_voice(
        &mut self,
        reader: &mut ClauseReader<SsmlTags<'_>>,
        id: &str,
        (voices, all_voices): (&[VoiceEntry], &[VoiceEntry]),
    ) -> usize {
        self.voice_switched = true;
        self.ending_voice = Some(id.to_string());
        if let Some(entry) = voice_file_entry(all_voices, id) {
            reader
                .tags_mut()
                .state
                .voice
                .voice_loaded(language_names(entry), id);
        }
        self.voice_for(id, voices, self.emphasizes_caps())
    }

    /// Whether capitals get emphasis: from the tone flags when known, otherwise from the base.
    fn emphasizes_caps(&self) -> bool {
        self.tone_flags
            .map_or(self.base.options.emphasize_allcaps, |f| f & 0x100 != 0)
    }

    fn next_clause(
        &mut self,
        reader: &mut ClauseReader<SsmlTags<'_>>,
        start: Option<&StartAt>,
        voice: usize,
        carry: &mut ClauseCarry,
    ) -> Result<TranslatedClause> {
        reader.tags_mut().state.reading_clause = self.clauses.len();
        let lang = ClauseLang {
            translator: self.translator(voice),
            embedded_speed: self.embedded_speed,
        };
        let clause = reader.next_clause(&lang);
        let unspoken = reader.skipping();
        let entering = unspoken.then(|| carry.last_word.clone());
        let mut translated = self
            .translator(voice)
            .translate_source_clause(clause, voice, carry)?;
        if unspoken && start::skip(start, reader, &mut translated) {
            self.skipped += 1;
            carry.last_word = entering.unwrap_or_default();
            translated.last_word = carry.last_word.clone();
        }
        self.embedded_speed = speed_after_codes(self.embedded_speed, &translated.codes);
        Ok(translated)
    }

    /// `option_tone_flags` after `LoadVoiceVariant(id)`: the `intonation` keyword of the voice
    /// file or its variant, `None` when neither has one.
    fn voice_tone_flags(&self, id: &str, all_voices: &[VoiceEntry]) -> Option<i32> {
        let (_, variant) = super::split_voice_variant(id);
        let files = crate::voices::voice_file_texts(
            &self.base.data_dir,
            voice_file_entry(all_voices, id),
            variant,
        );
        crate::synthesize::cgen::voicefile::tone_flags(&files)
    }

    /// The translator for the voice `id`, with the capitals emphasis the tone flags give.
    fn voice_for(&mut self, id: &str, voices: &[VoiceEntry], caps: bool) -> usize {
        if let Some(ix) = self
            .others
            .iter()
            .position(|(v, t)| v == id && t.options.emphasize_allcaps == caps)
        {
            return ix + 1;
        }
        let file = id.split('+').next().unwrap_or(id);
        let lang = voices
            .iter()
            .find(|v| v.file == file)
            .map(|v| v.language.clone());
        let own = lang.as_deref() == Some(self.base.options.lang.as_str())
            || self.base_id_is(file, voices);
        let dir = &self.base.data_dir;
        let tr = match lang
            .filter(|_| !own)
            .and_then(|l| Translator::new(&l, Some(dir)).ok())
        {
            Some(mut tr) => {
                tr.set_phoneme_input(self.base.phoneme_input);
                tr.options.emphasize_allcaps = caps;
                tr.options.word_gap = self.base.options.word_gap;
                tr
            }
            None if self.base_translator().options.emphasize_allcaps == caps => return 0,
            None => self.base.with_emphasize_allcaps(caps),
        };
        self.others.push((id.to_string(), tr));
        self.others.len()
    }

    fn base_id_is(&self, file: &str, voices: &[VoiceEntry]) -> bool {
        self.base
            .own_voice_entry(voices)
            .is_some_and(|v| v.file == file)
    }
}

fn voice_entry_for<'v>(voices: &'v [VoiceEntry], lang: &str) -> Option<&'v VoiceEntry> {
    select_voice_by_name(voices, lang).or_else(|| {
        voices
            .iter()
            .find(|v| v.language.eq_ignore_ascii_case(lang))
    })
}

/// The voice file a voice id (`file` or `file+variant`) names.
fn voice_file_entry<'v>(voices: &'v [VoiceEntry], id: &str) -> Option<&'v VoiceEntry> {
    let file = id.split('+').next().unwrap_or(id);
    voices.iter().find(|v| v.file == file)
}

/// `voice_languages` after `LoadVoice`: every `language` line except `variant`.
fn language_names(entry: &VoiceEntry) -> Vec<String> {
    entry
        .languages
        .iter()
        .filter(|(l, _)| l != "variant")
        .map(|(l, _)| l.clone())
        .collect()
}

fn pause_factors(wpm: i32) -> (i32, i32) {
    let mut speed = crate::synthesize::cgen::speed::Speed::default();
    speed.set(3, wpm, &crate::synthesize::cgen::voice::WVoice::default());
    (speed.pause_factor, speed.clause_pause_factor)
}

/// The language hooks `ReadClause` reads off the translator, and the speed it reads.
pub(super) struct ClauseLang<'a> {
    pub(super) translator: &'a Translator,
    /// C's `embedded_value[EMBED_S]` as the clause is read.
    pub(super) embedded_speed: i32,
}

/// `embedded_value[EMBED_S]` once `CalcLengths` has run the speed commands among `codes`.
fn speed_after_codes(wpm: i32, codes: &[PhonemeCode]) -> i32 {
    codes
        .iter()
        .filter_map(|c| match &c.marker {
            Some(CodeMarker::Embedded(cmd)) if cmd.letter == 'S' => Some(cmd),
            _ => None,
        })
        .fold(wpm, crate::synthesize::cgen::embedded_speed_after)
}

fn translator_name(lang: &str) -> u32 {
    let base = super::primary_bcp47_subtag(lang);
    base.bytes()
        .take(3)
        .fold(0, |acc, b| (acc << 8) | u32::from(b))
}

/// C `chars_ignore_default` and, for `persian`, `chars_ignore_zwnj_hyphen` (tr_languages.c).
fn chars_ignore(c: u32, persian: bool) -> CharMap {
    match c {
        0xad => CharMap::Ignore,
        0x200c if persian => CharMap::Replace(u32::from('-')),
        0x200c => CharMap::Ignore,
        0x640 if persian => CharMap::Ignore,
        _ => CharMap::Keep,
    }
}

impl ReaderLang for ClauseLang<'_> {
    fn translator_name(&self) -> u32 {
        translator_name(&self.translator.options.lang)
    }

    fn ordinal_dot(&self) -> bool {
        self.translator
            .options
            .number_grammar
            .ordinals
            .dot_marks_ordinal
    }

    fn lowercase_sentence(&self) -> bool {
        self.translator.options.number_grammar.lowercase_sentence
    }

    fn ignore_or_replace(&self, c: u32) -> CharMap {
        chars_ignore(c, self.translator_name() == translator_name("fa"))
    }

    fn lookup_special(&self, word: &str) -> Option<String> {
        let loaded = self.translator.loaded_data().ok()?;
        crate::dictionary::lookup::lookup(&loaded.dict, word, &Default::default())?;
        let found = super::word_to_phonemes(
            word,
            &loaded.dict,
            &loaded.phdata,
            &loaded.stress_opts,
            &self.translator.options,
        );
        let phonemes: Vec<u8> = found.phonemes.into_iter().filter(|&b| b != 0).collect();
        (!phonemes.is_empty())
            .then(|| self.translator.phoneme_mode_text(&phonemes))
            .flatten()
    }

    /// C `LookupCharName`: with `only`, the character's own list entry and nothing else.
    fn lookup_char_name(&self, c: u32, only: bool) -> String {
        let Some(c) = char::from_u32(c) else {
            return String::new();
        };
        if only {
            return self.lookup_special(&c.to_string()).unwrap_or_default();
        }
        let own = self
            .translator
            .char_name_phonemes(c)
            .filter(|ph| ph.first() != Some(&crate::phoneme::PHON_SWITCH));
        own.and_then(|ph| self.translator.phoneme_mode_text(&ph))
            .or_else(|| self.translator.english_char_name(c))
            .unwrap_or_else(|| format!("[{}(X1)(X1)(X1)]]", super::PHONEME_TEXT_MARK))
    }

    fn embedded_speed(&self) -> i32 {
        self.embedded_speed
    }
}

impl Translator {
    /// C `DecodeWithPhonemeMode`: phonemes as text the translator reads back verbatim.
    fn phoneme_mode_text(&self, phonemes: &[u8]) -> Option<String> {
        let text = self.decoded_name(phonemes)?;
        Some(format!("[{}{text}]]", super::PHONEME_TEXT_MARK))
    }

    fn decoded_name(&self, phonemes: &[u8]) -> Option<String> {
        let loaded = self.loaded_data().ok()?;
        let decoded = crate::dictionary::decode_phonemes(phonemes, &loaded.phdata);
        Some(decoded.strip_prefix("* ").unwrap_or(&decoded).to_string())
    }

    /// C `LookupCharName`'s second try: the English name, between switches to English and back.
    fn english_char_name(&self, c: char) -> Option<String> {
        let own = super::primary_bcp47_subtag(&self.options.lang);
        if own == "en" {
            return None;
        }
        let english = self.english_translator()?;
        let name = english.decoded_name(&english.listed_char_name_phonemes(c)?)?;
        Some(format!(
            "[{}_^_en {name} _^_{own}]]",
            super::PHONEME_TEXT_MARK
        ))
    }

    pub(super) fn english_translator(&self) -> Option<&Translator> {
        self.shared
            .english
            .get_or_init(|| {
                Translator::new("en", Some(&self.data_dir))
                    .ok()
                    .map(Box::new)
            })
            .as_deref()
    }
}

//! The clause phoneme list (`PHONEME_LIST`) built from translated codes, with
//! the stress handling `MakePhonemeList` does after translation.
use crate::phoneme::{
    PhonemeData, PhonemeTab, PHON_DEFAULTTONE, PHON_END_WORD, PHON_LENGTHEN, PHON_PAUSE,
    PHON_PAUSE_NOLINK, PHON_PAUSE_SHORT, PHON_SWITCH, PHON_SYLLABIC, PH_LIQUID, PH_NASAL, PH_PAUSE,
    PH_PREVOICE, PH_STRESS, PH_VFRICATIVE, PH_VOWEL, PH_VSTOP,
};
use crate::translate::readclause::Terminator;
use crate::translate::{CodeMarker, EmbeddedCmd, PhonemeCode, SourceIx};

pub const SFLAG_SEQCONTINUE: u16 = 0x01;
pub const SFLAG_EMBEDDED: u16 = 0x02;
pub const SFLAG_SYLLABLE: u16 = 0x04;
pub const SFLAG_LENGTHEN: u16 = 0x08;
pub const SFLAG_NEXT_PAUSE: u16 = 0x2000;

pub const PHLIST_START_OF_WORD: u8 = 1;
pub const PHLIST_END_OF_CLAUSE: u8 = 2;
pub const PHLIST_START_OF_SENTENCE: u8 = 4;
pub const PHLIST_START_OF_CLAUSE: u8 = 8;

/// One entry of C's `phoneme_list`.
#[derive(Clone, Debug)]
pub struct Ph {
    pub ph: PhonemeTab,
    pub typ: u8,
    pub stresslevel: u8,
    pub wordstress: u8,
    pub synthflags: u16,
    pub newword: u8,
    pub length: i32,
    pub env: usize,
    pub prepause: i32,
    pub amp: i32,
    pub pitch1: i32,
    pub pitch2: i32,
    pub embedded: Vec<EmbeddedCmd>,
    /// A pause `MakePhonemeList` inserts between words, after it has looked
    /// ahead from the phonemes before it.
    pub inserted: bool,
    /// A phoneme a program deletes came next in C's list, inside the word.
    pub deleted_next: bool,
    /// A phoneme a program deleted opened this phoneme's word, so the word stress still splits here.
    pub split_word: bool,
    /// The tone phoneme of a tone-language syllable (C's `tone_ph`).
    pub tone: Option<PhonemeTab>,
    pub tone_env: ToneEnv,
    /// C `sourceix`: the word this phoneme opens, in the clause source.
    pub source: Option<SourceIx>,
    /// The phoneme table a `phonSWITCH` entry selects (C's `phoneme_tab_list[tone_ph].name`).
    pub switch_name: Option<String>,
    /// The stress C's `TranslateWord2` gives a phoneme that is not a vowel: the
    /// last vowel's, or the next vowel's when it stands just before that vowel.
    /// It counts toward the word stress only.
    pub held_stress: u8,
}

/// What a tone phoneme's program selects: phondata offsets of its pitch and
/// amplitude envelopes (0 = none) and the first byte of the pitch envelope.
#[derive(Clone, Copy, Debug, Default)]
pub struct ToneEnv {
    pub pitch: u32,
    pub amp: u32,
    pub first: i32,
}

impl Ph {
    fn new(ph: PhonemeTab, stress: u8, newword: u8) -> Self {
        Ph {
            typ: ph.typ,
            ph,
            stresslevel: stress,
            wordstress: 0,
            synthflags: 0,
            newword,
            length: 0,
            env: 0,
            prepause: 0,
            amp: 20,
            pitch1: 255,
            pitch2: 255,
            embedded: Vec::new(),
            inserted: false,
            deleted_next: false,
            split_word: false,
            tone: None,
            tone_env: ToneEnv::default(),
            source: None,
            switch_name: None,
            held_stress: 0,
        }
    }

    pub fn code(&self) -> u8 {
        self.ph.code
    }
}

/// A translated clause: its phonemes and the punctuation that ended it.
pub struct Clause {
    pub list: Vec<Ph>,
    pub clause_char: Option<char>,
}

fn tab(phdata: &PhonemeData, code: u8) -> PhonemeTab {
    phdata
        .get(code)
        .cloned()
        .unwrap_or_else(|| phdata.get(PHON_PAUSE).cloned().unwrap_or_default())
}

/// One clause of the code stream, as `TranslateClause` hands it over.
pub struct ClauseCodes {
    pub codes: Vec<PhonemeCode>,
    pub terminator: Terminator,
    /// C `Eof()` after the clause was read.
    pub eof: bool,
    /// The voice id to switch to once this clause is generated.
    pub voice_after: Option<String>,
    /// The message-wide counts C reads while generating the clause; `None` for a clause built from bare phoneme codes.
    pub counters: Option<ClauseCounters>,
    /// What C's `word_phonemes` holds after the clause; `None` for a clause built from bare phoneme codes.
    pub last_word: Option<crate::translate::LastWord>,
}

/// What `TranslateClause` leaves in `clause_start_char`, `clause_start_word` and
/// `count_sentences` for `Generate`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClauseCounters {
    /// `clause_start_char`: added to each word's source index.
    pub start_char: u32,
    /// `clause_start_word`: the number of the clause's first word.
    pub start_word: u32,
    /// `count_sentences` after the clause.
    pub sentences: u32,
    /// `new_sentence2`: the clause opens a sentence.
    pub new_sentence: bool,
    /// `count_characters` once the clause is read: the position of its END event.
    pub end_char: u32,
    /// `source_index` once `TranslateClause` has consumed the clause's closing NUL: the `sourceix` of its two closing pauses.
    pub end_ix: u16,
}

impl ClauseCodes {
    fn plain(codes: Vec<PhonemeCode>, clause_char: Option<char>) -> Self {
        let terminator = if clause_char == Some(crate::translate::ssml_driver::VOICE_CLAUSE_END) {
            Terminator::VOICE
        } else {
            clause_char
                .and_then(|c| Terminator::from_codepoint(c as u32))
                .unwrap_or(Terminator::PERIOD)
        };
        ClauseCodes {
            codes,
            terminator,
            eof: false,
            voice_after: None,
            counters: None,
            last_word: None,
        }
    }
}

/// Whether these codes hold a word, as C's `word_count` counts one. A clause of nothing but
/// characters C turns into blanks holds none.
pub(crate) fn has_speech(codes: &[PhonemeCode]) -> bool {
    let blank_mark = |c: &PhonemeCode| matches!(&c.marker, Some(CodeMarker::Punctuation(p)) if crate::translate::is_blank_in_clause(*p));
    codes.iter().any(|c| match &c.marker {
        Some(CodeMarker::Punctuation(_)) => !blank_mark(c),
        Some(_) => true,
        None => c.code != 0 && !(c.code == PHON_END_WORD && codes.iter().any(blank_mark)),
    })
}

/// Whether the codes are word ends only.
pub(crate) fn only_word_ends(codes: &[PhonemeCode]) -> bool {
    codes
        .iter()
        .all(|c| c.marker.is_none() && (c.code == 0 || c.code == PHON_END_WORD))
}

/// Whether the codes are punctuation marks only, at least one of them a full-width bracket.
fn only_marks(codes: &[PhonemeCode]) -> bool {
    let fullwidth = |c: &PhonemeCode| {
        matches!(c.marker, Some(CodeMarker::Punctuation(p))
            if crate::translate::is_fullwidth_bracket(p))
    };
    codes.iter().any(fullwidth)
        && codes
            .iter()
            .all(|c| matches!(c.marker, Some(CodeMarker::Punctuation(_))))
}

/// Whether the codes are not empty and hold only punctuation marks and word ends.
fn silent_tail(codes: &[PhonemeCode]) -> bool {
    !codes.is_empty()
        && codes.iter().all(|c| match c.marker {
            Some(CodeMarker::Punctuation(_)) => true,
            None => c.code == 0 || c.code == PHON_END_WORD,
            Some(_) => false,
        })
}

pub(crate) fn ends_clause(c: &PhonemeCode) -> bool {
    c.code == 0 && c.is_boundary && c.marker.is_none()
}

/// The codes after the `clauses`-th clause boundary of [`split_clauses`], that boundary
/// excluded; empty when the stream has fewer boundaries.
pub fn after_clauses(codes: &[PhonemeCode], clauses: usize) -> &[PhonemeCode] {
    if clauses == 0 {
        return codes;
    }
    codes
        .iter()
        .enumerate()
        .filter(|(_, c)| ends_clause(c))
        .nth(clauses - 1)
        .and_then(|(ix, _)| codes.get(ix + 1..))
        .unwrap_or_default()
}

/// Split the code stream into clauses.
pub fn split_clauses(codes: &[PhonemeCode]) -> Vec<ClauseCodes> {
    let mut out = Vec::new();
    let mut cur: Vec<PhonemeCode> = Vec::new();
    for c in codes {
        if ends_clause(c) {
            let abbreviated = cur
                .iter()
                .any(|k| matches!(k.marker, Some(CodeMarker::AbbreviationDot)));
            let mut clause = ClauseCodes::plain(std::mem::take(&mut cur), c.clause_char);
            if abbreviated {
                clause.terminator = clause.terminator.after_abbreviation();
            }
            out.push(clause);
        } else {
            cur.push(c.clone());
        }
    }
    match out.last_mut() {
        Some(last) if only_marks(&last.codes) && silent_tail(&cur) => last.codes.extend(cur),
        _ if has_speech(&cur) => out.push(ClauseCodes::plain(cur, None)),
        _ => {}
    }
    if out.is_empty() {
        out.push(ClauseCodes::plain(Vec::new(), None));
    }
    if let Some(last) = out.last_mut() {
        last.eof = true;
    }
    out
}

/// The phoneme tables a clause can read: its voice's own table, and the table each
/// `phonSWITCH` names.
pub struct Tables<'a> {
    pub voice: &'a PhonemeData,
    /// The base voice's table; `switched` never holds it.
    pub base: &'a PhonemeData,
    pub base_lang: &'a str,
    pub switched: &'a std::collections::HashMap<String, PhonemeData>,
}

impl<'a> Tables<'a> {
    /// The table a switch to `lang` opens; `None` for a switch back to the voice's
    /// table, which C's `MakePhonemeList` compares by table and not by language
    /// code, or to a language whose table did not load.
    fn opened_by(&self, lang: &str) -> Option<&'a PhonemeData> {
        let table = if lang == self.base_lang {
            Some(self.base)
        } else {
            self.switched.get(lang)
        };
        table.filter(|t| t.active_table_name() != self.voice.active_table_name())
    }
}

/// The phoneme list for one clause: pause, phonemes, the clause pause of
/// `post_pause` ms and a closing pause, as `MakePhonemeList` leaves it.
pub fn build_list(
    codes: &[PhonemeCode],
    tables: &Tables<'_>,
    post_pause: i32,
    start_sentence: bool,
    stress_flags: u32,
) -> Clause {
    let phdata = tables.voice;
    let mut builder = ListBuilder::new(codes, tables, start_sentence);
    for (idx, c) in codes.iter().enumerate() {
        builder.add_code(idx, c);
    }
    let ListBuilder {
        mut list,
        pending,
        gaps,
        bare,
        ..
    } = builder;
    finish_list(&mut list, phdata, post_pause);
    attach_trailing_embedded(&mut list, pending);
    for (i, length) in gaps {
        if let Some(p) = list.get_mut(i) {
            p.length = length;
        }
    }
    let last_word_stress = set_word_stress(&mut list);
    for &i in &bare {
        if let Some(p) = list.get_mut(i) {
            p.wordstress = 0;
        }
    }
    diminish_unstressed(&mut list, stress_flags, last_word_stress);
    Clause {
        list,
        clause_char: None,
    }
}

struct ListBuilder<'a> {
    codes: &'a [PhonemeCode],
    phdata: &'a PhonemeData,
    tables: &'a Tables<'a>,
    table: &'a PhonemeData,
    list: Vec<Ph>,
    stress: Option<u8>,
    newword: u8,
    pending: Vec<EmbeddedCmd>,
    promoted: Option<u8>,
    prev_vowel: Option<usize>,
    next_tone: Option<PhonemeTab>,
    inserted: Option<i32>,
    gaps: Vec<(usize, i32)>,
    insert: Insert,
    bare: Vec<usize>,
    word_source: Option<SourceIx>,
    carried: u8,
    split_word: bool,
    held: u8,
    onset: Option<usize>,
}

impl<'a> ListBuilder<'a> {
    fn new(codes: &'a [PhonemeCode], tables: &'a Tables<'a>, start_sentence: bool) -> Self {
        let phdata = tables.voice;
        ListBuilder {
            codes,
            phdata,
            tables,
            table: phdata,
            list: vec![Ph::new(tab(phdata, PHON_PAUSE_SHORT), 0, 0)],
            stress: None,
            newword: PHLIST_START_OF_WORD
                | PHLIST_START_OF_CLAUSE
                | if start_sentence {
                    PHLIST_START_OF_SENTENCE
                } else {
                    0
                },
            pending: Vec::new(),
            promoted: None,
            prev_vowel: None,
            next_tone: None,
            inserted: None,
            gaps: Vec::new(),
            insert: Insert::None,
            bare: Vec::new(),
            word_source: None,
            carried: 0,
            split_word: false,
            held: 0,
            onset: None,
        }
    }

    fn add_code(&mut self, idx: usize, c: &PhonemeCode) {
        self.word_source = c.source.or(self.word_source);
        if self.newword == 0 && self.follows_pause_word(idx, c) {
            self.start_word();
        }
        if let Some(marker) = &c.marker {
            self.apply_marker(idx, marker);
            return;
        }
        if c.code == PHON_END_WORD || (c.is_boundary && c.code == 0) {
            if !c.ends_word_before_sourceless(self.codes.get(idx + 1..).unwrap_or_default()) {
                self.start_word();
            }
            return;
        }
        let table = if c.voice_table {
            self.phdata
        } else {
            self.table
        };
        let Some(t) = table.get(c.code) else { return };
        if !self.apply_control_phoneme(c, t) {
            self.push_phoneme(idx, c, t);
        }
    }

    /// Whether `c` opens a word directly behind a typed pause. C's `MakePhonemeList` starts a word at
    /// every `sourceix`, also where the codes hold no word end. A syllabic or length mark opens no
    /// word: C keeps it as a flag on the entry before it.
    fn follows_pause_word(&self, idx: usize, c: &PhonemeCode) -> bool {
        let pause = |p: &Ph| p.ph.typ == PH_PAUSE && p.switch_name.is_none();
        let mut before = self.list.iter().rev();
        let word = before.find(|p| p.source.is_some() || p.newword != 0 || !pause(p));
        let flag = |k: &PhonemeCode| matches!(k.code, PHON_LENGTHEN | PHON_SYLLABIC);
        let opens = match c.marker {
            None => !flag(c),
            Some(CodeMarker::LangSwitch(_)) => true,
            Some(_) => false,
        };
        let mut rest = self.codes.iter().skip(idx);
        let sound = rest.find(|k| k.marker.is_none() && !flag(k));
        let typed = word.is_some_and(|p| pause(p) && p.source.is_some());
        opens && typed && sound.is_some_and(PhonemeCode::has_source)
    }

    fn apply_marker(&mut self, idx: usize, marker: &CodeMarker) {
        match marker {
            CodeMarker::Deleted => self.delete_phoneme(),
            CodeMarker::InsertedBefore => self.insert = Insert::Marked,
            CodeMarker::Embedded(cmd) => self.pending.push(*cmd),
            CodeMarker::PromotedTonic(original) => self.promoted = Some(*original),
            CodeMarker::InsertedPause(units) => self.inserted = Some(*units),
            CodeMarker::Appended => self.inserted = Some(0),
            CodeMarker::LangSwitch(lang) => self.switch_language(idx, lang),
            CodeMarker::SyllabicAfterVowel { held, onset } => self.lower_vowel(*held, *onset),
            CodeMarker::Syllabic => self.syllabify_last(),
            CodeMarker::StressedSyllabic(level) => {
                self.syllabify_last();
                if let Some(last) = self.list.last_mut() {
                    last.stresslevel = *level;
                }
            }
            CodeMarker::ClauseStart => self.start_word(),
            _ => {}
        }
    }

    fn delete_phoneme(&mut self) {
        if self.newword & PHLIST_START_OF_WORD == 0 {
            if let Some(last) = self.list.last_mut() {
                last.deleted_next = true;
            }
            return;
        }
        // C drops the word start with the phoneme that carries it; the sentence and
        // clause starts wait for the next word that has one.
        self.carried |= self.newword & (PHLIST_START_OF_SENTENCE | PHLIST_START_OF_CLAUSE);
        self.newword = 0;
        self.word_source = None;
        self.split_word = true;
    }

    fn switch_language(&mut self, idx: usize, lang: &str) {
        let opened = self.tables.opened_by(lang);
        let opening = opened.is_some();
        let own_word = self
            .codes
            .get(idx)
            .is_some_and(|c| c.own_word && !c.source.is_some_and(|s| s.ix == 0 && s.len == 0));
        self.table = opened.unwrap_or(self.phdata);
        if opening {
            let mut rest = self.codes.iter().skip(idx + 1);
            let next = rest.find(|k| k.marker.is_none()).and_then(|k| k.source);
            self.word_source = self.word_source.or(next);
            self.hold_sourceless_word();
        }
        let mut switch = Ph::new(
            tab(self.phdata, PHON_SWITCH),
            0,
            if opening || own_word { self.newword } else { 0 },
        );
        switch.switch_name = Some(self.table.active_table_name().unwrap_or(lang).to_string());
        if opening {
            switch.source = self.word_source.take();
        }
        self.list.push(switch);
        if opening || own_word {
            self.newword = 0;
        }
    }

    /// C starts a word only where `sourceix` is not 0. A word with `ix` and `len` both 0 has none,
    /// so the sentence and clause starts wait for the next word that has one.
    fn hold_sourceless_word(&mut self) {
        if self.word_source.is_some_and(|s| s.ix == 0 && s.len == 0) {
            self.carried |= self.newword & (PHLIST_START_OF_SENTENCE | PHLIST_START_OF_CLAUSE);
            self.newword = 0;
            self.word_source = None;
        }
    }

    fn start_word(&mut self) {
        self.newword |= PHLIST_START_OF_WORD | std::mem::take(&mut self.carried);
        self.prev_vowel = None;
        self.next_tone = None;
        self.stress = None;
        self.held = 0;
    }

    fn apply_control_phoneme(&mut self, c: &PhonemeCode, t: &PhonemeTab) -> bool {
        let is_tone = |t: &PhonemeTab| t.typ == PH_STRESS;
        let voice_default = || self.phdata.get(PHON_DEFAULTTONE).is_some_and(is_tone);
        if c.code == PHON_DEFAULTTONE && !is_tone(t) && voice_default() {
            return true; // the voice's default tone written into a switched table
        }
        if t.typ == PH_STRESS {
            self.apply_stress_phoneme(c, t);
            return true;
        }
        match c.code {
            PHON_LENGTHEN => self.lengthen_last(),
            PHON_SYLLABIC => self.syllabify_last(),
            _ => return false,
        }
        true
    }

    fn apply_stress_phoneme(&mut self, c: &PhonemeCode, t: &PhonemeTab) {
        if t.program != 0 {
            // The translator writes the default tone for toneless syllables;
            // C leaves those to CalcPitches_Tone.
            let tone = (c.code != PHON_DEFAULTTONE).then(|| t.clone());
            match self.prev_vowel.and_then(|i| self.list.get_mut(i)) {
                Some(p) => p.tone = tone,
                None => self.next_tone = tone,
            }
            return;
        }
        self.stress = match self.promoted.take() {
            Some(0) => None,
            Some(code) => self.table.get(code).map(|o| o.std_length),
            None => Some(t.std_length),
        };
    }

    fn lengthen_last(&mut self) {
        if let Some(last) = self.list.last_mut() {
            last.synthflags |= SFLAG_LENGTHEN;
        }
    }

    fn syllabify_last(&mut self) {
        if let Some(last) = self.list.last_mut() {
            last.synthflags |= SFLAG_SYLLABLE;
            last.stresslevel = self.stress.unwrap_or(1);
            last.held_stress = 0;
            self.prev_vowel = Some(self.list.len() - 1);
        }
    }

    fn lower_vowel(&mut self, before: Option<u8>, has_onset: bool) {
        if let Some(last) = self.list.last() {
            self.held = before.unwrap_or(last.stresslevel);
            let onset = self.onset.filter(|_| has_onset && before.is_some());
            if let Some(consonant) = onset.and_then(|i| self.list.get_mut(i)) {
                consonant.held_stress = self.held;
            }
            self.syllabify_last();
        }
    }

    fn hold_stress(&mut self, p: &mut Ph, before: Insert) {
        if p.inserted || before == Insert::Neighbour {
            return;
        }
        if p.typ != PH_VOWEL {
            p.held_stress = self.held;
            return;
        }
        self.held = p.stresslevel;
        let consonant = self.list.len().checked_sub(1);
        self.onset = consonant.filter(|&i| self.prev_vowel.is_some_and(|v| v != i));
        if let Some(prev) = self.onset.and_then(|i| self.list.get_mut(i)) {
            prev.held_stress = p.stresslevel;
        }
    }

    fn push_phoneme(&mut self, idx: usize, c: &PhonemeCode, t: &PhonemeTab) {
        let before = std::mem::replace(&mut self.insert, Insert::None);
        let (codes, table, voice) = (self.codes, self.table, self.phdata);
        let s = entry_stress(before, t.typ, &mut self.stress, || {
            follows_vowel(codes.get(idx + 1..).unwrap_or_default(), table, voice)
        });
        let leading_pause = matches!(c.code, PHON_PAUSE | PHON_PAUSE_NOLINK)
            && self.newword & PHLIST_START_OF_CLAUSE != 0
            && self.word_source.is_none();
        // Neither the list's leading pause nor a `MakePhonemeList` gap pause opens a word.
        let off_word = leading_pause || self.inserted.is_some();
        if !off_word {
            self.hold_sourceless_word();
        }
        let mut p = Ph::new(t.clone(), s, if off_word { 0 } else { self.newword });
        if !off_word {
            p.source = self.word_source.take();
            p.split_word = std::mem::take(&mut self.split_word);
            self.newword = 0;
        }
        if before == Insert::Neighbour {
            self.bare.push(self.list.len());
        }
        self.take_inserted_pause(&mut p, t.typ);
        self.hold_stress(&mut p, before);
        self.track_insert_state(&mut p, before, t.typ);
        if !self.pending.is_empty() {
            p.synthflags |= SFLAG_EMBEDDED;
            p.embedded = std::mem::take(&mut self.pending);
        }
        self.list.push(p);
    }

    fn take_inserted_pause(&mut self, p: &mut Ph, typ: u8) {
        if let Some(units) = self.inserted.take() {
            p.inserted = true;
            if units > 0 && typ == PH_PAUSE {
                self.gaps.push((self.list.len(), units.saturating_mul(14)));
            }
        }
    }

    fn track_insert_state(&mut self, p: &mut Ph, before: Insert, typ: u8) {
        if before == Insert::Neighbour {
            self.insert = Insert::None;
        } else if typ == PH_VOWEL {
            p.synthflags |= SFLAG_SYLLABLE;
            p.tone = self.next_tone.take();
            self.prev_vowel = Some(self.list.len());
        }
        if before == Insert::Marked {
            self.insert = Insert::Neighbour;
        }
    }
}

/// Where the phoneme being added stands to a phoneme a program inserted
/// before another: the inserted one, or that neighbour added again.
#[derive(Clone, Copy, PartialEq)]
enum Insert {
    None,
    Marked,
    Neighbour,
}

/// The inserted phoneme takes the neighbour's pending stress, and is
/// unstressed when it is a vowel before a consonant; the neighbour is added
/// again with no stress.
fn entry_stress(
    insert: Insert,
    typ: u8,
    pending: &mut Option<u8>,
    next_is_vowel: impl Fn() -> bool,
) -> u8 {
    match insert {
        Insert::None if typ == PH_VOWEL => pending.take().unwrap_or(1),
        Insert::Marked if next_is_vowel() => {
            let s = pending.take().unwrap_or(1);
            if typ == PH_VOWEL {
                s
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn follows_vowel(rest: &[PhonemeCode], table: &PhonemeData, voice: &PhonemeData) -> bool {
    rest.iter()
        .filter(|c| c.marker.is_none() && !c.is_boundary)
        .find_map(|c| {
            let from = if c.voice_table { voice } else { table };
            from.get(c.code).filter(|t| t.typ != PH_STRESS)
        })
        .is_some_and(|t| t.typ == PH_VOWEL)
}

fn finish_list(list: &mut Vec<Ph>, phdata: &PhonemeData, post_pause: i32) {
    for p in list.iter_mut().skip(1) {
        p.length = p.ph.std_length as i32 * 2;
        let t = p.typ;
        if t == PH_VOWEL
            || t == PH_LIQUID
            || t == PH_NASAL
            || t == PH_VSTOP
            || t == PH_VFRICATIVE
            || p.ph.phflags & PH_PREVOICE != 0
        {
            p.length = 128;
        }
    }
    if let Some(first) = list.first_mut() {
        first.length = first.ph.std_length as i32 * 2;
    }
    let mut end = Ph::new(tab(phdata, PHON_PAUSE), 0, PHLIST_END_OF_CLAUSE);
    end.length = post_pause;
    list.push(end);
    let mut last = Ph::new(tab(phdata, PHON_PAUSE_SHORT), 0, 0);
    last.typ = PH_PAUSE;
    list.push(last);
}

/// `TranslateClause`'s `phoneme_list[n_phoneme_list-2].synthflags = SFLAG_EMBEDDED`: commands
/// after the last word run before the clause pause.
fn attach_trailing_embedded(list: &mut [Ph], pending: Vec<EmbeddedCmd>) {
    let Some(p) = list
        .len()
        .checked_sub(2)
        .filter(|_| !pending.is_empty())
        .and_then(|ix| list.get_mut(ix))
    else {
        return;
    };
    p.synthflags = SFLAG_EMBEDDED;
    p.embedded = pending;
}

fn set_word_stress(list: &mut [Ph]) -> u8 {
    let mut last = 0;
    let mut start = 1;
    while start < list.len() {
        let end = list
            .iter()
            .skip(start + 1)
            .position(|p| p.newword != 0 || p.split_word)
            .map_or(list.len(), |k| start + 1 + k);
        let Some(word) = list.get_mut(start..end) else {
            break;
        };
        let top = word
            .iter()
            .map(|p| p.stresslevel.max(p.held_stress))
            .max()
            .unwrap_or(0);
        word.iter_mut().for_each(|p| p.wordstress = top);
        if start + 2 < list.len() {
            last = top;
        }
        start = end;
    }
    last
}

/// The consecutive-unstressed-vowel pass of `MakePhonemeList`.  Its test for
/// "a stressed word" reads C's `word_stress`, which still holds the clause's
/// last word's stress from the pass that set `wordstress`.
fn diminish_unstressed(list: &mut [Ph], stress_flags: u32, word_stress: u8) {
    const S_NO_DIM: u32 = 0x02;
    let mut unstress_count = 0;
    for i in 1..list.len() {
        let Some(p) = list.get(i).filter(|p| p.typ == PH_VOWEL) else {
            continue;
        };
        if p.stresslevel > 1 {
            unstress_count = 0;
            continue;
        }
        unstress_count += 1;
        if stress_flags & 0x08 != 0 {
            diminish_pair(list, i);
        } else if unstress_count > 1 && unstress_count & 1 == 0 {
            let next_word = !p.deleted_next
                && list
                    .iter()
                    .skip(i + 1)
                    .find(|n| !n.inserted)
                    .is_some_and(|n| n.newword != 0);
            if stress_flags & S_NO_DIM != 0 || (word_stress > 3 && next_word) {
                unstress_count = 1;
            } else if let Some(p) = list.get_mut(i) {
                p.stresslevel = 0;
            }
        }
    }
}

fn diminish_pair(list: &mut [Ph], i: usize) {
    let Some((head, tail)) = list.split_at_mut_checked(i + 1) else {
        return;
    };
    let Some(first) = head.last_mut() else {
        return;
    };
    for next in tail.iter_mut().filter(|n| !n.inserted) {
        if next.typ == PH_PAUSE {
            return;
        }
        if next.typ == PH_VOWEL {
            if next.stresslevel <= 1 {
                if first.wordstress < 4 {
                    first.stresslevel = 0;
                }
                if next.wordstress < 4 {
                    next.stresslevel = 0;
                }
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::readclause::Terminator;

    fn boundary(c: Option<char>) -> PhonemeCode {
        PhonemeCode {
            is_boundary: true,
            clause_char: c,
            ..Default::default()
        }
    }

    fn word(code: u8) -> PhonemeCode {
        PhonemeCode {
            code,
            ..Default::default()
        }
    }

    #[test]
    fn clauses_carry_the_terminator_of_their_punctuation() {
        let codes = [
            word(5),
            boundary(Some('?')),
            word(6),
            boundary(Some('，')),
            word(7),
            boundary(Some('\u{1}')),
        ];
        let got: Vec<Terminator> = split_clauses(&codes).iter().map(|c| c.terminator).collect();
        assert_eq!(
            got,
            [
                Terminator::QUESTION,
                Terminator::from_codepoint(0xFF0C).unwrap(),
                Terminator::PERIOD
            ]
        );
    }

    #[test]
    fn only_the_last_clause_is_eof() {
        let codes = [word(5), boundary(Some('.')), word(6), boundary(Some('!'))];
        let got: Vec<bool> = split_clauses(&codes).iter().map(|c| c.eof).collect();
        assert_eq!(got, [false, true]);
    }

    #[test]
    fn a_trailing_clause_without_punctuation_ends_the_stream() {
        let clauses = split_clauses(&[word(5)]);
        assert_eq!(
            (
                clauses[0].terminator,
                clauses[0].eof,
                clauses[0].voice_after.clone()
            ),
            (Terminator::PERIOD, true, None)
        );
    }
}

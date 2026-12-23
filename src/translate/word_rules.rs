//! The letter-to-sound half of C's `TranslateWord3`: the rules, then the prefix
//! or suffix they found removed and the stem translated again.

use super::{
    accented_letter_phonemes, append_late_suffix, append_raw_phonemes, apply_alt_flags,
    combine_rules_result, confirm_prefix, letters, peel_stacked_suffixes, prefix_with_stem_listed,
    reduce_later_primaries, remove_standard_prefix, remove_standard_suffix, reorder_tone_phonemes,
    verb_after, word_to_phonemes_inner, PeeledPrefix, PosExpect, WordResult, FLAG_IN_TEXTMODE,
};
use crate::dictionary::lookup::{lookup, LookupCtx, LookupResult};
use crate::dictionary::rules::{
    trace_enabled, trace_word, translate_rules_ext, translate_rules_phdata, RulesResult,
};
use crate::dictionary::stress::{
    apply_alt_stress_upgrade, apply_word_final_devoicing, set_word_stress,
};
use crate::dictionary::{N_WORD_BYTES, SUFX_P, SUFX_Q, SUFX_T};
use crate::phoneme::{PHON_STRESS_P, PHON_STRESS_P2, PHON_SWITCH};

/// The word flags [`translate_word_rules`] passes to C's `TranslateRules`.
#[derive(Clone, Copy)]
pub(super) struct RuleFlags {
    /// The caller's word flags.
    pub word: u32,
    /// The flags `TranslateRules` gets as `dict_flags`.
    pub rules: u32,
    /// The flags of the word's own list entry, 0 when it has none.
    pub from_lookup: u32,
}

/// A stem C's `RemoveEnding` left behind.  A stem that is not UTF-8 holds a byte
/// of a letter C's word buffer cut; no list entry can match it, so it goes
/// straight to the rules.
pub(super) fn translate_stem(
    stem: &[u8],
    c: letters::Ctx,
    word_flags: u32,
    expect: PosExpect,
) -> WordResult {
    match std::str::from_utf8(stem) {
        Ok(stem) => word_to_phonemes_inner(
            stem, c.dict, c.phdata, c.stress, c.options, word_flags, expect,
        ),
        Err(_) => {
            let flags = RuleFlags {
                word: word_flags,
                rules: expect.word_flags,
                from_lookup: 0,
            };
            translate_word_rules(stem, c, flags, expect)
        }
    }
}

/// The letter-to-sound half of C's `TranslateWord3`.
pub(super) fn translate_word_rules(
    word: &[u8],
    c: letters::Ctx,
    flags: RuleFlags,
    expect: PosExpect,
) -> WordResult {
    // Only a top-level word prints a trace header: a recursive expansion stays under the same one.
    if trace_enabled() && flags.word == 0 {
        trace_word(&String::from_utf8_lossy(word));
    }
    let (buf, start) = rules_buffer(word, &expect);
    let mut rules = WordRules {
        c,
        // `FLAG_IN_TEXTMODE` shares its bit with `FLAG_FOUND_ATTRIBUTES`, which the rules read.
        flags: RuleFlags {
            word: flags.word & !FLAG_IN_TEXTMODE,
            ..flags
        },
        expect,
        buf,
        start,
    };
    let mut result = rules.first_pass();
    // The rest of `TranslateWord3` reads the buffer as `TranslateRules` left it.
    let left_word = result.buffer.take().map(|left| {
        rules.buf = left;
        left_word_at(&rules.buf, start)
    });
    let left_word = left_word.as_deref().unwrap_or(word);
    let result = rules.confirm_prefix(result, left_word);

    let switches = result.phonemes.first() == Some(&PHON_SWITCH);
    let switched_word = switches.then(|| switched_word(word, left_word)).flatten();
    if switches && result.phonemes.len() > 2 {
        return WordResult {
            switched_word,
            ..by_rules(result.phonemes, 0)
        };
    }
    if let Some(name) = rules.lone_letter_name(left_word, &result) {
        return by_rules(name, flags.from_lookup);
    }
    if !produced_output(&result) {
        return by_rules(Vec::new(), flags.from_lookup);
    }
    WordResult {
        switched_word,
        ..rules.finish(rules.without_ending(left_word, &result))
    }
}

/// A word the rules pronounced, with the flags its stress was placed with.
fn by_rules(phonemes: Vec<u8>, dict_flags: u32) -> WordResult {
    WordResult {
        phonemes,
        dict_flags,
        found_in_list: false,
        prefix: None,
        skip_words: 0,
        late_suffix: Vec::new(),
        switched_word: None,
    }
}

/// The buffer the rules read, and where the word starts in it.  The text around
/// the word is only read by a rule's contexts: the end of the previous word, the
/// letters of this word before the fragment, and the start of the next word.
fn rules_buffer(word: &[u8], expect: &PosExpect) -> (Vec<u8>, usize) {
    let mut buf = Vec::with_capacity(word.len() + 20);
    buf.extend_from_slice(until_nul(&expect.prev_tail));
    buf.push(b' ');
    buf.extend_from_slice(until_nul(&expect.prev_letters));
    let start = buf.len();
    buf.extend_from_slice(word);
    buf.push(b' ');
    let next = until_nul(&expect.next_word);
    if !next.is_empty() {
        buf.extend_from_slice(next);
        buf.push(b' ');
    }
    buf.push(0);
    (buf, start)
}

fn until_nul(bytes: &[u8]) -> &[u8] {
    bytes.split(|&b| b == 0).next().unwrap_or_default()
}

/// The word C's `TranslateRules` left at `start` of its buffer.
fn left_word_at(buf: &[u8], start: usize) -> Vec<u8> {
    buf.get(start..)
        .unwrap_or_default()
        .iter()
        .take_while(|&&b| b != b' ' && b != 0)
        .copied()
        .collect()
}

/// The word C's `TranslateWord2` hands to the language a `phonSWITCH` names: its
/// `word_copy` puts back the first `N_WORD_BYTES` bytes, and the rest stays as
/// `TranslateRules` left it.  `None` when that is the word itself.
fn switched_word(word: &[u8], left: &[u8]) -> Option<Vec<u8>> {
    let kept = word.len().min(N_WORD_BYTES);
    let mut switched = word.get(..kept).unwrap_or_default().to_vec();
    switched.extend_from_slice(left.get(kept..).unwrap_or_default());
    (switched != word).then_some(switched)
}

fn has_phonemes(phonemes: &[u8]) -> bool {
    phonemes.iter().any(|&b| b != 0)
}

fn produced_output(result: &RulesResult) -> bool {
    result.spellword
        || result.end_type != 0
        || has_phonemes(&result.phonemes)
        || has_phonemes(&result.end_phonemes)
}

/// C takes another entry's flags only when the word's own entry has none.
fn own_flags_or(own: u32, other: u32) -> u32 {
    if own == 0 {
        other
    } else {
        own
    }
}

/// A word's phonemes before C's `SetWordStress` sees the whole of it.
struct Unstressed {
    phonemes: Vec<u8>,
    dict_flags: u32,
    /// The stem of a prefixed word already has its stress.
    stress_done: bool,
    /// A stem found in the list hands its `FLAG_FOUND` to the whole word.
    stem_in_list: bool,
    peeled: Option<PeeledPrefix>,
    /// The phonemes of a `SUFX_T` ending, added after the stress is placed.
    late_suffix: Vec<u8>,
}

impl Unstressed {
    fn new(phonemes: Vec<u8>, dict_flags: u32) -> Self {
        Unstressed {
            phonemes,
            dict_flags,
            stress_done: false,
            stem_in_list: false,
            peeled: None,
            late_suffix: Vec::new(),
        }
    }
}

/// One word on its way through the rules.
struct WordRules<'a> {
    c: letters::Ctx<'a>,
    flags: RuleFlags,
    expect: PosExpect,
    buf: Vec<u8>,
    start: usize,
}

impl WordRules<'_> {
    fn translate(&self, buf: &[u8], start: usize, word_flags: u32, verb: bool) -> RulesResult {
        let (mut vowels, mut stressed) = (0i32, 0i32);
        translate_rules_phdata(
            self.c.dict,
            buf,
            start,
            word_flags,
            // The *list* entry's flags let a `$w_alt<n>` condition see a flags-only entry.
            self.flags.rules,
            &self.c.dict.letter_bits,
            self.c.options.dict_condition,
            &mut vowels,
            &mut stressed,
            Some(self.c.phdata),
            verb,
        )
    }

    fn first_pass(&self) -> RulesResult {
        let word_flags = self.flags.word | self.expect.hyphen_flags;
        self.translate(&self.buf, self.start, word_flags, self.expect.verb)
    }

    fn confirm_prefix(&self, result: RulesResult, word: &[u8]) -> RulesResult {
        confirm_prefix(
            result,
            word,
            &self.buf,
            self.start,
            self.flags.word,
            self.flags.rules,
            self.c.dict,
            self.c.options,
            self.c.phdata,
            self.expect.verb,
        )
    }

    /// C's second `TranslateRules` call, with `end_phonemes == NULL`: the whole
    /// word, with its endings ignored.
    fn whole_word(&self) -> Vec<u8> {
        let (mut vowels, mut stressed) = (0i32, 0i32);
        combine_rules_result(&translate_rules_ext(
            self.c.dict,
            &self.buf,
            self.start,
            self.flags.word,
            self.flags.rules,
            &self.c.dict.letter_bits,
            self.c.options.dict_condition,
            &mut vowels,
            &mut stressed,
            Some(self.c.phdata),
            false,
            self.expect.verb,
        ))
    }

    /// The word with no ending removed.  Only a *prefix* match cuts the rules
    /// scan short, so only then is the word translated again.
    fn with_ending(&self, result: &RulesResult) -> Vec<u8> {
        let mut phonemes = if result.end_type & SUFX_P != 0 {
            self.whole_word()
        } else {
            combine_rules_result(result)
        };
        phonemes.push(0);
        phonemes
    }

    /// A lone letter the rules don't cover is spoken as its name, built from the
    /// accent tables when it has none (C's `LookupLetter` fallback).
    fn lone_letter_name(&self, word: &[u8], result: &RulesResult) -> Option<Vec<u8>> {
        if !result.spellword || self.flags.word != 0 || has_phonemes(&result.phonemes) {
            return None;
        }
        let mut chars = std::str::from_utf8(word).ok()?.chars();
        let letter = chars.next().filter(|_| chars.next().is_none())?;
        let c = self.c;
        let mut name = accented_letter_phonemes(letter, c.dict, c.phdata, c.stress, c.options);
        if name.is_empty() {
            return None;
        }
        name.push(0);
        self.set_stress(&mut name, self.flags.from_lookup, -1, 0);
        Some(name)
    }

    fn set_stress(&self, phonemes: &mut Vec<u8>, dict_flags: u32, tonic: i32, control: i32) {
        let flags = Some(dict_flags);
        set_word_stress(
            phonemes,
            self.c.phdata,
            self.c.stress,
            flags,
            tonic,
            control,
        );
    }

    /// The word with the ending the rules matched removed and its stem
    /// translated, or the word in full when that ending cannot be removed.
    fn without_ending(&self, word: &[u8], result: &RulesResult) -> Unstressed {
        let prefix = remove_standard_prefix(word, result.end_type);
        let removed = match prefix {
            Some((stem, stem_flags)) => Some(
                self.listed_with_prefix(word, &stem, stem_flags)
                    .unwrap_or_else(|| self.prefixed(&stem, stem_flags, result)),
            ),
            None if result.end_type & SUFX_P == 0
                && result.end_type != 0
                && result.suffix_start > 1 =>
            {
                self.suffixed(word, result)
            }
            None => None,
        };
        removed.unwrap_or_else(|| Unstressed::new(self.with_ending(result), self.flags.from_lookup))
    }

    fn listed_with_prefix(&self, word: &[u8], stem: &[u8], stem_flags: u32) -> Option<Unstressed> {
        let (phonemes, listed_flags) = prefix_with_stem_listed(
            word,
            stem,
            stem_flags,
            self.flags.rules,
            self.c.dict,
            self.c.options,
            self.c.phdata,
            self.expect,
        )?;
        let dict_flags = own_flags_or(self.flags.from_lookup, listed_flags);
        Some(Unstressed::new(phonemes, dict_flags))
    }

    fn prefixed(&self, stem: &[u8], stem_flags: u32, result: &RulesResult) -> Unstressed {
        let translated = translate_stem(
            stem,
            self.c,
            stem_flags,
            PosExpect {
                verb: verb_after(self.expect.verb, result.end_type),
                defer_stress: true,
                word_flags: self.flags.rules,
                ..self.expect
            },
        );
        let mut prefix = Vec::new();
        append_raw_phonemes(&mut prefix, &result.end_phonemes);
        let mut stem = Vec::new();
        append_raw_phonemes(&mut stem, &translated.phonemes);
        // Prefixes the stem peeled itself join this word's prefix run.
        let inner = translated.prefix;
        let inner_len = inner.map_or(0, |p| p.len).min(stem.len());
        prefix.extend(stem.drain(..inner_len));

        let own_flags = self.flags.from_lookup;
        let late_suffix = translated.late_suffix;
        let stale_stem_flags = !late_suffix.is_empty() && translated.dict_flags != 0;
        let flagged = own_flags != 0 || inner.is_some_and(|p| p.flagged) || stale_stem_flags;
        let dict_flags = own_flags_or(own_flags, translated.dict_flags);

        // C stresses the stem alone unless the prefix or a list entry already fixes the
        // stress.  The stem of an outer prefix leaves all stress to the outermost call.
        let fixed = flagged
            || prefix
                .iter()
                .any(|&b| b == PHON_STRESS_P || b == PHON_STRESS_P2);
        let stress_done = !self.expect.defer_stress && !fixed;
        if stress_done {
            let control = if late_suffix.is_empty() { 0 } else { 2 };
            self.stress_stem(&mut stem, dict_flags, -1, control);
        } else if !self.expect.defer_stress
            && (self.c.stress.prefixes || result.end_type & SUFX_T != 0)
        {
            self.stress_stem(&mut stem, dict_flags, 3, 0);
            reduce_later_primaries(&mut prefix);
        }

        let peeled = Some(PeeledPrefix {
            len: prefix.len(),
            flagged,
        });
        let mut phonemes = prefix;
        phonemes.extend_from_slice(&stem);
        phonemes.push(0);
        Unstressed {
            stress_done,
            peeled,
            late_suffix,
            ..Unstressed::new(phonemes, dict_flags)
        }
    }

    fn stress_stem(&self, stem: &mut Vec<u8>, dict_flags: u32, tonic: i32, control: i32) {
        stem.push(0);
        self.set_stress(stem, dict_flags, tonic, control);
        stem.retain(|&b| b != 0);
    }

    /// `None` when the letters of the ending cannot be removed.
    fn suffixed(&self, word: &[u8], result: &RulesResult) -> Option<Unstressed> {
        let peeled = peel_stacked_suffixes(
            word,
            result,
            self.c.dict,
            &self.c.dict.letter_bits,
            self.c.options,
            self.c.phdata,
            self.expect.verb,
        );
        let expect = PosExpect {
            verb: verb_after(peeled.verb, peeled.end_type),
            ..self.expect
        };
        let (stem, end_flags, stem_flags) =
            remove_standard_suffix(&peeled.word, peeled.end_type, self.c.dict)?;

        // A flags-only entry for the stem still decides the word's stress and its
        // alternate vowels: Italian `somma` reads `s'omma` from `somm $alt2`.
        let listed = self.listed_stem(&stem, end_flags, &expect);
        let own_flags = self.flags.from_lookup;
        let dict_flags = own_flags_or(own_flags, listed.as_ref().map_or(0, |l| l.flags1.0));
        let listed = listed.map(|l| l.phonemes).filter(|ph| !ph.is_empty());
        let stem_in_list = own_flags == 0 && listed.is_some();

        // `SUFX_Q` keeps what the whole word produced: Italian "casa" would lose
        // the intervocalic `A) s (A → z` if its stem were translated alone.
        let no_retranslate = peeled.end_type & SUFX_Q != 0;
        let stem_phonemes = match listed {
            None if !no_retranslate => self.stem_by_rules(&stem, stem_flags, expect),
            listed => listed,
        };

        let mut late_suffix = Vec::new();
        let phonemes = if let Some(mut stem) = stem_phonemes {
            let ending = if result.end_type & SUFX_T != 0 {
                &mut late_suffix
            } else {
                &mut stem
            };
            append_raw_phonemes(ending, &peeled.end_phonemes);
            stem.push(0);
            stem
        } else if let Some(mut stem) = peeled
            .stem_phonemes
            .filter(|ph| no_retranslate && has_phonemes(ph))
        {
            // `SUFX_Q` inside a stacked suffix: the chain already translated the stem, and
            // the whole word lacks the inner ending (Dutch `vorige` = `vorig` + `-e`).
            append_raw_phonemes(&mut stem, &peeled.end_phonemes);
            stem.push(0);
            stem
        } else {
            self.with_ending(result)
        };
        Some(Unstressed {
            stem_in_list,
            late_suffix,
            ..Unstressed::new(phonemes, dict_flags)
        })
    }

    fn listed_stem(&self, stem: &[u8], end_flags: u32, expect: &PosExpect) -> Option<LookupResult> {
        let ctx = LookupCtx {
            // `true` would let a stem use an `$atend` entry away from the clause end.
            lookup_symbol: false,
            end_flags,
            expect_verb: expect.verb,
            expect_noun: expect.noun,
            expect_past: expect.past,
            dict_condition: self.c.options.dict_condition,
            ..Default::default()
        };
        lookup(self.c.dict, std::str::from_utf8(stem).ok()?, &ctx)
    }

    fn stem_by_rules(&self, stem: &[u8], stem_flags: u32, expect: PosExpect) -> Option<Vec<u8>> {
        let mut buf = Vec::with_capacity(stem.len() + 3);
        buf.push(b' ');
        buf.extend_from_slice(stem);
        buf.extend_from_slice(&[b' ', 0]);
        let result = self.translate(&buf, 1, stem_flags, expect.verb);
        // The rules stop at a standard prefix of the stem (German `be-`, `ge-`).
        let translated = if result.end_type & SUFX_P != 0 {
            translate_stem(stem, self.c, stem_flags, expect).phonemes
        } else {
            combine_rules_result(&result)
        };
        has_phonemes(&translated).then(|| {
            let mut phonemes = Vec::new();
            append_raw_phonemes(&mut phonemes, &translated);
            phonemes
        })
    }

    /// Place the stress and apply the changes that depend on it.
    fn finish(&self, word: Unstressed) -> WordResult {
        let mut phonemes = word.phonemes;
        if self.expect.defer_stress {
            return WordResult {
                prefix: word.peeled,
                late_suffix: word.late_suffix,
                ..by_rules(phonemes, word.dict_flags)
            };
        }
        let (phdata, stress) = (self.c.phdata, self.c.stress);
        if !word.stress_done {
            let suffix_follows = !word.late_suffix.is_empty() && word.peeled.is_none();
            let control = if suffix_follows { 2 } else { 0 };
            self.set_stress(&mut phonemes, word.dict_flags, -1, control);
        }
        append_late_suffix(&mut phonemes, &word.late_suffix);
        // Turkish e→E and o→O under primary stress.
        if stress.alt_stress_upgrade {
            apply_alt_stress_upgrade(&mut phonemes, phdata);
        }
        if stress.alt_attributes && !self.expect.defer_alt {
            apply_alt_flags(&mut phonemes, phdata, word.dict_flags);
        }
        // German Auslautverhärtung.
        if stress.word_final_devoicing && !self.expect.hyphen_after {
            apply_word_final_devoicing(&mut phonemes, phdata);
        }
        // A tone belongs to its syllable's vowel, not after the syllable where it is written.
        reorder_tone_phonemes(&mut phonemes, phdata, self.expect.keep_orphan_tones);
        WordResult {
            found_in_list: word.stem_in_list,
            ..by_rules(phonemes, word.dict_flags)
        }
    }
}

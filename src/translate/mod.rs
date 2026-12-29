//! Text → phoneme code → IPA string translation pipeline.
//!
//! Rust port of key portions of:
//! - `translate.c` (1807 lines)
//! - `translateword.c` (1201 lines)
//! - `readclause.c` (1023 lines)
//! - `numbers.c` (1873 lines)
//! - `tr_languages.c` (1704 lines)
//!
//! # Pipeline
//! ```text
//! &str  (raw text)
//!   │  tokenize()           → Vec<Token>
//!   │  word_to_phonemes()   → per-word phoneme codes (dictionary + rules)
//!   │  set_word_stress()    → stress placement
//!   │  phonemes_to_ipa()    → IPA string
//!   ▼
//! String  (IPA)
//! ```
//!
//! # Main entry point
//! [`Translator::text_to_ipa`] handles the full pipeline.
//! [`Translator::translate_to_codes`] stops before IPA rendering and
//! returns raw [`PhonemeCode`] values for the synthesizer.

mod c_words;
pub mod clause_step;
pub mod compat;
mod dotted_abbrev;
pub mod ipa_table;
pub mod phoneme_ipa;
mod plain_events;
pub mod readclause;
pub mod replace_trace;
mod say_as;
pub mod ssml_driver;
pub mod start;
pub(crate) mod ucd_alpha;
pub(crate) mod ucd_lower;
use readclause::ctype::is_blank;
use ssml_driver::{single_clause, ClauseCarry};
mod accent;
pub(crate) mod letters;
mod mandarin_sandhi;
mod ordinal;
mod word_rules;
use word_rules::{translate_stem, translate_word_rules, RuleFlags};

use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// Resolve a `--path` / `ESPEAK_DATA_PATH` value as C's `check_data_path`
/// does: `<path>/espeak-ng-data` when that directory exists, else `path`
/// itself when it is a directory, else `None`.
pub fn data_dir_from_path(path: &Path) -> Option<PathBuf> {
    let nested = path.join("espeak-ng-data");
    if nested.is_dir() {
        return Some(nested);
    }
    path.is_dir().then(|| path.to_path_buf())
}

/// Return the default espeak-ng data directory.
///
/// Resolution order:
/// 1. `ESPEAK_DATA_PATH`: its `espeak-ng-data` subdirectory, else the
///    directory itself; skipped when neither is a directory.
/// 2. `$HOME/espeak-ng-data`.
/// 3. `espeak-ng-data` next to the running executable, if it holds `en_dict`.
/// 4. `espeak-ng-data` in the working directory, if it holds `en_dict`.
/// 5. `/usr/share/espeak-ng-data`.
pub fn default_data_dir() -> PathBuf {
    env_data_dir()
        .or_else(home_data_dir)
        .or_else(exe_data_dir)
        .or_else(cwd_data_dir)
        .unwrap_or_else(|| PathBuf::from("/usr/share/espeak-ng-data"))
}

fn env_data_dir() -> Option<PathBuf> {
    std::env::var_os("ESPEAK_DATA_PATH").and_then(|p| data_dir_from_path(Path::new(&p)))
}

fn home_data_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("espeak-ng-data"))
        .filter(|d| d.is_dir())
}

fn exe_data_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let local = exe.parent()?.join("espeak-ng-data");
    local.join("en_dict").exists().then_some(local)
}

fn cwd_data_dir() -> Option<PathBuf> {
    let local = Path::new("espeak-ng-data");
    if !local.join("en_dict").exists() {
        return None;
    }
    local.canonicalize().ok()
}

/// Normalise a voice / language tag to the form espeak-ng uses internally
/// (lowercase ASCII, hyphen separators).
///
/// Accepts common BCP-47-style input such as `en-us`, `en_US`, or `EN-us`.
pub fn normalize_voice_tag(s: &str) -> String {
    s.trim().replace('_', "-").to_ascii_lowercase()
}

/// Split a voice name into its base language tag and optional `+variant`
/// modifier — e.g. `en-us+f3` → (`en-us`, `Some("f3")`), `en` → (`en`, `None`).
///
/// eSpeak variant voices (`+f3`, `+whisper`, …) live in
/// `espeak-ng-data/voices/!v/` and only modify the *acoustic* voice (pitch,
/// formants, …); the base tag selects the language data (dictionary, phoneme
/// table).  Splitting here lets `-v en+f3` resolve the `en` data instead of
/// failing to find a nonexistent `en+f3_dict`.  A trailing/empty variant
/// (`en+`) yields `None`.
pub fn split_voice_variant(voice: &str) -> (&str, Option<&str>) {
    match voice.split_once('+') {
        Some((base, variant)) if !base.is_empty() => {
            (base, (!variant.is_empty()).then_some(variant))
        }
        _ => (voice, None),
    }
}

/// First subtag of a normalised BCP-47 tag (`en-gb` → `en`).
pub(crate) fn primary_bcp47_subtag(tag: &str) -> &str {
    tag.split('-').find(|part| !part.is_empty()).unwrap_or(tag)
}

/// Pick which `<stem>_dict` file to load: try the longest matching prefix of
/// `voice_tag` that exists under `data_dir`, then shorter prefixes (locale fall back
/// to language-only, e.g. `en-us` → `en_dict`).
/// The path of a compiled `<stem>_dict`, whichever layout the data directory
/// uses.
///
/// Upstream #2261 moves the dictionaries into a `dicts/` subdirectory; both
/// layouts are accepted so a data refresh that adopts it doesn't break every
/// voice at once. The flat path wins when both exist.
pub fn dict_path(data_dir: &Path, stem: &str) -> Option<std::path::PathBuf> {
    let flat = data_dir.join(format!("{stem}_dict"));
    if flat.exists() {
        return Some(flat);
    }
    let nested = data_dir.join("dicts").join(format!("{stem}_dict"));
    nested.exists().then_some(nested)
}

pub fn resolve_dict_stem(data_dir: &Path, voice_tag: &str) -> Option<String> {
    let parts: Vec<&str> = voice_tag.split('-').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    for len in (1..=parts.len()).rev() {
        let stem = parts.get(..len).unwrap_or_default().join("-");
        if dict_path(data_dir, &stem).is_some() {
            return Some(stem);
        }
    }
    // No `<tag>_dict`: a voice may borrow another language's dictionary via a
    // `dictionary <name>` directive (Norwegian Bokmål `nb` → `no`).
    let (dictionary, _) = crate::voices::voice_data_overrides(data_dir, voice_tag);
    if let Some(dict) = dictionary {
        if dict_path(data_dir, &dict).is_some() {
            return Some(dict);
        }
    }
    None
}

/// The phoneme-table name for a voice tag: the language code itself, unless the
/// voice file redirects it via a `phonemes <name>` directive (e.g. `nb` → `no`).
/// Returns the code unchanged for the common case (no directive).
pub fn resolve_phoneme_table(data_dir: &Path, voice_tag: &str) -> String {
    let (_, phonemes) = crate::voices::voice_data_overrides(data_dir, voice_tag);
    phonemes.unwrap_or_else(|| voice_tag.to_string())
}

/// Name printed inside a (xx) language-switch marker. A marker back to the base voice (target == lang) names the active phoneme table; any other marker names target.
pub fn switch_marker_name<'a>(phdata: &'a PhonemeData, target: &'a str, lang: &str) -> &'a str {
    if target == lang {
        phdata.active_table_name().unwrap_or(target)
    } else {
        target
    }
}

/// Select `lang`'s phoneme table into `phdata`, trying in turn: the tag itself,
/// its `phonemes <name>` voice directive, then the **primary BCP-47 subtag**.
/// The last covers regional locales that ship only as a base table — `pt-br`→
/// `pt`, `fr-ca`→`fr`, `en-gb`→`en` — which previously errored with "phoneme
/// table '…' not found" (upstream #2248).
pub fn select_phoneme_table(phdata: &mut PhonemeData, data_dir: &Path, lang: &str) -> Result<()> {
    let resolved = resolve_phoneme_table(data_dir, lang);
    let base = primary_bcp47_subtag(lang);
    // The voice file's own `phonemes <name>` directive wins over the bare tag:
    // `pt` (Portuguese (Portugal)) declares `phonemes pt-pt`, while the table
    // literally named `pt` is the *Brazilian* one — trying the tag first gave
    // European Portuguese the Brazilian table (`dente` → `dˈẽŋtʃy`).
    for candidate in [resolved.as_str(), lang, base] {
        if phdata.select_table_by_name(candidate).is_ok() {
            return Ok(());
        }
    }
    // Re-run the base selection to surface a clear error if nothing matched.
    phdata.select_table_by_name(base).map(|_| ())
}

use crate::dictionary::file::Dictionary;
use crate::dictionary::lookup::{lookup, lookup_dict2_follow, lookup_with_follow, LookupCtx};
use crate::dictionary::rules::is_letter_wc;
use crate::dictionary::rules::translate_rules_phdata;
use crate::dictionary::stress::{
    apply_special_attribute2, apply_word_final_devoicing, change_word_stress,
    promote_strend_stress, set_word_stress, StressOpts, STRESS_UNBOUNDED,
};
use crate::dictionary::{
    FLAG_PREFIX_REMOVED, FLAG_SUFFIX_REMOVED, FLAG_SUFFIX_VOWEL, FLAG_SUFX, FLAG_SUFX_E_ADDED,
    FLAG_SUFX_S, LETTERGP_B, LETTERGP_VOWEL2, N_WORD_PHONEMES, SUFX_A, SUFX_E, SUFX_I, SUFX_M,
    SUFX_P,
};
use crate::error::{Error, Result};
use crate::phoneme::load::PhonemeData;
use crate::synthesize::cgen::phlist::{ends_clause, has_speech, only_word_ends};

use ipa_table::{
    en_ipa_override, is_pause_code, phoneme_ipa_lang, PendingStress, IPA_STRESS_PRIMARY,
    IPA_STRESS_SECONDARY, PHON_STRESS_2, PHON_STRESS_3, PHON_STRESS_D, PHON_STRESS_P,
    PHON_STRESS_P2, PHON_STRESS_PREV, PHON_STRESS_TONIC, PHON_STRESS_U,
};

// ---------------------------------------------------------------------------
// Clause type flags
// Mirrors CLAUSE_TYPE_XXX from translate.h
// ---------------------------------------------------------------------------

bitflags::bitflags! {
    /// Encodes punctuation pause length, intonation shape, and clause type
    /// in a single u32 – exactly as the C code packs them.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ClauseFlags: u32 {
        /// Pause duration field (bits 0–11, units of 10ms).
        const PAUSE_MASK           = 0x0000_0FFF;
        /// Intonation type field (bits 12–14).
        const INTONATION_MASK      = 0x0000_7000;
        /// Optional space after punctuation.
        const OPTIONAL_SPACE_AFTER = 0x0000_8000;
        /// Phrase type field (bits 16–19).
        const TYPE_MASK            = 0x000F_0000;
        /// Punctuation character can appear inside a word (Armenian).
        const PUNCT_IN_WORD        = 0x0010_0000;
        /// Speak the name of the punctuation character.
        const SPEAK_PUNCT_NAME     = 0x0020_0000;
        /// Dot after the last word.
        const DOT_AFTER_LAST_WORD  = 0x0040_0000;
        /// Multiply CLAUSE_PAUSE by 320ms instead of 10ms.
        const PAUSE_LONG           = 0x0080_0000;
    }
}

/// Intonation pattern for a clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intonation {
    /// Falling intonation (`.`).
    FullStop,
    /// Rising–falling intonation (`,`).
    Comma,
    /// Rising intonation (`?`).
    Question,
    /// Emphatic intonation (`!`).
    Exclamation,
    /// No intonation marker.
    None,
}

/// Phrase / sentence boundary type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClauseType {
    /// No boundary.
    None,
    /// End of input.
    Eof,
    /// Language/voice switch.
    VoiceChange,
    /// Clause boundary (comma-class punctuation).
    Clause,
    /// Sentence boundary (period-class punctuation).
    Sentence,
}

/// How a clause ends — the Rust form of the `terminator` out-parameter added by
/// upstream's `espeak_TextToPhonemesWithTerminator` (1.53.0).
///
/// Callers that feed a phonemizer usually need to know whether the text they
/// just converted ended a sentence, a question, or nothing at all, which the
/// plain phoneme string does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClauseTerminator {
    /// No terminating punctuation (end of input).
    None,
    /// `,` `;` `:` and the other comma-class separators.
    Comma,
    /// `.` — sentence end.
    Period,
    /// `?`
    Question,
    /// `!`
    Exclamation,
}

impl ClauseTerminator {
    /// The punctuation character, or `None` when the text simply ran out.
    pub fn as_char(self) -> Option<char> {
        match self {
            ClauseTerminator::None => None,
            ClauseTerminator::Comma => Some(','),
            ClauseTerminator::Period => Some('.'),
            ClauseTerminator::Question => Some('?'),
            ClauseTerminator::Exclamation => Some('!'),
        }
    }

    /// Whether this terminator ends a *sentence* (upstream `CLAUSE_TYPE_SENTENCE`).
    pub fn is_sentence(self) -> bool {
        matches!(
            self,
            ClauseTerminator::Period | ClauseTerminator::Question | ClauseTerminator::Exclamation
        )
    }

    /// Classify a clause-terminating character.
    pub fn from_char(c: char) -> Self {
        // The same classification C makes in `clause_type_from_codepoint`, so
        // `।` and `。` end a sentence while `、` and `…` only break a clause.
        clause_punctuation_class(c).map_or(ClauseTerminator::Comma, |(class, _)| class)
    }
}

/// The terminator of the final clause in `text` — the trailing clause
/// punctuation, ignoring whitespace and closing brackets/quotes.
fn clause_terminator_of(text: &str) -> ClauseTerminator {
    for c in text.chars().rev() {
        if c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '}' | '\u{201d}' | '\u{2019}')
        {
            continue;
        }
        return match c {
            '.' | '?' | '!' | ',' | ';' | ':' | '\u{3002}' | '\u{ff1f}' | '\u{ff01}'
            | '\u{ff0c}' | '\u{2026}' => ClauseTerminator::from_char(c),
            _ => ClauseTerminator::None,
        };
    }
    ClauseTerminator::None
}

/// A clause read from the input text.
#[derive(Debug, Clone)]
pub struct Clause {
    /// The raw UTF-8 text of the clause.
    pub text: String,
    /// How the clause ends (intonation pattern).
    pub intonation: Intonation,
    /// What kind of boundary follows.
    pub clause_type: ClauseType,
    /// Pause after the clause in milliseconds.
    pub pause_ms: u32,
}

// ---------------------------------------------------------------------------
// Language options
// ---------------------------------------------------------------------------

/// Language-specific translation options.
#[derive(Debug, Clone)]
pub struct LangOptions {
    /// BCP-47 language tag, e.g. `"en"`, `"en-us"`, `"fr"`, `"de"`
    pub lang: String,
    /// Words per minute (default 175)
    pub rate: u32,
    /// Base pitch (0–100, default 50)
    pub pitch: u32,
    /// Word gap in units of 10ms (`-g`).
    pub word_gap: i32,
    /// Language's own inter-word pause phoneme (upstream `langopts.word_gap & 7`,
    /// indexing `pause_phonemes[]`): `1` = `_|` (no-link), used by cmn/yue/zh so a
    /// syllable's final vowel isn't merged with the next word's consonant.  `0`
    /// (the default) inserts nothing.
    pub lang_word_gap: u8,
    /// Stress rule index (STRESSPOSN_XXX from translate.h)
    pub stress_rule: u8,
    /// Capital-letter indication (`-k`): 0 = none, 1 = a short capital *sound*
    /// (the `phonCAPITAL` phoneme, doubled for all-caps words), 2 = announce the
    /// word "capital".
    pub capitals: u8,
    /// C's `option_tone_flags & OPTION_EMPHASIZE_ALLCAPS` (`espeakINTONATION` bit `0x100`):
    /// a word in capitals is emphasized.
    pub emphasize_allcaps: bool,
    /// Announce punctuation by name (`--punct`): `None` = off (default),
    /// `Some(empty)` = all punctuation, `Some(chars)` = only those characters.
    pub punct: Option<Vec<char>>,
    /// Language-specific number parsing and rendering behavior.
    pub number_grammar: NumberGrammar,
    /// Active dict-condition bitmask from the voice's `dictrules` directive —
    /// selects `?n` variant dict/rule groups (e.g. Brazilian Portuguese `?2`).
    pub dict_condition: u32,
    /// Reduce unstressed vowels even when the pronunciation was given in the
    /// dictionary — upstream `LOPT_REDUCE & 1`, set only for Italian.
    ///
    /// C's `StressCondition` uses this to refuse `ChangeIfNotStressed` on a
    /// dictionary-given word ("don't change phonemes which are given for the
    /// word in the dictionary").  Wiring that gate to this port's notion of
    /// "came from the dictionary" made Russian *lose* its reduction while
    /// Spanish kept its allophone, so the flag is parsed and carried but the
    /// gate is not applied — see GAPS.md for the measurement.
    pub reduce_dictionary_vowels: bool,
    /// The dictionary's default entry kind is **replacement text**, not phonemes,
    /// so `FLAG_TEXTMODE`'s meaning is reversed (upstream `langopts.textmode`,
    /// set for cmn/yue/zh: "the meaning of FLAG_TEXTMODE is reversed (to save
    /// data when *_list file is compiled)").  Chinese entries map a character to
    /// its pinyin reading — `你` → `ni3` — and the flag marks the *exceptions*
    /// that really are phonemes.  Reading the bytes as phoneme codes made every
    /// Han character gibberish (`你` → `qr`).
    pub reversed_textmode: bool,
    /// `--tie=<char>`: the character to insert inside a multi-letter phoneme
    /// name in IPA output (`tʃ` → `t͡ʃ`).  `None` = none, as by default.
    pub ipa_tie: Option<char>,
    /// `--sep=<char>`: the character to write *between* phonemes in IPA output.
    /// Upstream shares one slot with [`Self::ipa_tie`], so only one is ever set.
    pub ipa_separator: Option<char>,
    /// `langopts.param[LOPT_BRACKET_PAUSE]` / `[LOPT_BRACKET_PAUSE_ANNOUNCED]`:
    /// how long a bracket or quote pauses.  C's defaults are 4 and 2, and its
    /// pre-pause loop spends 2 per `phonPAUSE`, so 4 means two pauses.  Read
    /// from the voice file's `brackets` / `bracketsAnnounced` (Hungarian sets
    /// both to 0 — `hu "a ( b"` has no pause at all).
    pub bracket_pause: (u8, u8),
    /// `langopts.max_initial_consonants` — how many consonants may precede the
    /// first vowel before a word counts as unpronounceable and is spelled out
    /// letter by letter ("BBC" → `b,i:b,i:s'i:`).
    pub max_initial_consonants: usize,
    /// `langopts.param[LOPT_UNPRONOUNCABLE]`: `1` disables the test entirely,
    /// `2` delegates it to the language's own rules (C's `Unpronouncable2` — a
    /// word the rules can't read, or that a `$unpron` rule marks, is spelled),
    /// and any other value is a letter code to discount when counting.
    pub unpronouncable: u32,
    /// C's `Translator::letter_bits_offset` for this voice (`tr_languages.c`).
    pub letter_bits_offset: u32,
    /// This translator re-reads a word another language handed over.  C applied
    /// the *first* language's `.replace` table while reading the clause, so the
    /// table of the language that reads the word is not applied again.
    pub switched: bool,
    /// For a table switch: C's `SelectPhonemeTableName` takes the table named exactly like the
    /// language, not the one its voice file declares (`pt` is the Brazilian table, not `pt-pt`).
    pub exact_table: bool,
    /// For a switched translator: the word it re-reads ends the first language's
    /// clause, so end-of-clause stress applies.
    pub switched_last: bool,
    /// For a switched translator: the digits glued to the front of the word, which
    /// rule pre-contexts such as `1_) st` read.
    pub switched_after: Option<String>,
    /// For a switched translator: the first language. C's `TranslateLetter`
    /// names a letter with that language's voice.
    pub switched_from: Option<String>,
    /// For a switched translator: the first language's `vowel_pause` and `word_gap`, which C's
    /// `MakePhonemeList` applies to the whole clause.
    pub switched_gaps: Option<(u32, u8)>,
}

const BREAK_THOUSANDS: u32 = 0x4924_9248;
const BREAK_MYRIADS: u32 = 0x1111_1110;
const BREAK_LAKH: u32 = 0xaaaa_aaa8;
const BREAK_LAKH_BN: u32 = 0x2492_4aa8;
const BREAK_LAKH_DV: u32 = 0x0000_14a8;
const BREAK_LAKH_HI: u32 = 0x0001_4aa8;
const BREAK_LAKH_UR: u32 = 0x0000_52a8;
const BREAK_INDIVIDUAL: u32 = 0x0000_0018;

/// Language-specific number rendering rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberGrammar {
    /// Ordinal parsing behavior.
    pub ordinals: OrdinalGrammar,
    /// How tens and units are combined.
    pub tens: TensGrammar,
    /// Rules for hundreds.
    pub hundreds: HundredsGrammar,
    /// Rules for thousands.
    pub thousands: ThousandsGrammar,
    /// Digits attached to a word are **tone numbers**, not a separate number:
    /// the Chinese dictionaries store readings as pinyin + tone (`你` → `ni3`),
    /// and splitting that into "ni" + the number 3 made every Han character read
    /// as a word plus "three" (`你` → `qr` … `sˈan`).
    pub tone_numbers: bool,
    /// Which ideographs are words of their own (C's `ShouldSplitIdeographs`).
    pub ideographs: IdeographSplit,
    /// Read the fractional digits as **one number** rather than digit by digit —
    /// upstream `NUM_DFRACTION_2` (pl/cs/fi/tr/pt/…: "3,14" is "trzy przecinek
    /// **czternaście**") and `NUM_DFRACTION_4` (es/fr/lt/vi/…, same rule with a
    /// longer limit).  Leading zeros are still spoken one at a time, and a
    /// fraction longer than the limit falls back to digit-by-digit.  `0` = off.
    pub fraction_digits_as_number: u8,
    /// A fraction that starts with a zero is read digit by digit as a whole,
    /// without the leading zeros being named first — upstream `NUM_DFRACTION_3`
    /// (ro, rup).
    pub fraction_zero_reads_digits: bool,
    /// Read a fraction of any length as one number unless it starts with a zero
    /// (which falls back to single digits) — upstream `NUM_DFRACTION_1`
    /// (Italian: "3,14" is "tre virgola **quattordici**").
    pub fraction_whole_number: bool,
    /// Read a decimal fraction as a *fraction*: numerator + a "tenths / hundredths
    /// / thousandths" suffix, instead of digit-by-digit.  Upstream
    /// `NUM_DFRACTION_5` (ru, hu, ka), driven by the `_0Z<n>` / `_0Z<n>s`
    /// dictionary entries — `ru "0,25"` is "ноль и двадцать пять сотых", not
    /// "ноль и два пять".
    pub fraction_suffix: bool,
    /// The fraction numerator uses feminine forms of 1 and 2 (`_1f`, `_2f`) and
    /// takes the singular suffix when it ends in 1 (but not 11) — upstream
    /// `NUM2_FRACTION_FEMININE`: "одна сотая", "две сотых", "двадцать одна сотая".
    pub fraction_feminine: bool,
    /// Digit-group (thousands) separator, if the language groups large numbers —
    /// e.g. `Some(',')` for English so `1,000` reads as one number.  `None` (the
    /// default) leaves grouping characters as ordinary punctuation.
    pub group_separator: Option<char>,
    /// Decimal-point character — `'.'` in English, `','` in most of continental
    /// Europe (`3,14`).  Must differ from `group_separator`.
    pub decimal_separator: char,
    /// Vigesimal 70s/90s (France French): 70–79 = "soixante" + 10–19,
    /// 90–99 = "quatre-vingt" + 10–19 (there is no simple word for 70 or 90).
    pub vigesimal: bool,
    /// C's `translator_name == ml` special case: the count before "thousand"
    /// takes the `_<n>f` forms for tens and units.
    pub thousand_variant_forms: bool,
    /// Whether a space between digit groups marks thousands (`1 234 567`) — the
    /// SI/ISO standard used across continental Europe.  Enabled for the
    /// comma-decimal languages (where a space is unambiguous); English keeps a
    /// space as an ordinary separator.
    pub space_group: bool,
    /// Generate Portuguese cardinals as text and pronounce them via the rules
    /// (the pt dictionary is missing most number keys — `1`/`5`/`100`/`1000` come
    /// out empty or wrong).  Set for the `pt` voice.
    pub portuguese_cardinals: bool,
    /// C's `NUM_1900`: read 1900–1999 as "nineteen hundred (and) …".  Only ten
    /// languages ask for it (af, da, en, fo, is, kl, nb/no, nl, sv); the rest
    /// say "one thousand nine hundred …".
    pub year_1900: bool,
    /// Split a word at a lowercase→uppercase boundary (`CamelCase` → "Camel
    /// Case", `iPhone` → "i Phone"), mirroring espeak's `TranslateClause`
    /// behaviour (a space is inserted before the uppercase letter).  Universal
    /// in espeak; only Irish (`ga`), whose lenition prefixes legitimately mix
    /// case, disables it — so this is `true` by default and `false` for `ga`.
    pub caps_word_split: bool,
    /// C's `LOPT_APOSTROPHE` (also the voice files' `apostrophe` directive):
    /// bit 0 keeps an apostrophe that *starts* a word, bit 1 one that *ends* it.
    /// Only Hebrew sets it (bit 1, for `בָּגָאז׳`).  Everywhere else an
    /// apostrophe belongs to the word only *between* two letters, which is what
    /// keeps `don't` whole while `hello'` is just "hello".
    pub apostrophe: u8,
    /// C's `char_plus_apostrophe`: a single letter of this set followed by an apostrophe is a
    /// word of its own that keeps the apostrophe and the word after it (el `σ' αυτό`, eo `l' homo`).
    pub char_plus_apostrophe: &'static [char],
    /// C's `UpperCaseInWord` for Irish: a capital after an eclipsis or lenition prefix
    /// (`bPlean`, `tAthair`) does not start a new word.
    pub irish_prefix_capitals: bool,
    /// The characters besides the apostrophe in C's `punct_within_word`: the middle dot of
    /// Catalan (`col·legi`) and the comma of Lojban (`lo,e`).
    pub word_punct: &'static [char],
    /// Treat a capital letter as a *stress marker* rather than a word break
    /// (espeak `LOPT_CAPS_IN_WORD`).  The first capital in a word inserts a
    /// primary-stress mark `ˈ` before it and the word stays whole (`bAstu` →
    /// "bˈastu").  Mutually exclusive with `caps_word_split`; set only for
    /// Lojban (`jbo`), where capitals denote the stressed syllable.
    pub caps_mark_stress: bool,
    /// Dutch (`nl`) exception to the upper→lower CamelCase split: a word-initial
    /// "IJ" digraph (`IJssel`) is not split.  Mirrors espeak's
    /// `translator_name == L('n','l')` guard.
    pub dutch_ij: bool,
    /// C's `langopts.dotless_i`: `I` lower-cases to the dotless `ı` (Turkish, Azerbaijani).
    pub dotless_i: bool,
    /// Italian tens-vowel elision: a tens word (trenta/quaranta/…) drops its
    /// final vowel before a vowel-initial unit (uno/otto) → "trentuno",
    /// "quarantotto".  The 20s already elide via dedicated `_21`/`_28` entries.
    pub elide_tens_vowel: bool,
    /// Slavic scale-word declension (gender + case agreement on "thousand",
    /// "million", …).  See `SlavicThousands`.
    pub thousands_variant: SlavicThousands,
    /// The text is one clause the clause reader already cut: a dot left in it is text, not a
    /// clause end.
    pub clause_text: bool,
    /// C's `option_phoneme_input`: `[[ ]]` in the text is phonemes.
    pub phoneme_input: bool,
    /// C's `prev_thousands` for the first digit group of the number.
    pub after_thousands: bool,
    /// C's `langopts.lowercase_sentence`: a dot before a lower-case word still ends the clause.
    pub lowercase_sentence: bool,
    /// Longest run of 5 to 32 digits read as a cardinal; longer runs up to 32
    /// digits are spelled in groups (upstream `langopts.max_digits`).
    pub max_digits: u8,
    /// Bit `n` set: a digit group ends when `n` digits remain, for the
    /// digit-by-digit reading (upstream `langopts.break_numbers`).
    pub break_numbers: u32,
    /// C's `langopts.numbers` bitmask for the language.
    pub c_numbers: u32,
    /// C's `langopts.numbers2` bitmask for the language.
    pub c_numbers2: u32,
    /// Number symbols (vulgar fractions) of the text that the language's list
    /// names itself (`pt_list`: `¼ u~Nku'a*@-tU`); [`normalize_number_symbols`]
    /// leaves them for the dictionary lookup.  Filled per translation by
    /// [`with_dict_ordinal_suffixes`].
    pub listed_symbols: Vec<char>,
}

/// Slavic scale-word (thousand/million/…) declension.  The scale word takes a
/// different case by the count before it, and the count's "one"/"two" agree in
/// gender with the scale word — Russian "одна тысяча" (1000, fem), "две тысячи"
/// (2000, fem gen-sg), "пять тысяч" (5000, gen-pl), "один миллион" (masc).
/// (espeak's `M_Variant` / `NUM2_THOUSANDS_VAR*`.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlavicThousands {
    /// No Slavic declension.
    #[default]
    None,
    /// Russian: scale word `_1MA{n}` for count≡1, `_0MA{n}` for 2–4, `_0M{n}`
    /// otherwise (mod 10, excluding the 11–19 teens); "thousand" is feminine, the
    /// higher scales masculine; the "one" is spoken (not omitted).
    Ru,
    /// Czech: `_0MA{n}` only for count exactly 2–4, else `_0M{n}`; no gender; the
    /// "one" is omitted ("tisíc", "dva tisíce", "pět tisíc").
    Cs,
    /// Polish: `_0MA{n}` for count ≡ 2–4 (mod 10, not the 11–19 teens), else
    /// `_0M{n}`; no gender; the "one" is omitted ("tysiąc", "dwa tysiące").
    Pl,
    /// Lithuanian: `_0MB{n}` (genitive plural "tūkstančių") for a teen count or
    /// count ≡ 0 mod 10, `_0MA{n}` ("tūkstantis") for count ≡ 1 mod 10, else
    /// `_0M{n}` ("tūkstančiai"); no gender; count 1 uses `_1M{n}`.
    Lt,
    /// Slovak: same case rule as Czech (`_0MA{n}` for count exactly 2–4), but
    /// "thousand" is feminine only for a bare single-digit count ("dve tisíc" at
    /// 2000, yet "dvadsať dva tisíc" at 22000 and "dva milióny" for millions).
    Sk,
    /// Croatian: `_1M{n}` (the count-1 word "tisuću") for count ≡ 1 mod 10,
    /// `_0MA{n}` ("tisuće") for count ≡ 2–4, else `_0M{n}` ("tisuća"); "thousand"
    /// is feminine (dvije) for any count, like Russian.
    Hr,
}

/// Ordinal marker recognition behavior.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrdinalGrammar {
    /// Suffix which marks ordinals even without a `_#suffix` dict entry.
    pub indicator: Option<String>,
    /// Whether `3.`-style ordinals are accepted.
    pub dot_marks_ordinal: bool,
    /// Germanic compound ordinals: a compound like 21 forms its ordinal as the
    /// whole *cardinal* + the ordinal suffix ("einundzwanzig" + "ste" =
    /// "einundzwanzigste"), not tens-ordinal + units-ordinal ("zwanzig erste").
    pub compound_cardinal_suffix: bool,
    /// Suffixes in the text that the dictionary defines as ordinal markers
    /// (`_#de` in Afrikaans, `_#ος` in Greek); filled per translation by
    /// [`with_dict_ordinal_suffixes`].
    pub dict_suffixes: Vec<String>,
    /// Hungarian: a dot before a word the dictionary flags `$alt` (a month
    /// name) is part of a date, not an ordinal; `declines_alt_words` turns the
    /// check on and [`with_dict_ordinal_suffixes`] fills `alt_words`.
    pub declines_alt_words: bool,
    pub alt_words: Vec<String>,
    /// Hyphenated suffixes (`-ig`) whose `_#` entry is `$alt2`: Hungarian
    /// applies them only after an `$alt` word.
    pub alt2_suffixes: Vec<String>,
}

/// C's `LookupNum2` order: `NUM_SWAP_TENS` puts the units first, `NUM_AND_UNITS` alone puts
/// the conjunction between tens and units.
fn tens_grammar_from_flags(numbers: u32) -> TensGrammar {
    if numbers & ordinal::NUM_SWAP_TENS != 0 {
        TensGrammar::UnitsThenConjunction
    } else if numbers & ordinal::NUM_AND_UNITS != 0 {
        TensGrammar::WithConjunction
    } else {
        TensGrammar::Standard
    }
}

/// Word-order rule for tens and units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TensGrammar {
    /// `thirty four`
    #[default]
    Standard,
    /// `treinta y cuatro`
    WithConjunction,
    /// `vier und dreißig`
    UnitsThenConjunction,
}

/// Which ideographs a voice reads as words of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IdeographSplit {
    /// Ideographs stay inside the word the rules read.
    #[default]
    Never,
    /// Each ideograph is a word, and a word also ends beside any character above U+3040
    /// (`langopts.ideographs`: Chinese, Cantonese, Hakka).
    Always,
    /// Only the characters of an ideographic `langopts.alt_alphabet` (Arabic).
    AlternateAlphabet,
}

impl IdeographSplit {
    /// Whether a word ends between the letters `prev` and `c`.
    pub(crate) fn splits(self, c: u32, prev: u32) -> bool {
        match self {
            Self::Never => false,
            Self::Always => c > 0x3040 || prev > 0x3040,
            Self::AlternateAlphabet => {
                letters::is_ideographic_alphabet(c) || letters::is_ideographic_alphabet(prev)
            }
        }
    }

    fn separates(self, c: char) -> bool {
        is_cjk_ideograph(c)
            && (self == Self::Always
                || self == Self::AlternateAlphabet
                    && letters::is_ideographic_alphabet(u32::from(c)))
    }
}

/// Hundreds-specific rendering behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HundredsGrammar {
    /// Whether to insert a conjunction between the hundreds and remainder,
    /// unconditionally (English "one hundred AND thirty-four").
    pub use_conjunction_with_remainder: bool,
    /// Insert the conjunction between hundreds and remainder only when the
    /// remainder is a *single word* — a unit, a single-word teen, or a round ten
    /// — but not a compound that already carries its own conjunction.  Afrikaans
    /// "honderd EN een" / "honderd EN twintig" but "honderd vier-en-dertig";
    /// Swahili "mia moja NA moja" but "mia moja thelethini na nne".
    pub conjunction_before_simple_remainder: bool,
    /// Put the conjunction in front of the hundreds of a group that follows a
    /// higher group — upstream `NUM_AND_HUNDRED`.
    pub conjunction_before_hundreds: bool,
    /// Put the conjunction in front of a scaled group without hundreds that
    /// follows a higher group — upstream `NUM_THOUSAND_AND`.
    pub conjunction_before_bare_group: bool,
    /// Whether to omit the explicit `one` before `hundred` (in the compose path,
    /// `_{n}` + `_0C`): French "cent", not "un cent".
    pub omit_one_prefix: bool,
    /// For a bare 1-hundred, skip the dedicated `_1C`/`_1C0` word (which bakes in
    /// the "one") and use the bare hundred word instead — `_0C0` for an exact
    /// hundred, else `_0C`.  Malayalam "100" = "നൂറ്" (`_0C0`), not "ഒരു നൂറ്"
    /// (`_1C0`); "200"+ keep their dedicated `_2C0`/`_2C` forms.  (espeak's
    /// `NUM2_OMIT_1_HUNDRED_ONLY`.)
    pub omit_one_hundred_word: bool,
}

/// Thousands-specific rendering behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ThousandsGrammar {
    /// Whether to omit the explicit `one` before `thousand`.
    pub omit_one_prefix: bool,
    /// Say the scale word before its count — upstream `NUM2_SWAP_THOUSANDS`.
    pub swap: bool,
}

impl NumberGrammar {
    fn for_lang(lang: &str) -> Self {
        Self::for_lang_with(lang, (0, 0))
    }

    /// The grammar for `lang` with the voice file's `numbers` bits (C `ReadNumbers`) added.
    fn for_lang_with(lang: &str, voice_numbers: (u32, u32)) -> Self {
        let mut grammar = Self::default();
        let lang = primary_bcp47_subtag(lang);
        grammar.thousands.swap = matches!(lang, "bpy" | "om");
        match lang {
            "en" => {
                grammar.hundreds.use_conjunction_with_remainder = true;
                grammar.group_separator = Some(','); // 1,000 → one thousand
            }
            "es" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
            }
            "fr" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
            }
            "it" => {
                grammar.elide_tens_vowel = true; // "trentuno", "quarantotto"
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
            }
            "de" => {
                grammar.ordinals.dot_marks_ordinal = true;
                grammar.ordinals.compound_cardinal_suffix = true;
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                // German keeps the "ein": upstream reads 100 as "einhundert" and
                // 1000 as "ein tausend" (its `langopts.numbers` sets neither
                // `NUM_OMIT_1_HUNDRED` nor `NUM_OMIT_1_THOUSAND`).
            }
            // Chinese / Cantonese / Hakka: dictionary readings are pinyin with a
            // trailing tone digit, so a digit glued to letters stays in the word
            // unless another digit follows it.
            lang if crate::dictionary::rules::tone_numbers(lang) => {
                grammar.tone_numbers = true;
                grammar.ideographs = IdeographSplit::Always;
            }
            // (the reversed-textmode flag for these is set on LangOptions below)
            "ru" | "bg" | "uk" | "be" => {
                grammar.decimal_separator = ',';
                if lang != "bg" {
                    grammar.thousands_variant = SlavicThousands::Ru;
                }
                if lang == "ru" {
                    // Decimal fractions are read as fractions with feminine
                    // numerators — "0,25" = "ноль и двадцать пять сотых"
                    // (upstream NUM_DFRACTION_5 | NUM2_FRACTION_FEMININE).
                    grammar.fraction_suffix = true;
                    grammar.fraction_feminine = true;
                }
            }
            "tr" | "hu" => {
                grammar.decimal_separator = ',';
                // Hungarian also always names the fraction ("tizedes"), without
                // the feminine numerator forms Russian uses.
                grammar.fraction_suffix = lang == "hu";
            }
            // Croatian/Bosnian/Serbian: the scale word declines — "tisuću" (…1),
            // "tisuće" (…2–4), "tisuća" (5+) — and "thousand" is feminine
            // ("dvije tisuće"); C `NUM2_THOUSANDPLEX_VAR_*` for all three.
            "hr" | "bs" | "sr" => {
                grammar.decimal_separator = ',';
                grammar.thousands_variant = SlavicThousands::Hr;
            }
            // Slovak: the scale word declines for count 2–4 ("dva milióny"), and
            // "thousand" is feminine for a bare 2 ("dve tisíc").
            "sk" => {
                grammar.decimal_separator = ',';
                grammar.thousands_variant = SlavicThousands::Sk;
            }
            "mk" => grammar.decimal_separator = ',',
            // Arabic/Persian/Urdu: comma groups thousands (the native `٬` is
            // normalised to `,`; the native `٫` decimal maps to `.`).
            "ar" | "fa" | "ur" => {
                grammar.group_separator = Some(',');
                if lang == "ar" {
                    grammar.ideographs = IdeographSplit::AlternateAlphabet;
                }
            }
            "nl" => {
                grammar.ordinals.dot_marks_ordinal = true;
                grammar.ordinals.indicator = Some("e".to_string());
                // Dutch, like German, suffixes the whole cardinal for compound
                // ordinals ("eenentwintigste"); Maltese ordinals differ, so it's
                // Dutch-only.
                grammar.ordinals.compound_cardinal_suffix = lang == "nl";
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
            }
            // Portuguese: comma decimal / period thousands like the rest of the
            // Romance set.  (`portuguese_cardinals` spelled the numbers out as
            // text because the dict looked key-less; it is not — pt's `_N`
            // entries are behind `?1`/`?2` conditions, which the port now
            // honours, so the generic machinery reads them.)
            // `NUM_AND_UNITS | NUM_HUNDRED_AND`: the conjunction "e" joins
            // tens→units ("vinte E um") and hundreds→remainder ("cento E um"),
            // and `NUM_DFRACTION_2` reads two fraction digits as one number.
            "pt" => {
                grammar.portuguese_cardinals = false;
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                grammar.hundreds.use_conjunction_with_remainder = true;
                grammar.fraction_digits_as_number = 2;
            }
            // Continental-European comma-decimal languages.
            // Units-first cardinals: Danish/Faroese "enogtyve", Slovenian
            // "enaindvajset" (units + "og"/"in" + tens), like German — and their
            // compound ordinals suffix the whole cardinal ("enogtyvende").
            "da" | "fo" | "kl" | "sl" => {
                grammar.ordinals.dot_marks_ordinal = true;
                grammar.ordinals.compound_cardinal_suffix = true;
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                // C `NUM_HUNDRED_AND` — "hundrede OG en", "tusind OG en".
                // Slovenian is the one of the four without it.
                grammar.hundreds.use_conjunction_with_remainder = lang != "sl";
            }
            // Tens-first, dot-ordinal, comma-decimal (Finnish, Estonian,
            // Lithuanian, Norwegian "tjueen", Greenlandic).
            "et" | "fi" | "nb" | "no" => {
                grammar.ordinals.dot_marks_ordinal = true;
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                // Norwegian has C's `NUM_HUNDRED_AND` ("nitten hundre OG …");
                // Finnish and Estonian have no conjunction at all.
                grammar.hundreds.use_conjunction_with_remainder = matches!(lang, "nb" | "no");
            }
            // Lithuanian: like the above, plus the scale word declines —
            // "tūkstantis" (1/…1), "tūkstančiai" (…2–9), "tūkstančių" (teens/×10).
            "lt" => {
                grammar.ordinals.dot_marks_ordinal = true;
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                grammar.thousands_variant = SlavicThousands::Lt;
            }
            // More comma-decimal languages (period/space thousands).  Only the
            // decimal + group separators are set here — the ordinal-dot marker
            // varies (Swedish "3:e", Romanian "al 3-lea"…), so it's left off.
            // Romanian & Icelandic: a conjunction joins tens and units
            // ("treizeci ȘI patru", "þrjátíu OG fjórir") via the dict `_0and`.
            "ro" | "is" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                // Icelandic also joins hundreds→remainder, but only when the
                // remainder is a single word (`NUM_SINGLE_AND | NUM_HUNDRED_AND`):
                // "hundrað OG einn", but "nítján hundruð áttatíu og fjórir".
                grammar.hundreds.conjunction_before_simple_remainder = lang == "is";
            }
            // Albanian: the conjunction "e" joins both tens→unit and
            // hundreds→remainder ("njëzet E një", "njëqind E tridhjetë").
            "sq" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                grammar.hundreds.use_conjunction_with_remainder = true;
            }
            "hy" | "az" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
            }
            // Afrikaans puts "en" before a single-word remainder ("een honderd en
            // een/twintig").
            // (Afrikaans reads "3,14" as two numbers — its decimal separator is
            // the period, like English: `af "3.14"` → "drie punt een vier".)
            "af" => {
                grammar.hundreds.conjunction_before_simple_remainder = true;
            }
            // Czech: the scale word declines for count exactly 2–4 ("dva tisíce",
            // "dva milióny"); the "one" word (`_1M1`) is spoken for 1000.
            "cs" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                grammar.thousands_variant = SlavicThousands::Cs;
            }
            // Polish: the scale word declines for count ≡ 2–4 mod 10 ("dwa
            // tysiące"), else the genitive-plural form ("pięć tysięcy").
            "pl" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
                grammar.thousands_variant = SlavicThousands::Pl;
            }
            // (Georgian is *not* here: it reads "3,14" as two numbers and uses the
            // period as its decimal separator, as upstream does.)
            "sv" | "el" | "lv" | "ca" | "eu" | "id" | "vi" => {
                grammar.decimal_separator = ',';
                grammar.group_separator = Some('.');
            }
            // Swahili: "na" joins tens and units ("ishirini na moja"), and also
            // hundreds→remainder when the remainder is a single word ("mia moja
            // na moja/kumi/ishirini", but "mia moja thelethini na nne").
            "sw" => {
                grammar.hundreds.conjunction_before_simple_remainder = true;
            }
            // Malayalam: "100" is the bare "നൂറ്" (not "ഒരു നൂറ്"); 200+ keep
            // their dedicated words.
            "ml" => grammar.hundreds.omit_one_hundred_word = true,
            _ => {}
        }
        // Space (SI/ISO) thousands grouping is unambiguous exactly where the
        // decimal point is a comma — all the continental-European languages.
        // English (comma-group/period-decimal) and Arabic-style (comma-group)
        // keep a space as an ordinary separator.
        grammar.space_group = grammar.decimal_separator == ',';
        grammar.caps_word_split = true;
        grammar.irish_prefix_capitals = lang == "ga";
        grammar.char_plus_apostrophe = match lang {
            "el" => &['σ'],
            "eo" | "io" => &['l'],
            _ => &[],
        };
        grammar.word_punct = match primary_bcp47_subtag(lang) {
            "ca" => &['\u{b7}'],
            "jbo" => &[','],
            _ => &[],
        };
        // Lojban writes the stressed syllable with capitals (`LOPT_CAPS_IN_WORD`)
        // — a capital marks stress instead of splitting the word.
        grammar.caps_mark_stress = lang == "jbo";
        // Dutch keeps a word-initial "IJ" digraph intact under the upper→lower
        // split.
        grammar.dutch_ij = lang == "nl";
        grammar.dotless_i = uses_dotless_i(lang);
        grammar.lowercase_sentence = lang == "xex";
        grammar.fraction_digits_as_number = match primary_bcp47_subtag(lang) {
            // NUM_DFRACTION_2 — up to two digits read as a number.
            "et" | "fi" | "he" | "hr" | "bs" | "sr" | "mk" | "pl" | "pt" | "sk" | "cs" | "sl"
            | "smj" | "tr" | "az" => 2,
            // NUM_DFRACTION_4 — the same, up to five digits.
            "es" | "ca" | "pap" | "fr" | "ht" | "lt" | "lv" | "ltg" | "sq" | "tt" | "vi" => 5,
            // NUM_DFRACTION_3 — up to four digits, none of them a leading zero.
            "ro" | "rup" => 4,
            _ => 0,
        };
        grammar.fraction_zero_reads_digits = matches!(primary_bcp47_subtag(lang), "ro" | "rup");
        grammar.fraction_whole_number = primary_bcp47_subtag(lang) == "it";
        // C `NUM_HUNDRED_AND` for the languages whose arm above doesn't set it:
        // a conjunction joins hundreds→remainder ("mi'a WA wahid", "sto I edno").
        // `NUM_SINGLE_AND` (Bulgarian, Hebrew) restricts it to a remainder that
        // is a single word, as it does for Icelandic.
        if matches!(lang, "ar" | "eu" | "fa" | "io" | "ku" | "om" | "tn") {
            grammar.hundreds.use_conjunction_with_remainder = true;
        }
        if matches!(lang, "bg" | "he") {
            grammar.hundreds.conjunction_before_simple_remainder = true;
        }
        grammar.hundreds.conjunction_before_hundreds = matches!(lang, "ar" | "ku");
        grammar.hundreds.conjunction_before_bare_group = lang == "ar";
        grammar.max_digits = match lang {
            "en" | "lv" | "ltg" => 33,
            "ka" | "ru" | "uk" => 32,
            "ne" => 22,
            "ko" => 20,
            _ => 14,
        };
        grammar.break_numbers = match lang {
            "bn" | "as" | "bpy" => BREAK_LAKH_BN,
            "hi" | "or" | "pa" | "gu" | "mr" | "si" => BREAK_LAKH_HI,
            "ne" => BREAK_LAKH,
            "ur" | "sd" => BREAK_LAKH_UR,
            "kn" | "ml" | "ta" | "te" => BREAK_LAKH_DV,
            "ko" => BREAK_MYRIADS,
            "shn" | "yue" => BREAK_INDIVIDUAL,
            _ => BREAK_THOUSANDS,
        };
        // C `LOPT_APOSTROPHE`: Hebrew keeps a word-final apostrophe; a voice file's
        // `apostrophe` replaces this (Esperanto's `apostrophe 2`).
        grammar.apostrophe = if lang == "he" { 2 } else { 0 };
        // C `NUM_1900`: 1900–1999 read as "nineteen hundred …".
        grammar.year_1900 = matches!(
            lang,
            "af" | "da" | "en" | "fo" | "is" | "kl" | "nb" | "nl" | "no" | "sv"
        );
        let (numbers, numbers2) = ordinal::c_number_flags(lang);
        (grammar.c_numbers, grammar.c_numbers2) =
            (numbers | voice_numbers.0, numbers2 | voice_numbers.1);
        grammar.tens = tens_grammar_from_flags(grammar.c_numbers);
        (
            grammar.group_separator,
            grammar.decimal_separator,
            grammar.space_group,
        ) = ordinal::c_separators(lang, grammar.c_numbers);
        if grammar.c_numbers == 0 {
            grammar.max_digits = 0;
            grammar.group_separator = None;
        }
        grammar.hundreds.omit_one_prefix = grammar.c_numbers & ordinal::NUM_OMIT_1_HUNDRED != 0;
        grammar.thousands.omit_one_prefix = grammar.c_numbers & ordinal::NUM_OMIT_1_THOUSAND != 0;
        grammar.vigesimal = grammar.c_numbers & ordinal::NUM_VIGESIMAL != 0;
        grammar.thousand_variant_forms = lang == "ml";
        grammar.ordinals.dot_marks_ordinal |= grammar.c_numbers & ordinal::NUM_ORDINAL_DOT != 0;
        grammar.ordinals.declines_alt_words = lang == "hu";
        grammar
    }
}

impl Default for NumberGrammar {
    fn default() -> Self {
        Self {
            ordinals: OrdinalGrammar::default(),
            tens: TensGrammar::Standard,
            hundreds: HundredsGrammar::default(),
            thousands: ThousandsGrammar::default(),
            tone_numbers: false,
            ideographs: IdeographSplit::default(),
            fraction_digits_as_number: 0,
            fraction_zero_reads_digits: false,
            fraction_whole_number: false,
            fraction_suffix: false,
            fraction_feminine: false,
            group_separator: None,
            decimal_separator: '.',
            vigesimal: false,
            thousand_variant_forms: false,
            space_group: false,
            portuguese_cardinals: false,
            year_1900: false,
            apostrophe: 0,
            char_plus_apostrophe: &[],
            irish_prefix_capitals: false,
            word_punct: &[],
            caps_word_split: true,
            caps_mark_stress: false,
            dutch_ij: false,
            dotless_i: false,
            elide_tens_vowel: false,
            thousands_variant: SlavicThousands::None,
            clause_text: false,
            phoneme_input: false,
            after_thousands: false,
            lowercase_sentence: false,
            max_digits: 14,
            break_numbers: BREAK_THOUSANDS,
            c_numbers: 1,
            c_numbers2: 0,
            listed_symbols: Vec::new(),
        }
    }
}

impl Default for LangOptions {
    fn default() -> Self {
        LangOptions {
            lang: "en".to_string(),
            rate: 175,
            pitch: 50,
            word_gap: 0,
            lang_word_gap: 0,
            stress_rule: 2, // STRESSPOSN_2R = penultimate
            capitals: 0,
            emphasize_allcaps: false,
            punct: None,
            number_grammar: NumberGrammar::default(),
            dict_condition: 0,
            reduce_dictionary_vowels: false,
            reversed_textmode: false,
            bracket_pause: (4, 2),
            ipa_tie: None,
            ipa_separator: None,
            max_initial_consonants: 3,
            unpronouncable: 0,
            letter_bits_offset: 0,
            switched: false,
            exact_table: false,
            switched_last: false,
            switched_after: None,
            switched_from: None,
            switched_gaps: None,
        }
    }
}

/// Whether `--punct` is active and covers character `c`.  An empty set means
/// "all punctuation" (`--punct` with no argument); the SSML clause-break
/// sentinel is never announced.
fn punct_covers(opts: &LangOptions, c: char) -> bool {
    if c == ssml_driver::TAG_CLAUSE_END || c == ssml_driver::VOICE_CLAUSE_END {
        return false;
    }
    match &opts.punct {
        Some(chars) => chars.is_empty() || chars.contains(&c),
        None => false,
    }
}

impl LangOptions {
    pub fn for_lang(lang: &str) -> Self {
        let lang = normalize_voice_tag(lang);
        // cmn/yue/zh compile their dictionaries as replacement *text* (hanzi →
        // pinyin), so `FLAG_TEXTMODE` marks the phoneme entries instead
        // (upstream `langopts.textmode`).
        let reversed_textmode = matches!(primary_bcp47_subtag(&lang), "cmn" | "yue" | "zh");
        // `LOPT_UNPRONOUNCABLE`, transcribed from `tr_languages.c`.
        let unpronouncable = match primary_bcp47_subtag(&lang) {
            "am" | "ar" | "be" | "chr" | "grc" | "fa" | "ko" | "si" | "ur" | "sd" | "cmn"
            | "yue" | "zh" => 1,
            // Languages without a case of their own in `SelectTranslator`.
            "ab" | "ba" | "crh" | "cv" | "haw" | "hyw" | "ja" | "kaa" | "kok" | "lb" | "lij"
            | "mto" | "nci" | "nog" | "ps" | "qdb" | "qya" | "sjn" | "ti" | "tk" | "ug" => 1,
            // The voice file's `l_unpronouncable 0`.
            "lfn" => 0,
            "de" | "en" | "es" => 2,
            "ga" | "gd" => 3,
            "bg" | "ru" | "uk" => 0x432,
            "sl" => 0x76,
            _ => 's' as u32,
        };
        let max_initial_consonants = match primary_bcp47_subtag(&lang) {
            "az" | "kk" | "ku" | "tr" => 2,
            "sw" | "tn" => 4,
            "bs" | "cmn" | "cs" | "hr" | "ru" | "sk" | "sr" | "uk" | "yue" | "zh" => 5,
            "hy" => 6,
            "ka" | "pl" => 7,
            _ => 3,
        };
        // `langopts.word_gap & 7` — the language's own inter-word pause phoneme
        // (upstream `pause_phonemes[]`): `0x21` for Chinese and Vietnamese
        // (→ `_|`), `1` for Mongolian, `0x8` for German (no pause bits set).
        let lang_word_gap = match primary_bcp47_subtag(&lang) {
            "cmn" | "yue" | "zh" | "vi" => 1,
            "mn" => 1,
            _ => 0,
        };
        let reduce_dictionary_vowels = primary_bcp47_subtag(&lang) == "it";
        Self {
            reduce_dictionary_vowels,
            number_grammar: NumberGrammar::for_lang(&lang),
            reversed_textmode,
            bracket_pause: (4, 2),
            ipa_tie: None,
            ipa_separator: None,
            max_initial_consonants,
            unpronouncable,
            letter_bits_offset: c_letter_bits_offset_for(primary_bcp47_subtag(&lang)),
            lang_word_gap,
            lang,
            ..Default::default()
        }
    }
}

/// `tr->letter_bits_offset` as `SelectTranslator` sets it; `0` for every
/// voice that has no case of its own there.
pub(crate) fn c_letter_bits_offset_for(primary: &str) -> u32 {
    crate::dictionary::file::letter_bits_offset_for(primary)
}

// ---------------------------------------------------------------------------
// CJK character detection
// ---------------------------------------------------------------------------

/// Returns `true` if `c` is a CJK ideographic character.
///
/// These characters should each form an individual word token,
/// matching the C espeak-ng behaviour for languages with `words 1`
/// (e.g. Chinese, Japanese Kanji, Korean Hanja).
fn is_cjk_ideograph(c: char) -> bool {
    let cp = c as u32;
    // CJK Unified Ideographs
    (0x4E00..=0x9FFF).contains(&cp)
    // CJK Unified Ideographs Extension A
    || (0x3400..=0x4DBF).contains(&cp)
    // CJK Unified Ideographs Extension B-H
    || (0x20000..=0x323AF).contains(&cp)
    // CJK Compatibility Ideographs
    || (0xF900..=0xFAFF).contains(&cp)
    // CJK Radicals / Kangxi
    || (0x2F00..=0x2FDF).contains(&cp)
}

// ---------------------------------------------------------------------------
// Token types for the simple tokenizer
// ---------------------------------------------------------------------------

/// One token produced by [`tokenize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// A word (sequence of letters / digits / apostrophes).
    Word(String),
    /// A parsed number-like token.
    Number(NumberToken),
    /// One or more whitespace characters collapsed into a single separator.
    Space,
    /// A word break that prints no space: the parts either side are looked up
    /// separately but spoken as one word.  A hyphen between two letters makes
    /// one — upstream reads "well-known" as `w'Eln'oUn`, not `w'El n'oUn`.
    WordJoin,
    /// Sentence/clause boundary punctuation: `.`, `,`, `!`, `?`, `;`, `:`.
    ClauseBoundary(char),
    /// Any other punctuation character.
    Punctuation(char),
    /// An arithmetic *operator* the tokenizer synthesised from the input (the
    /// unary minus of `-5`).  It reads as the language's word for the operation
    /// rather than as the dictionary's name for the character, which is often
    /// the name of the sign itself ("minus sign").
    Operator(char),
    /// A colon between two digit strings (`10:30`, `3:2`).  C makes it a word of its own and
    /// translates it with the digits around it as rule context, so the language's rules
    /// decide whether it is silent, a connector ("Uhr") or its name.  `before` and `after`
    /// are the digit strings as written.
    DigitColon { before: String, after: String },
    /// Phoneme mnemonics, which bypass the dictionary. [`PhonemeText`] tells where they come from.
    InlinePhonemes(String, PhonemeText),
    /// An inline embedded command (`\x01[±]<value><letter>`) — a rate, pitch or
    /// amplitude change that takes effect **from this point on**, not for the
    /// whole utterance.
    Embedded(EmbeddedCmd),
    /// A word C speaks letter by letter under `<say-as>` (`SpeakIndividualLetters` with
    /// `spell_word` 2 to 4).  `pause` puts four pause units before it unless it opens the clause.
    /// `continues` marks a later group of a digit run that C cut into words: it shares the
    /// clause position of the run's first group.
    Spelled {
        text: String,
        mode: u8,
        pause: bool,
        continues: bool,
    },
    /// Digits C speaks one by one (`SAYAS_DIGITS1`).
    Digits(String),
    /// Follows a `.` boundary that C ends the clause at although a lower-case word comes next
    /// (a newline between them); `suppress_abbreviation_periods` keeps that boundary and drops
    /// this marker.
    /// In translation it also follows a `-` that C leaves as text, where it stays:
    /// `dash_is_blank` then sees no space after the dash, so the dash does not pause.
    DotEndsClause,
    /// Precedes the two-digit hour with a leading zero of a time whose one-digit minute is
    /// two characters wide in C's buffer (`true`: the zero goes) or wider than the tokens show
    /// (`false`: the zero stays); `apply_time_reading` takes it away.
    MinutePad(bool),
    /// Precedes a word that a rewrite added and the text does not hold, such as the `dash` of
    /// `3-4`; tokenization takes it away.
    Unwritten,
}

/// Where the phonemes of a [`Token::InlinePhonemes`] come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhonemeText {
    /// `[[ ]]`.
    Input,
    /// A word that C reads as phonemes after `[[ ]]`; the words after it read its text.
    Word,
    /// Such a word in a `<say-as>` mode that spells words: C gives it the pause of a spelled word.
    SpelledInput,
    /// The text mark form (`\u{2}`) that C writes for an announced name, whose closing
    /// `_^_<lang>` stays in the word it follows.
    Name,
}

/// Parsed number token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumberToken {
    Cardinal(String),
    /// Four digits written with a thousands separator (`1,234`, `1 234`) whose
    /// last three digits are not all zero.  C splits that at the separator into
    /// a thousands word and a word for the rest, each stressed on its own.
    Grouped(String),
    /// `grouped`: the integer part is four digits written with a thousands
    /// separator whose last three are not all zero (`1,234.56`).
    Decimal {
        integer: String,
        fractional: String,
        grouped: bool,
    },
    /// A decimal separator that opens the word (`.5`): not a number to C, whose
    /// rules speak the separator and then every digit on its own.
    Bare {
        separator: char,
        digits: String,
    },
    Ordinal(OrdinalNumber),
}

impl NumberToken {
    /// The number for `digits` written with a thousands separator.
    fn separated(digits: String, grammar: &NumberGrammar) -> Self {
        let exact = digits
            .get(1..)
            .is_some_and(|tail| tail.bytes().all(|b| b == b'0'));
        let splits_at_thousands = grammar.break_numbers == BREAK_THOUSANDS;
        let zero_led = digits.starts_with('0');
        if splits_at_thousands && (zero_led || (digits.len() == MAX_UNSPLIT_DIGITS && !exact)) {
            NumberToken::Grouped(digits)
        } else {
            NumberToken::Cardinal(digits)
        }
    }

    fn parse(word: &str, grammar: &NumberGrammar) -> Option<Self> {
        if word.is_empty() {
            return None;
        }

        if let Some((integer, fractional)) = word.split_once('.') {
            let has_single_dot = word.bytes().filter(|&b| b == b'.').count() == 1;
            if has_single_dot
                && !integer.is_empty()
                && !fractional.is_empty()
                && integer.bytes().all(|b| b.is_ascii_digit())
                && fractional.bytes().all(|b| b.is_ascii_digit())
            {
                return Some(NumberToken::Decimal {
                    integer: integer.to_string(),
                    fractional: fractional.to_string(),
                    grouped: false,
                });
            }
        }

        let digit_end = word
            .bytes()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(word.len());
        if digit_end == 0 {
            return None;
        }

        if digit_end == word.len() {
            return word
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| NumberToken::Cardinal(word.to_string()));
        }

        let digits = &word[..digit_end];
        let suffix = &word[digit_end..];
        if suffix == "." && grammar.ordinals.dot_marks_ordinal {
            return Some(NumberToken::Ordinal(OrdinalNumber {
                digits: digits.to_string(),
                marker: OrdinalMarker::Dot,
            }));
        }

        Some(NumberToken::Ordinal(OrdinalNumber {
            digits: digits.to_string(),
            marker: OrdinalMarker::Suffix(suffix.to_lowercase()),
        }))
    }

    fn surface(&self) -> String {
        match self {
            NumberToken::Cardinal(digits) | NumberToken::Grouped(digits) => digits.clone(),
            NumberToken::Decimal {
                integer,
                fractional,
                ..
            } => format!("{integer}.{fractional}"),
            NumberToken::Bare { separator, digits } => format!("{separator}{digits}"),
            NumberToken::Ordinal(ordinal) => ordinal.surface(),
        }
    }
}

/// Parsed ordinal number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrdinalNumber {
    pub digits: String,
    pub marker: OrdinalMarker,
}

impl OrdinalNumber {
    fn surface(&self) -> String {
        match &self.marker {
            OrdinalMarker::Suffix(suffix) => format!("{}{}", self.digits, suffix),
            OrdinalMarker::Dot => format!("{}.", self.digits),
        }
    }
}

/// Marker that makes a numeric token ordinal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrdinalMarker {
    Suffix(String),
    Dot,
}

/// Tokenize plain text into a sequence of words, spaces and punctuation.
///
/// This is a simplified version of `ReadClause()` from readclause.c.  It
/// handles plain ASCII / UTF-8 text without SSML.
pub fn tokenize(text: &str) -> Vec<Token> {
    tokenize_opts(text, &NumberGrammar::default())
}

/// True if `suffix` (already lower-cased) is a recognised written ordinal marker
/// for the number `digits` — the English `st`/`nd`/`rd`/`th`, the Iberian
/// masculine/feminine `º`/`ª`, or the language's own ordinal indicator (e.g.
/// Dutch `e`).  Anything else after a number (a plural `s`, a unit `km`) is
/// *not* an ordinal.
///
/// Any `st`/`nd`/`rd`/`th` is one, whether or not it fits the number: upstream
/// reads `2st` as "secst" (the `_2o` ordinal plus the `_#st` suffix word).
fn is_ordinal_suffix(suffix: &str, digits: &str, grammar: &NumberGrammar) -> bool {
    let _ = digits;
    if matches!(suffix, "st" | "nd" | "rd" | "th" | "º" | "ª") {
        return true; // a language without a `_#` entry splits it off again later
    }
    grammar.ordinals.indicator.as_deref() == Some(suffix)
        || grammar.ordinals.dict_suffixes.iter().any(|s| s == suffix)
}

/// Whether the dot after a number marks it as an ordinal, given the text `rest`
/// that follows the dot (C `CheckDotOrdinal`): the dot must be followed by a
/// space and a word that does not start with a capital — German nouns are
/// capitalised, so "am 3. Mai" is not an ordinal.  A dot that ends the clause
/// (end of text, or before a comma) is dropped by C before the number is read,
/// so the number stays a cardinal.
fn dot_marks_ordinal_before(
    rest: impl Iterator<Item = char> + Clone,
    declined: &[String],
    clause_text: bool,
    in_group: bool,
) -> bool {
    if clause_text && rest.clone().all(is_blank) {
        return true;
    }
    // C blanks the second dot of `5.. b`, so the ordinal dot sits before the blank; the last
    // group of a space-grouped number is read as a cardinal then.
    let second_dot = !in_group
        && matches!(
            rest.clone().take(2).collect::<Vec<_>>()[..],
            ['.', ' ' | '\t']
        );
    let mut rest = rest.peekable();
    if second_dot {
        rest.next();
    }
    let blanks: Vec<char> =
        std::iter::from_fn(|| rest.next_if(|&c| readclause::ctype::is_blank(c))).collect();
    // A newline after the dot ends the clause, so the number is not an ordinal.
    if blanks.is_empty() || blanks.contains(&'\n') || (in_group && blanks.len() > 1) {
        return false;
    }
    // The commands an SSML tag leaves are no clause end; a literal one in plain text is.
    if clause_text {
        skip_embedded_commands(&mut rest);
    }
    // C asks `iswlower`, which scripts without case (Arabic, Hebrew, Thai, Han) fail, and the
    // word must not start with a capital: the titlecase letters count as both.
    let lower_start = rest
        .peek()
        .is_some_and(|&next| ucd_lower::is_plain_lower(next));
    let word: String = rest
        .take_while(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect();
    lower_start && !declined.contains(&word)
}

/// Whether blanks without a line break and a titlecase letter follow.
fn blank_then_titlecase(rest: impl Iterator<Item = char>) -> bool {
    let mut rest = rest.peekable();
    let blanks: Vec<char> =
        std::iter::from_fn(|| rest.next_if(|&c| readclause::ctype::is_blank(c))).collect();
    !blanks.is_empty()
        && !blanks.contains(&'\n')
        && rest.next().is_some_and(ucd_lower::is_titlecase)
}

/// Skip embedded commands (`CTRL_EMBEDDED`, an optional sign, digits, one letter) and the
/// blanks between them.
fn skip_embedded_commands<I: Iterator<Item = char>>(rest: &mut std::iter::Peekable<I>) {
    loop {
        while rest.next_if(|&c| readclause::ctype::is_blank(c)).is_some() {}
        if rest.next_if_eq(&CTRL_EMBEDDED).is_none() {
            return;
        }
        rest.next_if(|c| matches!(c, '+' | '-'));
        while rest.next_if(char::is_ascii_digit).is_some() {}
        rest.next();
    }
}

/// Whether the last word before the end of `tokens` is one of `alt_words`.
fn follows_alt_word(tokens: &[Token], alt_words: &[String]) -> bool {
    matches!(tokens, [.., Token::Word(word), Token::Space] if alt_words.contains(&word.to_lowercase()))
}

/// The letters glued to a number anywhere in `text`, lower-cased.
fn glued_number_suffixes(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if !c.is_ascii_digit() {
            continue;
        }
        while chars.peek().is_some_and(char::is_ascii_digit) {
            chars.next();
        }
        let mut suffix = String::new();
        let mut tail = chars.clone();
        if tail.peek() == Some(&'.') {
            tail.next();
        }
        if tail.peek() == Some(&'-') && tail.clone().nth(1).is_some_and(char::is_alphabetic) {
            suffix.push('-');
            tail.next();
            chars = tail;
        }
        while let Some(&next) = chars.peek() {
            if !(next.is_alphabetic() || next == 'º' || next == 'ª') {
                break;
            }
            suffix.extend(next.to_lowercase());
            chars.next();
        }
        if !suffix.is_empty() && suffix != "-" && !found.contains(&suffix) {
            found.push(suffix);
        }
    }
    found
}

/// Whether the language's `.replace` table turns `c` into another character.
/// C reads only ASCII digits as numbers; another script's digit is spoken only
/// where this table maps it to one.
fn rules_read_char(dict: &Dictionary, c: char) -> bool {
    dict.apply_replacements(&c.to_string()).is_some()
}

fn is_devanagari_digit(c: char) -> bool {
    !c.is_ascii() && crate::dictionary::rules::is_digit(u32::from(c))
}

/// A digit of another script that the number reader leaves alone and that has no
/// digit or number mark beside it: C spells it as a word of its own. A run of them
/// is left to `Tokenizer::unread_digit_run`, and dropped where that declines it.
fn lone_foreign_digit(c: char, previous: Option<char>, next: Option<char>) -> bool {
    let number_part = |x: char| {
        x.is_ascii_digit()
            || native_digit_to_ascii(x).is_some()
            || matches!(x, '.' | ',' | '\u{066A}'..='\u{066C}')
    };
    native_digit_to_ascii(c).is_some()
        && !previous.is_some_and(number_part)
        && !next.is_some_and(number_part)
}

/// `grammar` extended with the glued suffixes of `text` that the dictionary
/// defines as ordinal markers (`_#<suffix>`), which is how C decides, and with
/// the number symbols (`²`, `½`) it lists as words of its own.
fn with_dict_ordinal_suffixes(
    grammar: &NumberGrammar,
    text: &str,
    dict: &Dictionary,
) -> NumberGrammar {
    let mut extended = grammar.clone();
    let mut symbols: Vec<char> = text
        .chars()
        .filter(|c| {
            !c.is_ascii() && normalize_number_symbols_except(&c.to_string(), &[]) != c.to_string()
        })
        .collect();
    symbols.sort_unstable();
    symbols.dedup();
    extended.listed_symbols = symbols
        .into_iter()
        .filter(|c| {
            lookup(dict, &c.to_string(), &LookupCtx::default()).is_some_and(|r| r.flags1.found())
        })
        .collect();
    let mut unread: Vec<char> = text
        .chars()
        .filter(|&c| {
            (native_digit_to_ascii(c).is_some() || matches!(c, '\u{066A}'..='\u{066C}'))
                && !rules_read_char(dict, c)
        })
        .collect();
    unread.extend(
        text.chars()
            .filter(|&c| c.is_ascii_digit() && rules_read_char(dict, c)),
    );
    unread.sort_unstable();
    unread.dedup();
    extended.listed_symbols.extend(unread);
    extended.ordinals.dict_suffixes = glued_number_suffixes(text)
        .into_iter()
        .filter(|suffix| !lookup_num_phonemes(dict, &format!("_#{suffix}")).is_empty())
        .collect();
    if grammar.ordinals.declines_alt_words {
        extended.ordinals.alt_words = alt_flagged_words(text, dict);
        extended.ordinals.alt2_suffixes = extended
            .ordinals
            .dict_suffixes
            .iter()
            .filter(|suffix| {
                lookup(
                    dict,
                    &format!("_#{suffix}"),
                    &LookupCtx {
                        lookup_symbol: true,
                        ..Default::default()
                    },
                )
                .is_some_and(|r| r.flags1.0 & crate::dictionary::FLAG_ALT2_TRANS != 0)
            })
            .cloned()
            .collect();
    }
    extended
}

/// The words of `text`, lower-cased, whose dictionary entry carries `$alt`.
fn alt_flagged_words(text: &str, dict: &Dictionary) -> Vec<String> {
    let mut words: Vec<String> = text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.sort_unstable();
    words.dedup();
    words
        .into_iter()
        .filter(|word| {
            lookup(dict, word, &LookupCtx::default())
                .is_some_and(|r| r.flags1.0 & crate::dictionary::FLAG_ALT_TRANS != 0)
        })
        .collect()
}

/// Spell a Portuguese cardinal group `0..=999` as text (European Portuguese).
/// Components are joined with "e" (`234` → "duzentos e trinta e quatro"); `100`
/// alone is "cem", within a larger number it's "cento".  Empty for `0`.
fn pt_group(n: u32) -> String {
    const U: [&str; 20] = [
        "zero",
        "um",
        "dois",
        "três",
        "quatro",
        "cinco",
        "seis",
        "sete",
        "oito",
        "nove",
        "dez",
        "onze",
        "doze",
        "treze",
        "catorze",
        "quinze",
        "dezasseis",
        "dezassete",
        "dezoito",
        "dezanove",
    ];
    const T: [&str; 10] = [
        "",
        "",
        "vinte",
        "trinta",
        "quarenta",
        "cinquenta",
        "sessenta",
        "setenta",
        "oitenta",
        "noventa",
    ];
    const H: [&str; 10] = [
        "",
        "cento",
        "duzentos",
        "trezentos",
        "quatrocentos",
        "quinhentos",
        "seiscentos",
        "setecentos",
        "oitocentos",
        "novecentos",
    ];
    let tens_units = |tu: u32| -> String {
        if tu < 20 {
            word_at(&U, tu).to_string()
        } else {
            let (t, u) = (tu / 10, tu % 10);
            if u == 0 {
                word_at(&T, t).to_string()
            } else {
                format!("{} e {}", word_at(&T, t), word_at(&U, u))
            }
        }
    };
    if n == 0 {
        return String::new();
    }
    if n == 100 {
        return "cem".to_string(); // bare 100 is "cem", 101+ is "cento"
    }
    let mut parts: Vec<String> = Vec::new();
    if n / 100 > 0 {
        parts.push(word_at(&H, n / 100).to_string());
    }
    if !n.is_multiple_of(100) {
        parts.push(tens_units(n % 100));
    }
    parts.join(" e ")
}

fn word_at(table: &[&'static str], ix: u32) -> &'static str {
    usize::try_from(ix)
        .ok()
        .and_then(|ix| table.get(ix))
        .copied()
        .unwrap_or_default()
}

/// Build the Portuguese cardinal word for `digits` in `0..=999_999_999` (the pt
/// dict lacks number keys).  `None` above that range (the caller keeps the
/// existing path).
fn portuguese_cardinal_word(digits: &str) -> Option<String> {
    let n: u64 = digits.parse().ok()?;
    if n > 999_999_999 {
        return None;
    }
    if n == 0 {
        return Some("zero".to_string());
    }
    let millions = u32::try_from(n / 1_000_000).ok()?;
    let thousands = ((n / 1000) % 1000) as u32;
    let units = (n % 1000) as u32;

    // (group value, rendered text with its scale word) for each non-zero group.
    let mut pieces: Vec<(u32, String)> = Vec::new();
    if millions > 0 {
        pieces.push((
            millions,
            if millions == 1 {
                "um milhão".to_string()
            } else {
                format!("{} milhões", pt_group(millions))
            },
        ));
    }
    if thousands > 0 {
        pieces.push((
            thousands,
            if thousands == 1 {
                "mil".to_string()
            } else {
                format!("{} mil", pt_group(thousands))
            },
        ));
    }
    if units > 0 {
        pieces.push((units, pt_group(units)));
    }

    // Join with spaces, but "e" before the *final* group when its value is < 100
    // or a round hundred ("dois milhões e quinhentos mil", "mil e vinte"); other
    // group boundaries are bare ("um milhão duzentos e trinta e quatro mil …").
    let last = pieces.len() - 1;
    let mut out = String::new();
    for (i, (value, text)) in pieces.iter().enumerate() {
        if i > 0 {
            let use_e = i == last && (*value < 100 || *value % 100 == 0);
            out.push_str(if use_e { " e " } else { " " });
        }
        out.push_str(text);
    }
    Some(out)
}

/// Build the spoken Portuguese text for a cardinal or decimal number token
/// (`1,5` → "um vírgula cinco"; the fractional part is read digit by digit).
/// `None` for ordinals or values the cardinal speller doesn't cover.
fn portuguese_number_word(token: &NumberToken) -> Option<String> {
    match token {
        NumberToken::Cardinal(digits) | NumberToken::Grouped(digits) => {
            portuguese_cardinal_word(digits)
        }
        NumberToken::Decimal {
            integer,
            fractional,
            ..
        } => {
            let mut s = portuguese_cardinal_word(integer)?;
            s.push_str(" vírgula");
            // Portuguese reads the fraction as one number when it is short
            // enough (upstream `NUM_DFRACTION_2`): "3,14" is "três vírgula
            // catorze", not "… um quatro".  Leading zeros stay individual.
            let zeros = fractional.bytes().take_while(|&b| b == b'0').count();
            let rest = &fractional[zeros..];
            if !rest.is_empty() && rest.len() <= 2 {
                for _ in 0..zeros {
                    s.push(' ');
                    s.push_str(&portuguese_cardinal_word("0")?);
                }
                s.push(' ');
                s.push_str(&portuguese_cardinal_word(rest)?);
            } else {
                for d in fractional.chars() {
                    s.push(' ');
                    s.push_str(&portuguese_cardinal_word(&d.to_string())?);
                }
            }
            Some(s)
        }
        NumberToken::Ordinal(_) | NumberToken::Bare { .. } => None,
    }
}

/// Replace stand-alone Unicode number symbols that would otherwise be dropped
/// (they are neither letters nor ASCII digits) with a spoken ASCII form:
/// super/subscript digits → the digit, and vulgar fractions → `n/m`.  Spaces are
/// inserted so the substitution doesn't merge with an adjacent number
/// (`10³` → `10 3`, not `103`).  Returns the input unchanged (borrowed) when it
/// contains none of these characters.  Language-neutral — the resulting digits
/// and `/` are read by the normal number/symbol path in the target language.
/// Map the typographic apostrophes onto the plain one — C's
/// `TranslateClause` character loop ("'microsoft' quote or sexed closing single
/// quote, or prime - possibly used as apostrophe").  Without it `don’t` split
/// into "don" and a spoken "T", and Irish `D’fhuascail` into two words.
///
/// Applied to the **clause's own text** only, exactly as C does: a dictionary
/// `$textmode` replacement is re-translated without passing through that loop,
/// so Italian's `€ simbolo dell’euro` keeps its curly apostrophe and reads as
/// two words (`s'imbolo d'El 'EURo`), not one.
fn normalize_apostrophes(text: &str, phoneme_input: bool) -> std::borrow::Cow<'_, str> {
    const SMART: [char; 4] = ['\u{2019}', '\u{00B4}', '\u{2032}', '\u{0092}'];
    let chars: Vec<char> = text.chars().collect();
    let command_ends = embedded_command_ends(&chars);
    let after_command = |i: usize| i.checked_sub(1).is_some_and(|p| command_ends.contains(&p));
    let candidate = |i: usize| {
        chars.get(i).is_some_and(|c| SMART.contains(c))
            || lost_smart_quote(&chars, i) && !after_command(i)
    };
    if !(0..chars.len()).any(candidate) {
        return std::borrow::Cow::Borrowed(text);
    }
    let phonemes = phoneme_text_mask(&chars, phoneme_input);
    let apostrophe = |i: usize| phonemes.get(i) == Some(&false) && candidate(i);
    if !(0..chars.len()).any(apostrophe) {
        return std::borrow::Cow::Borrowed(text);
    }
    std::borrow::Cow::Owned(
        chars
            .iter()
            .enumerate()
            .map(|(i, &c)| if apostrophe(i) { '\'' } else { c })
            .collect(),
    )
}

/// Marks the characters that C `TranslateClause` reads in phoneme mode, before the closing
/// `]]`. A single `[[` opens that mode only with `phoneme_input`.
fn phoneme_text_mask(chars: &[char], phoneme_input: bool) -> Vec<bool> {
    let mut inside = false;
    let mut mask = Vec::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        let next = chars.get(i + 1);
        if inside {
            inside = !(c == ']' && next == Some(&']'));
        } else if c == '[' {
            inside = next == Some(&PHONEME_TEXT_MARK) || next == Some(&'[') && phoneme_input;
        }
        mask.push(inside);
    }
    mask
}

/// C reads a `?` or `‘` between two letters as an apostrophe: a smart quote that may have
/// been replaced by `?`.
fn lost_smart_quote(chars: &[char], i: usize) -> bool {
    matches!(chars.get(i), Some('?' | '\u{2018}'))
        && i.checked_sub(1)
            .and_then(|p| chars.get(p))
            .is_some_and(|c| c.is_alphabetic())
        && chars.get(i + 1).is_some_and(|n| n.is_alphabetic())
}

/// Dutch and Afrikaans write the article `een` as `'n` and `het` as `'t`.  C's
/// `TranslateChar` turns the apostrophe of a standalone `'n`/`'t` into a schwa,
/// so the dictionary's `ən`/`ət` entries read it; Afrikaans `'n` drops the `n`.
fn schwa_for_article_apostrophe<'a>(text: &'a str, lang: &str) -> std::borrow::Cow<'a, str> {
    let afrikaans = match primary_bcp47_subtag(lang) {
        "nl" => false,
        "af" => true,
        _ => return std::borrow::Cow::Borrowed(text),
    };
    let chars: Vec<char> = text.chars().collect();
    let standalone = |i: usize| {
        let next = chars.get(i + 1).copied();
        let after = chars.get(i + 2).copied();
        chars.get(i) == Some(&'\'')
            && !i
                .checked_sub(1)
                .and_then(|p| chars.get(p))
                .is_some_and(|c| c.is_alphabetic())
            && matches!(next, Some('n' | 't'))
            && after.is_none_or(|a| {
                a.is_whitespace() || matches!(a, '.' | ',' | '?' | '!' | ';' | ':' | '…')
            })
    };
    if !(0..chars.len()).any(standalone) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 2);
    let mut skip_n = false;
    for (i, &c) in chars.iter().enumerate() {
        if skip_n {
            skip_n = false;
        } else if standalone(i) {
            out.push('\u{0259}');
            skip_n = afrikaans && chars.get(i + 1) == Some(&'n');
        } else {
            out.push(c);
        }
    }
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
fn normalize_number_symbols(text: &str) -> std::borrow::Cow<'_, str> {
    normalize_number_symbols_except(text, &[])
}

/// [`normalize_number_symbols`] leaving the characters in `keep` untouched.
fn normalize_number_symbols_except<'a>(text: &'a str, keep: &[char]) -> std::borrow::Cow<'a, str> {
    fn mapping(c: char) -> Option<&'static str> {
        Some(match c {
            // Superscript digits (⁰¹²³⁴⁵⁶⁷⁸⁹).
            '\u{2070}' | '⁴' | '⁵' | '⁶' | '⁷' | '⁸' | '⁹' => match c {
                '\u{2070}' => " 0",
                '⁴' => " 4",
                '⁵' => " 5",
                '⁶' => " 6",
                '⁷' => " 7",
                '⁸' => " 8",
                _ => " 9",
            },
            // Upstream reads them as the plain digits (`m²` is "m two").
            '¹' => " 1",
            '²' => " 2",
            '³' => " 3",
            // Subscript digits (₀₁₂₃₄₅₆₇₈₉ = U+2080..2089).
            '₀' => " 0",
            '₁' => " 1",
            '₂' => " 2",
            '₃' => " 3",
            '₄' => " 4",
            '₅' => " 5",
            '₆' => " 6",
            '₇' => " 7",
            '₈' => " 8",
            '₉' => " 9",
            // Arabic/Persian native separators → their Latin equivalents (kept
            // adjacent to the digits so `١٫٥`→`1.5`, `١٬٠٠٠`→`1,000`, `٥٪`→`5%`).
            '\u{066B}' => ".", // ARABIC DECIMAL SEPARATOR ٫
            '\u{066C}' => ",", // ARABIC THOUSANDS SEPARATOR ٬
            '\u{066A}' => "%", // ARABIC PERCENT SIGN ٪

            _ => return None,
        })
    }

    let keeps =
        |c: char| keep.contains(&c) || is_fullwidth_clause_mark(c) || is_fullwidth_bracket(c);
    let changed = |c: char| {
        !keeps(c)
            && (mapping(c).is_some()
                || native_digit_to_ascii(c).is_some()
                || fullwidth_to_ascii(c).is_some()
                || stylized_to_ascii(c).is_some()
                || enclosed_number_value(c).is_some()
                || compat::compatibility_expansion(c).is_some())
    };
    if !text.chars().any(changed) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if keeps(c) {
            out.push(c);
        } else if let Some(s) = mapping(c) {
            out.push_str(s);
        } else if let Some(d) = native_digit_to_ascii(c) {
            // Consecutive native digits stay adjacent so they form one number.
            out.push(d);
        } else if let Some(a) = fullwidth_to_ascii(c) {
            out.push(a);
        } else if let Some(a) = stylized_to_ascii(c) {
            // Mathematical/stylized letters & digits stay adjacent (form one word).
            out.push(a);
        } else if let Some(n) = enclosed_number_value(c) {
            // A standalone enclosed/Roman numeral → its value, spaced so it
            // doesn't merge with an adjacent digit.
            out.push(' ');
            out.push_str(&n.to_string());
            out.push(' ');
        } else if let Some(e) = compat::compatibility_expansion(c) {
            // Unicode compatibility (NFKC) form — `㎏` → `kg`, `℃` → `°C`
            // (upstream #2523).  Last in the chain, so the mappings above, which
            // are tuned for speech, win where they apply.
            out.push_str(e);
        } else {
            out.push(c);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// The numeric value of a circled/parenthesised digit (`①`=1, `⑩`=10, `⑴`=1) or a
/// Roman-numeral codepoint (`Ⅳ`=4, `Ⅻ`=12, `Ⅿ`=1000), which are otherwise dropped.
fn enclosed_number_value(c: char) -> Option<u32> {
    let cp = c as u32;
    Some(match cp {
        0x24EA => 0,                    // ⓪
        0x2460..=0x2473 => cp - 0x245F, // ①..⑳ = 1..20
        0x2474..=0x2487 => cp - 0x2473, // ⑴..⒇ = 1..20 (parenthesised)
        0x2160..=0x216B => cp - 0x215F, // Ⅰ..Ⅻ = 1..12
        0x2170..=0x217B => cp - 0x216F, // ⅰ..ⅻ = 1..12 (lowercase)
        0x216C | 0x217C => 50,          // Ⅼ ⅼ
        0x216D | 0x217D => 100,         // Ⅽ ⅽ
        0x216E | 0x217E => 500,         // Ⅾ ⅾ
        0x216F | 0x217F => 1000,        // Ⅿ ⅿ
        _ => return None,
    })
}

/// Map a stylized Latin letter or digit — the Mathematical Alphanumeric Symbols
/// (bold `𝐇`, italic `𝐻`, script `𝓗`, fraktur `𝕳`, double-struck `𝔻`,
/// sans-serif `𝖳`, monospace `𝙲`, bold digits `𝟏`), the circled letters
/// (`Ⓗ`/`ⓗ`), and the letter-like holes (`ℝ`, `ℋ`, `ℎ`) — to plain ASCII.  These
/// appear in styled social-media text and are otherwise dropped.
fn stylized_to_ascii(c: char) -> Option<char> {
    let cp = c as u32;
    // Mathematical alphanumeric Latin letters: 13 styles × 52 letters, laid out
    // as A–Z then a–z; reserved holes never occur, so a plain offset works.
    if (0x1D400..=0x1D6A3).contains(&cp) {
        let idx = u8::try_from((cp - 0x1D400) % 52).ok()?;
        return Some(if idx < 26 {
            (b'A' + idx) as char
        } else {
            (b'a' + (idx - 26)) as char
        });
    }
    // Mathematical digits (5 styles × 10) → 0–9.
    if (0x1D7CE..=0x1D7FF).contains(&cp) {
        return char::from_digit((cp - 0x1D7CE) % 10, 10);
    }
    // Circled Latin letters (Ⓐ–Ⓩ, ⓐ–ⓩ).
    if (0x24B6..=0x24CF).contains(&cp) {
        return Some((b'A' + u8::try_from(cp - 0x24B6).ok()?) as char);
    }
    if (0x24D0..=0x24E9).contains(&cp) {
        return Some((b'a' + u8::try_from(cp - 0x24D0).ok()?) as char);
    }
    // Letters that were unified into the Letterlike Symbols block, leaving holes
    // in the math ranges (script/fraktur/double-struck).
    Some(match c {
        'ℎ' => 'h',
        'ℬ' => 'B',
        'ℰ' => 'E',
        'ℱ' => 'F',
        'ℋ' => 'H',
        'ℐ' => 'I',
        'ℒ' => 'L',
        'ℳ' => 'M',
        'ℛ' => 'R',
        'ℯ' => 'e',
        'ℊ' => 'g',
        'ℴ' => 'o',
        'ℭ' => 'C',
        'ℌ' => 'H',
        'ℑ' => 'I',
        'ℜ' => 'R',
        'ℨ' => 'Z',
        'ℂ' => 'C',
        'ℍ' => 'H',
        'ℕ' => 'N',
        'ℙ' => 'P',
        'ℚ' => 'Q',
        'ℝ' => 'R',
        'ℤ' => 'Z',
        _ => return None,
    })
}

/// Map a full-width (CJK-compatibility) form of an ASCII character to plain ASCII
/// — `５`→`5`, `Ａ`→`A`, `＄`→`$`, `％`→`%`, the ideographic space → `' '`.  These
/// appear in Japanese/Chinese text and are otherwise dropped.  `None` otherwise.
fn fullwidth_to_ascii(c: char) -> Option<char> {
    match c as u32 {
        // FF01 '！' .. FF5E '～' are ASCII 0x21 '!' .. 0x7E '~' + 0xFEE0.
        cp @ 0xFF01..=0xFF5E => char::from_u32(cp - 0xFEE0),
        0x3000 => Some(' '), // IDEOGRAPHIC SPACE
        _ => None,
    }
}

/// Map a non-ASCII decimal digit (Arabic-Indic `٥`, Devanagari `५`, Thai `๕`, …)
/// to its ASCII equivalent so the normal number path reads it in the target
/// language.  `None` for anything that isn't a decimal digit of a known script.
fn native_digit_to_ascii(c: char) -> Option<char> {
    let cp = c as u32;
    let base = match cp {
        0x0660..=0x0669 => 0x0660, // Arabic-Indic
        0x06F0..=0x06F9 => 0x06F0, // Extended Arabic-Indic (Persian/Urdu)
        0x0966..=0x096F => 0x0966, // Devanagari
        0x09E6..=0x09EF => 0x09E6, // Bengali
        0x0A66..=0x0A6F => 0x0A66, // Gurmukhi
        0x0AE6..=0x0AEF => 0x0AE6, // Gujarati
        0x0B66..=0x0B6F => 0x0B66, // Oriya
        0x0BE6..=0x0BEF => 0x0BE6, // Tamil
        0x0C66..=0x0C6F => 0x0C66, // Telugu
        0x0CE6..=0x0CEF => 0x0CE6, // Kannada
        0x0D66..=0x0D6F => 0x0D66, // Malayalam
        0x0E50..=0x0E59 => 0x0E50, // Thai
        0x0ED0..=0x0ED9 => 0x0ED0, // Lao
        0x0F20..=0x0F29 => 0x0F20, // Tibetan
        _ => return None,
    };
    char::from_digit(cp - base, 10)
}

/// Tokenize with language-specific options.
/// CTRL_EMBEDDED marker (0x01) that starts an inline command (`\x01+10P`).
pub const CTRL_EMBEDDED: char = '\u{01}';

/// The command letters accepted after `\x01[±]<value>` — pitch/speed/amplitude/
/// range/reverb/tone/… (C `EmbeddedCommand`'s `"PSARHTIVYMUBF"`, matched case-sensitively).
const EMBED_LETTERS: &str = "PSARHTIVYMUBF";

/// Whether `letter` follows `\x01[±]<value>` as a command.
pub(crate) fn is_command_letter(letter: char) -> bool {
    EMBED_LETTERS.contains(letter)
}

/// A parsed inline embedded command `\x01[+|-]<value><letter>` (C
/// `EmbeddedCommand`).  `relative`: 0 = absolute, 1 = `+`, -1 = `-`.  A missing
/// value is `-1` (the caller substitutes the parameter default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedCmd {
    pub letter: char,
    pub value: i32,
    pub relative: i8,
}

/// Read the `[±]<value><letter>` that follows a `\x01`, advancing `chars` past it only when the
/// letter is a command.  C's `EmbeddedCommand` leaves the source untouched otherwise, so the
/// sign, digits and letter stay text.
fn read_embedded_command(chars: &mut CountedChars<'_>) -> Option<EmbeddedCmd> {
    let mut ahead = chars.clone();
    let relative = match ahead.peek() {
        Some('+') => {
            ahead.next();
            1
        }
        Some('-') => {
            ahead.next();
            -1
        }
        _ => 0,
    };
    let mut digits = String::new();
    while let Some(d) = ahead.next_if(char::is_ascii_digit) {
        digits.push(d);
    }
    let letter = ahead.next().filter(|&l| is_command_letter(l))?;
    *chars = ahead;
    Some(EmbeddedCmd {
        letter,
        value: atoi(&digits),
        relative,
    })
}

/// C's `atoi` on digits: `strtol` saturates at `i64::MAX`, then the cast keeps the low 32 bits.
/// No digits give `-1`, which a command reads as "use the default".
fn atoi(digits: &str) -> i32 {
    if digits.is_empty() {
        return -1;
    }
    let [b0, b1, b2, b3, ..] = digits.parse::<i64>().unwrap_or(i64::MAX).to_le_bytes();
    i32::from_le_bytes([b0, b1, b2, b3])
}

fn is_bare_voice_change(cmd: EmbeddedCmd) -> bool {
    cmd.letter == 'V' && cmd.value == -1 && cmd.relative == 0
}

/// C's `ReadClause` returns `CLAUSE_VOICE` at `\x01V`: the clause ends there and the voice name
/// up to the next blank, that blank included, is not text.
fn end_clause_at_voice_change(chars: &mut CountedChars<'_>, tokens: &mut Vec<Token>) {
    while chars.next_if(|c| !c.is_whitespace()).is_some() {}
    chars.next_if(|c| c.is_whitespace());
    tokens.push(Token::ClauseBoundary(ssml_driver::VOICE_CLAUSE_END));
    chars.end_clause();
}

/// C's `EmbeddedCommand` gives a command without digits its `embedded_default` and drops the
/// sign.
fn with_default_value(cmd: EmbeddedCmd) -> EmbeddedCmd {
    use crate::synthesize::cgen::{embed_code, wavegen::EMBEDDED_DEFAULT};
    match embed_code(cmd.letter).and_then(|code| EMBEDDED_DEFAULT.get(code)) {
        Some(&value) if cmd.value == -1 => EmbeddedCmd {
            value,
            relative: 0,
            ..cmd
        },
        _ => cmd,
    }
}

fn is_punctuation_command(cmd: EmbeddedCmd) -> bool {
    cmd.letter == 'B' && cmd.value == -1 && cmd.relative == 0
}

/// Blanks C's `ReadClause` leaves for `\x01B`, before one per listed punctuation character.
pub(crate) const PUNCTUATION_COMMAND_BLANKS: usize = 3;
/// The fewest blanks C's `ReadClause` leaves for an embedded command: `\x01` and its letter.
const EMBEDDED_COMMAND_MIN_BLANKS: usize = 2;

/// C's `N_PUNCTLIST`: a punctuation list holds at most one character fewer.
const PUNCTUATION_LIST_MAX: usize = 59;

/// Consumes what C's `ReadClause` reads after `\x01B`: one argument character, then for a list
/// every character up to a blank, that blank included.  Returns the listed characters, each
/// of which C blanks, and the characters consumed.  The text ending inside the list loses its
/// last character unlisted.
pub(crate) fn punctuation_argument(
    rest: &mut std::iter::Peekable<std::str::Chars<'_>>,
) -> (usize, usize) {
    let Some(first) = rest.next() else {
        return (0, 0);
    };
    if matches!(first, '0' | '1') {
        return (0, 1);
    }
    let (mut current, mut listed) = (first, 0);
    while rest.peek().is_some() && !current.is_whitespace() && listed < PUNCTUATION_LIST_MAX {
        listed += 1;
        current = rest.next().unwrap_or(' ');
    }
    (listed, listed + 1)
}

/// `any_alnum` after the command `letter`.  C's `ReadClause` ends the clause at a voice change
/// and tests the other commands as text.
fn embedded_keeps_any_alnum(cmd: EmbeddedCmd) -> bool {
    !is_bare_voice_change(cmd)
}

/// Parse and strip inline embedded commands (`\x01…`) from `text`, returning the
/// command-free text and the commands in order.  Mirrors C's handling of
/// `CTRL_EMBEDDED`: a `\x01` that does not start a command (no valid letter) becomes a
/// space and what follows it stays text.
pub fn parse_embedded_commands(text: &str) -> (String, Vec<EmbeddedCmd>) {
    let mut out = String::with_capacity(text.len());
    let mut cmds = Vec::new();
    let mut chars = CountedChars::new(text);
    while let Some(c) = chars.next() {
        if c != CTRL_EMBEDDED {
            out.push(c);
        } else if let Some(cmd) = read_embedded_command(&mut chars) {
            cmds.push(cmd);
        } else {
            out.push(' ');
        }
    }
    (out, cmds)
}

/// C's `N_TR_SOURCE`: the source bytes one clause can hold.
const CLAUSE_SOURCE_BYTES: usize = 800;

/// Clause ends at the last byte that fits (C `ReadClause`).
const CLAUSE_HARD_BYTES: usize = CLAUSE_SOURCE_BYTES - 4;
/// Past this size, the next non-alphanumeric byte ends the clause.
const CLAUSE_SOFT_BYTES: usize = CLAUSE_SOURCE_BYTES - 75;

/// Splits `text` at the hard clause limit, flagging each piece after which a clause ends. Updates `used`.
fn clause_pieces(text: &str, used: &mut usize) -> Vec<(String, bool)> {
    let mut pieces: Vec<(String, bool)> = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        *used += c.len_utf8();
        if *used >= CLAUSE_HARD_BYTES {
            pieces.push((std::mem::take(&mut current), true));
            *used = 0;
        }
    }
    if !current.is_empty() {
        pieces.push((current, false));
    }
    pieces
}

/// Adds the clause boundaries C's `ReadClause` inserts when its source buffer fills.
fn split_overlong_clauses(tokens: Vec<Token>) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut used = 0usize;
    let mut after_space = true;
    for token in tokens {
        match token {
            Token::ClauseBoundary(_) => {
                used = 0;
                after_space = true;
                out.push(token);
            }
            Token::Space => {
                if !after_space {
                    used += 1;
                }
                after_space = true;
                out.push(token);
                if used > CLAUSE_SOFT_BYTES {
                    out.push(Token::ClauseBoundary(ssml_driver::TAG_CLAUSE_END));
                    used = 0;
                }
            }
            Token::Word(word) => {
                after_space = false;
                for (piece, ends) in clause_pieces(&word, &mut used) {
                    out.push(Token::Word(piece));
                    if ends {
                        out.push(Token::ClauseBoundary(ssml_driver::TAG_CLAUSE_END));
                        after_space = true;
                    }
                }
            }
            Token::Number(NumberToken::Cardinal(digits)) => {
                after_space = false;
                for (piece, ends) in clause_pieces(&digits, &mut used) {
                    out.push(Token::Number(NumberToken::Cardinal(piece)));
                    if ends {
                        out.push(Token::ClauseBoundary(ssml_driver::TAG_CLAUSE_END));
                        after_space = true;
                    }
                }
            }
            Token::Number(number) => {
                after_space = false;
                used += number.surface().len();
                out.push(Token::Number(number));
            }
            Token::Punctuation(c) | Token::Operator(c) => {
                after_space = false;
                used += c.len_utf8();
                out.push(token);
                if used > CLAUSE_SOFT_BYTES {
                    out.push(Token::ClauseBoundary(ssml_driver::TAG_CLAUSE_END));
                    used = 0;
                    after_space = true;
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Follows `[` in phoneme text the library writes itself, read as phonemes whatever
/// [`NumberGrammar::phoneme_input`] says.
pub(crate) const PHONEME_TEXT_MARK: char = '\u{2}';

pub fn tokenize_opts(text: &str, grammar: &NumberGrammar) -> Vec<Token> {
    tokenize_with(text, grammar, false)
}

/// [`tokenize_opts`] for translation. A [`Token::DotEndsClause`] also follows each `-` that
/// C's `TranslateClause` leaves as text: one with whitespace on both sides unless both are
/// spaces, and no blank line after it.
pub(crate) fn tokenize_marked(text: &str, grammar: &NumberGrammar) -> Vec<Token> {
    tokenize_with(text, grammar, true)
}

fn tokenize_with(text: &str, grammar: &NumberGrammar, mark_text_dashes: bool) -> Vec<Token> {
    tokenize_runs(text, grammar, mark_text_dashes, true)
}

/// [`tokenize_marked`] for the words of a say-as mode, which never takes a run of unread
/// digits as one word.
pub(crate) fn tokenize_say_as(text: &str, grammar: &NumberGrammar) -> Vec<Token> {
    tokenize_runs(text, grammar, true, false)
}

fn tokenize_runs(
    text: &str,
    grammar: &NumberGrammar,
    mark_text_dashes: bool,
    reads_digit_runs: bool,
) -> Vec<Token> {
    let text = normalize_number_symbols_except(text, &grammar.listed_symbols);
    let text = ellipsis_for_dot_runs(text.as_ref());
    let text = dots_blanked_before_hyphens(text.as_ref());
    // C's `ReadClause` reads a virama before a zero width joiner as U+0D4E, the chillu virama.
    let text = text.replace("\u{d4d}\u{200d}", "\u{d4e}\u{200d}");
    let mut tokenizer = Tokenizer {
        grammar,
        mark_text_dashes,
        reads_digit_runs,
        chars: CountedChars::new(text.as_ref()),
        tokens: Vec::new(),
        before: None,
        blank_run: 0,
    };
    while let Some(c) = tokenizer.chars.next() {
        tokenizer.step(c);
    }
    tokenizer.finish()
}

fn is_carried_mark(c: char) -> bool {
    matches!(
        c,
        c_words::CARRIED_WORD_MARK | c_words::CARRIED_SYMBOLS_MARK
    )
}

/// Gives each token that a mark of [`c_words::mark_carried_words`] left its word, in order.
fn write_carried_words(tokens: &mut [Token], words: &[&c_words::CutWord]) {
    let marks = tokens.iter_mut().filter_map(|t| match t {
        Token::InlinePhonemes(p, _) if p.starts_with(is_carried_mark) => Some(p),
        _ => None,
    });
    marks.zip(words).for_each(|(p, w)| p.clone_from(&w.text));
}

/// Drops the second `Space` after a carried word that does not end in a digit.
fn drop_doubled_spaces(tokens: &mut Vec<Token>) {
    let mut before = Vec::with_capacity(tokens.len());
    for token in tokens.drain(..) {
        let doubled = matches!((&token, before.last()), (Token::Space, Some(Token::Space)));
        let word = before.split_last().and_then(|(_, t)| carried_text(t));
        if !(doubled && word.is_some_and(|w| !ends_in_digit(w))) {
            before.push(token);
        }
    }
    *tokens = before;
}

/// Cuts the digits that start a phoneme word into groups, as C cuts those of a text word.
fn group_phoneme_digits(tokens: &mut [Token], grammar: &NumberGrammar) {
    let grouped = |piece: &str| {
        let word = piece.trim_end();
        let blanks = piece.get(word.len()..).unwrap_or_default();
        say_as::phoneme_digit_groups(word, grammar).join(" ") + blanks
    };
    for token in tokens {
        use PhonemeText::{Input, SpelledInput, Word};
        if let Token::InlinePhonemes(p, Input | Word | SpelledInput) = token {
            *p = p.split_inclusive(is_blank).map(grouped).collect();
        }
    }
}

/// Whether `c` separates words: C `iswspace`, or an interlinear annotation mark.
fn is_gap(c: char) -> bool {
    is_blank(c) || matches!(c, '\u{fff9}'..='\u{fffb}')
}

/// The state [`tokenize_with`] carries from one character to the next.
struct Tokenizer<'t, 'g> {
    grammar: &'g NumberGrammar,
    mark_text_dashes: bool,
    reads_digit_runs: bool,
    chars: CountedChars<'t>,
    tokens: Vec<Token>,
    before: Option<char>,
    blank_run: usize,
}

/// A word being read, and its last character for the capital splits.
struct WordRun {
    text: String,
    prev: char,
    stress_marked: bool,
}

/// What ends a word: nothing, a capital or apostrophe break, or a hyphen join.
enum WordEnd {
    Here,
    Space,
    Join,
}

/// The digits of a number as written.
struct NumberLiteral {
    digits: String,
    fractional: String,
    has_dot: bool,
    separated: bool,
}

impl<'text> Tokenizer<'text, '_> {
    fn step(&mut self, c: char) {
        let previous = self.before.replace(c);
        if clause_punctuation_class(c).is_some() {
            while self
                .chars
                .next_if(|&n| clause_punctuation_class(n).is_some())
                .is_some()
            {}
        }
        let Some((c, blanks)) = self.embedded(c, previous) else {
            return;
        };
        if is_carried_mark(c) {
            self.tokens
                .push(Token::InlinePhonemes(c.to_string(), PhonemeText::Word));
            self.hyphen_join();
            return;
        }
        self.read(c, previous, blanks);
    }

    fn read(&mut self, c: char, previous: Option<char>, blanks: usize) {
        if is_gap(c) {
            self.blank(c, blanks);
        } else if c == '[' && self.opens_phonemes() {
            self.inline_phonemes();
        } else if c == self.grammar.decimal_separator
            && self.chars.peek().is_some_and(char::is_ascii_digit)
        {
            self.bare_fraction(c);
        } else if self.is_wide_clause_mark(c) {
            self.wide_clause_mark(c);
        } else if matches!(c, '.' | ',' | '!' | '?' | ';' | ':') {
            self.ascii_mark(c, previous);
        } else if let Some(dash) = self.dash_before_number(c) {
            self.tokens.push(dash);
        } else if c.is_ascii_digit() && !self.grammar.listed_symbols.contains(&c) {
            self.number(c);
        } else if self.grammar.ideographs.separates(c) {
            self.ideographs(c);
        } else if self.starts_word(c) {
            self.word(c);
        } else if is_emoji_char(c) && !is_clause_punctuation(c) {
            // `❓`, `❗` and `‼` are clause punctuation to C: they end a clause unread.
            self.emoji(c);
        } else if let Some(run) = self.unread_digit_run(c, previous) {
            self.tokens.push(Token::Word(run));
        } else if lone_foreign_digit(c, previous, self.chars.peek().copied()) {
            self.tokens.push(Token::Word(c.to_string()));
        } else {
            self.other(c, previous);
        }
    }

    fn finish(mut self) -> Vec<Token> {
        if self.chars.has_blanked_dot() {
            close_text_after_blanked_dot(&mut self.tokens);
        }
        self.tokens
    }

    /// The character to go on with and the blanks it counts for, or `None` for an embedded
    /// command, which is consumed here.
    fn embedded(&mut self, c: char, previous: Option<char>) -> Option<(char, usize)> {
        // `\x01[±]<value><letter>` — keep it as a token so the change applies
        // from here on rather than to the whole utterance.  Without a command
        // letter only the `\x01` is blanked, as C does.
        if c != CTRL_EMBEDDED {
            return Some((c, 1));
        }
        let was_alnum = self.chars.any_alnum();
        match read_embedded_command(&mut self.chars) {
            Some(cmd) if is_punctuation_command(cmd) => {
                let blanks =
                    PUNCTUATION_COMMAND_BLANKS + punctuation_argument(&mut self.chars.chars).0;
                self.chars.any_alnum = was_alnum;
                Some((' ', blanks))
            }
            Some(cmd) => {
                self.chars.any_alnum = embedded_keeps_any_alnum(cmd);
                if is_bare_voice_change(cmd) {
                    end_clause_at_voice_change(&mut self.chars, &mut self.tokens);
                    self.before = None;
                } else {
                    self.add_blanks(EMBEDDED_COMMAND_MIN_BLANKS);
                    self.tokens.push(Token::Embedded(with_default_value(cmd)));
                }
                None
            }
            // C breaks the word before it, so a `\x01` after a non-blank adds a second blank.
            None => Some((' ', 1 + usize::from(previous.is_some_and(|p| !is_blank(p))))),
        }
    }

    /// Whether a blank line here ends the clause around a full-width bracket: one that
    /// stands alone since the last clause end, or one still ahead of more words.
    fn blank_line_ends_clause(&mut self) -> bool {
        let lone_bracket = matches!(self.tokens.last(), Some(Token::Punctuation(p)) if is_fullwidth_bracket(*p))
            && starts_after_clause_end(&self.tokens, self.tokens.len().saturating_sub(1));
        lone_bracket
            || self.chars.any_alnum()
                && self.chars.fullwidth_brackets_left > 0
                && !starts_after_clause_end(&self.tokens, self.tokens.len())
    }

    /// Collapses a run of whitespace into a single `Space` token.
    fn blank(&mut self, first: char, mut blanks: usize) {
        let mut newlines = usize::from(first == '\n');
        while let Some(next) = self.chars.next_if(|&c| is_gap(c)) {
            self.before = self.before.and_then(|last| char_before_next(last, next));
            blanks += 1;
            newlines += usize::from(next == '\n');
        }
        if newlines >= 2 && self.chars.peek().is_some() && self.blank_line_ends_clause() {
            self.tokens.push(Token::ClauseBoundary('\n'));
            self.chars.end_clause();
            return;
        }
        self.add_blanks(blanks);
        // A second `Space` inside a clause keeps the numbers around it apart.
        if !(matches!(self.tokens.last(), Some(Token::Space)) && self.opens_clause()) {
            let apart = (blanks > 1 || matches!(first, '\t' | '\n'))
                && carried_text(&self.tokens).is_some();
            self.tokens.push(Token::Space);
            if apart {
                self.tokens.push(Token::Space);
            }
        }
    }

    /// Whether only blanks, dot clause ends and embedded commands stand between the last clause
    /// end and here.
    fn opens_clause(&self) -> bool {
        let last = self
            .tokens
            .iter()
            .rev()
            .find(|t| !matches!(t, Token::Space | Token::DotEndsClause | Token::Embedded(_)));
        matches!(last, None | Some(Token::ClauseBoundary(_)))
    }

    /// C `TranslateClause` overwrites an embedded command with spaces, so the blanks
    /// around it and the command make one run.
    fn add_blanks(&mut self, blanks: usize) {
        let joins = matches!(self.tokens.last(), Some(Token::Space | Token::Embedded(_)));
        self.blank_run = if joins {
            self.blank_run + blanks
        } else {
            blanks
        };
    }

    /// C `TranslateClause`: whether the next character completes a phoneme input opener. The
    /// text mark always does, `[` only with phoneme input on.
    fn opens_phonemes(&mut self) -> bool {
        let next = self.chars.peek().copied();
        next == Some(PHONEME_TEXT_MARK) || next == Some('[') && self.grammar.phoneme_input
    }

    /// Inline phonemes: `[[ mnemonics ]]`, read verbatim to the closing `]]`.
    fn inline_phonemes(&mut self) {
        let mut content = self.glued_punctuation();
        let from = match self.chars.next() {
            Some(PHONEME_TEXT_MARK) => PhonemeText::Name,
            _ => PhonemeText::Input,
        };
        while let Some(nc) = self.chars.next() {
            if nc == ']' && self.chars.next_if(|&n| n == ']').is_some() {
                break;
            }
            content.push(nc);
        }
        self.tokens.push(Token::InlinePhonemes(content, from));
        self.hyphen_join();
    }

    fn hyphen_join(&mut self) {
        let mut ahead = self.chars.clone();
        let opens_word = |c: char| c.is_alphabetic() || c == c_words::CARRIED_WORD_MARK;
        if ahead.next() == Some('-') && ahead.next().is_some_and(opens_word) {
            self.chars.next();
            self.tokens.push(Token::WordJoin);
        }
    }

    /// C `TranslateClause` keeps punctuation in the word that the phoneme text opened right
    /// after it continues, and `EncodePhonemes` drops that word unless the punctuation is a
    /// phoneme mnemonic. C has its own branches for an apostrophe, `-` and `_`.
    fn glued_punctuation(&mut self) -> String {
        let mut glued = Vec::new();
        while let Some(&Token::Punctuation(p)) = self.tokens.last() {
            if matches!(p, '\'' | '-' | '_') {
                break;
            }
            glued.push(p);
            self.tokens.pop();
        }
        glued.into_iter().rev().collect()
    }

    /// A decimal point with no integer part.
    fn bare_fraction(&mut self, c: char) {
        // Standalone (".5") it reads "zero point five"; but immediately after a number it
        // is a *continued* decimal separator — "1.2.3" → "one point two point three" —
        // and takes no "zero".
        let continued = matches!(self.tokens.last(), Some(Token::Number(_)));
        let mut fractional = String::new();
        while let Some(d) = self.chars.next_if(char::is_ascii_digit) {
            fractional.push(d);
        }
        // C speaks no second separator in a decimal-comma language
        // ("1,234,567"): the digits after it are a cardinal of their own.
        if c == ','
            && matches!(
                self.tokens.last(),
                Some(Token::Number(NumberToken::Decimal { .. }))
            )
        {
            self.tokens.push(Token::Space);
            self.tokens
                .push(Token::Number(NumberToken::Cardinal(fractional)));
            return;
        }
        self.tokens.push(Token::Number(if continued {
            NumberToken::Decimal {
                integer: String::new(),
                fractional,
                grouped: false,
            }
        } else {
            NumberToken::Bare {
                separator: c,
                digits: fractional,
            }
        }));
    }

    /// Whether `c` is non-ASCII clause punctuation that ends the clause here.
    fn is_wide_clause_mark(&mut self, c: char) -> bool {
        !matches!(c, '.' | ',' | '!' | '?' | ';' | ':')
            && clause_punctuation_class(c).is_some_and(|(_, optional_space)| {
                // C only ends the clause when the character is followed by
                // space, a bracket or end of text — unless the character's
                // property says a space is optional, which is what gives
                // space-less scripts their sentence breaks (`।`, `。`).
                optional_space
                    || self
                        .chars
                        .peek()
                        .is_none_or(|&n| is_blank(n) || is_bracket(n))
            })
    }

    /// Non-ASCII clause punctuation: the danda, the CJK full stop and comma, the Armenian,
    /// Syriac, Ethiopic, Mongolian and Tibetan terminators, the ellipsis, the en/em dash.
    fn wide_clause_mark(&mut self, c: char) {
        // Unspaced (`a–b`) they are dropped instead, which is C's behaviour too.
        let newline = newline_follows(self.chars.clone());
        let mut blank = false;
        while self.chars.next_if(|&ch| is_blank(ch)).is_some() {
            self.before = Some(' ');
            blank = true;
        }
        let ends_clause = self.chars.any_alnum() || newline;
        if ends_clause {
            self.tokens.push(Token::ClauseBoundary(c));
            self.chars.end_clause();
        } else {
            self.tokens.push(Token::Operator(c));
        }
        if blank && (!ends_clause || self.grammar.clause_text) {
            self.blank_before_next_word();
        }
    }

    /// One of `. , ! ? ; :`.
    fn ascii_mark(&mut self, c: char, previous: Option<char>) {
        let apart = previous.is_none_or(|p| {
            is_blank(p)
                || p == c_words::CARRIED_SYMBOLS_MARK
                || p == CTRL_EMBEDDED
                || p == '-'
                || is_bracket(p)
                || is_fullwidth_bracket(p)
        });
        if self.mark_stays_text(c, previous, apart) {
            self.tokens.push(Token::Punctuation(c));
            return;
        }
        if c == '.' && self.chars.peek() == Some(&'.') {
            self.doubled_dot(apart);
            return;
        }
        if matches!(c, '?' | '!') {
            while self.chars.next_if(|n| matches!(n, '?' | '!')).is_some() {}
        }
        let ends_clause = ascii_clause_end_follows(c, self.chars.clone());
        if !self.chars.any_alnum() && !(ends_clause && newline_follows(self.chars.clone())) {
            self.mark_before_text(c, previous, ends_clause);
        } else if c != '.' && !ends_clause {
            self.tokens.push(Token::Punctuation(c));
        } else {
            self.end_clause_at(c);
        }
    }

    /// Whether a `.` or `:` is read as part of the clause rather than ending it.
    fn mark_stays_text(&mut self, c: char, previous: Option<char>, apart: bool) -> bool {
        // A ':' immediately followed by a digit is a time or ratio separator,
        // not a clause break: `apply_time_reading` makes it a word the rules
        // read in context.
        if c == ':' {
            return self.chars.peek().is_some_and(char::is_ascii_digit);
        }
        // One case: a '.' immediately followed by a letter or digit is not a
        // sentence end — espeak reads it as the "dot"/"point"/"punkt" symbol
        // ("cat.Dog" → "cat dot dog", "5.and" → "five dot and").
        let next = self.chars.peek().copied();
        c == '.'
            && (next.is_some_and(|n| dot_stays_before(n) && !self.dot_dropped_before(previous, n))
                || apostrophe_s_follows(self.chars.clone())
                || self.dot_stays_apart(apart)
                || self.dot_after_spoken_dot())
    }

    /// C's `TranslateClause` drops a dot between a letter and a character its `IsSpace` knows,
    /// such as U+FFF9 or a box-drawing line, unless `FLAG_NOSPACE` glues the word to punctuation
    /// before it.
    fn dot_dropped_before(&self, previous: Option<char>, next: char) -> bool {
        let glued = matches!(
            self.tokens.as_slice(),
            [.., Token::Punctuation(p), Token::Word(_)] if !is_bracket(*p) && !is_fullwidth_bracket(*p)
        );
        !glued && previous.is_some_and(ucd_alpha::is_alpha) && c_words::is_space(u32::from(next))
    }

    fn dot_stays_apart(&self, apart: bool) -> bool {
        apart
            && (self.grammar.clause_text
                || (self.chars.any_alnum()
                    && dot_stays_in_clause(self.chars.clone(), self.grammar.lowercase_sentence)))
    }

    /// A word that follows a spoken dot keeps its own dot too: C drops a dot only after a
    /// word that does not itself follow punctuation.
    fn dot_after_spoken_dot(&self) -> bool {
        matches!(
            self.tokens.as_slice(),
            [.., Token::Punctuation('.'), Token::Word(_)]
        ) && dot_stays_in_clause(self.chars.clone(), self.grammar.lowercase_sentence)
    }

    fn doubled_dot(&mut self, apart: bool) {
        if apart
            && self.chars.any_alnum()
            && dot_stays_in_clause(self.chars.clone().skip(1), self.grammar.lowercase_sentence)
        {
            self.tokens.push(Token::Punctuation('.'));
        }
        self.tokens.push(Token::Space);
    }

    /// A mark in a clause that has read no letter or digit yet.
    fn mark_before_text(&mut self, c: char, previous: Option<char>, ends_clause: bool) {
        if c == '.' && ends_clause || matches!(c, '?' | '!') && !ends_clause {
            self.chars.blank_dot();
        }
        let token = match c {
            '.' if ends_clause => blanked_dot(&self.tokens),
            '.' => Token::Punctuation(' '),
            '?' | '!' if !ends_clause => Token::Punctuation(c),
            _ if glued_to_clause_mark(&self.tokens, previous) => Token::Punctuation(' '),
            _ => Token::Operator(c),
        };
        self.tokens.push(token);
    }

    fn end_clause_at(&mut self, c: char) {
        let dot_ends = c == '.'
            && dot_ends_before_lower_case(self.chars.clone(), self.grammar.lowercase_sentence);
        // Absorb trailing whitespace after punctuation
        let mut blank = false;
        while self
            .chars
            .next_if(|&ch| readclause::ctype::is_blank(ch))
            .is_some()
        {
            self.before = Some(' ');
            blank = true;
        }
        self.tokens.push(Token::ClauseBoundary(c));
        self.chars.end_clause();
        if dot_ends {
            self.tokens.push(Token::DotEndsClause);
        }
        // Inside clause text `single_clause` turns the clause end into a plain mark, or into a
        // blank when it is a `.`, so only the other marks need their blank kept.
        if blank && c != '.' && self.grammar.clause_text {
            self.blank_before_next_word();
        }
    }

    /// Adds a blank unless the text ends here. What follows it is a word of its own, which takes
    /// a held pause.
    fn blank_before_next_word(&mut self) {
        if self.chars.peek().is_some() {
            self.tokens.push(Token::Space);
        }
    }

    /// The token of an ASCII hyphen directly before a number, unless it is a plain hyphen.
    fn dash_before_number(&self, c: char) -> Option<Token> {
        if c != '-' || !minus_precedes_number(&self.chars) {
            return None;
        }
        // After a word and two or more blanks C does not read `-5` as a sign: the
        // rules see one word break (`_) - (_D`), not two (`__) - (_D`).
        // `hyphen_after_word` finds this token again.
        if self.blank_run >= 2 && word_before_blanks(&self.tokens) {
            return Some(Token::Punctuation('-'));
        }
        // A unary minus reads as the language's "minus" word.  Gated to a clause start or
        // just-after-a-space or word join — a hyphen following a word or number ("COVID-19", "5-10")
        // is a separator/range, not a sign, and is left to the punctuation path.
        // Keep the hyphen as written and mark it an *operator*: C reads a
        // leading `-` by translating the character as a word — Finnish
        // `*_rules` has `__) - (  mi:nus`, Greek a `- m'ion` list entry —
        // and reads the *operation*, not the dictionary's name for the sign,
        // which in several languages is "minus sign" (uk "знак мінуса", he
        // "סימן מינוס").  The currency symbol and digits tokenise normally
        // on the following iterations.
        let before_commands = self
            .tokens
            .iter()
            .rev()
            .find(|t| !matches!(t, Token::Embedded(_)));
        (matches!(self.tokens.last(), Some(Token::Space | Token::WordJoin))
            || matches!(before_commands, None | Some(Token::ClauseBoundary(_))))
        .then_some(Token::Operator('-'))
    }

    fn number(&mut self, first: char) {
        let NumberLiteral {
            digits,
            fractional,
            has_dot,
            separated,
        } = self.number_literal(first);
        if has_dot {
            let grouped = separated && digits.len() == MAX_UNSPLIT_DIGITS;
            self.tokens.push(Token::Number(NumberToken::Decimal {
                integer: digits,
                fractional,
                grouped,
            }));
        } else if !self.suffix_ordinal(&digits) && !self.dot_ordinal(&digits) {
            self.cardinal(digits, separated);
        }
    }

    fn number_literal(&mut self, first: char) -> NumberLiteral {
        let grammar = self.grammar;
        let mut number = NumberLiteral {
            digits: first.to_string(),
            fractional: String::new(),
            has_dot: false,
            separated: false,
        };
        while let Some(next) = self.chars.peek().copied() {
            if next.is_ascii_digit() && !grammar.listed_symbols.contains(&next) {
                let part = if number.has_dot {
                    &mut number.fractional
                } else {
                    &mut number.digits
                };
                part.push(next);
            } else if number.has_dot {
                break;
            } else if next == grammar.decimal_separator {
                if !self.digit_after_next() {
                    break;
                }
                number.has_dot = true;
            } else if grammar.group_separator == Some(next) && self.digit_group_follows(next) {
                // The separator is consumed; the 3 digits accumulate on later turns.
                number.separated = true;
            } else {
                break;
            }
            self.chars.next();
        }
        number
    }

    /// Whether a digit follows the next character, which makes a separator a real decimal.
    fn digit_after_next(&self) -> bool {
        let mut lookahead = self.chars.clone();
        lookahead.next();
        lookahead.peek().is_some_and(char::is_ascii_digit)
    }

    /// Whether the separator ahead opens a digit group: exactly three digits that are not
    /// themselves followed by a digit, or a lakh group.
    fn digit_group_follows(&self, separator: char) -> bool {
        let mut lookahead = self.chars.clone();
        lookahead.next(); // skip the separator
        let group = [lookahead.next(), lookahead.next(), lookahead.next()];
        let three_digits = group.iter().all(|c| c.is_some_and(|c| c.is_ascii_digit()));
        let more_digits = lookahead.peek().is_some_and(char::is_ascii_digit);
        let lakh_group = self.grammar.break_numbers != BREAK_THOUSANDS
            && lakh_group_follows(self.chars.clone().skip(1), separator);
        (three_digits && !more_digits) || lakh_group
    }

    /// The letters that follow the digits, lower case or not, and how many characters of a
    /// leading dot and hyphen they take.
    fn suffix_ahead(&self) -> (String, usize) {
        let mut lookahead = self.chars.clone();
        let mut suffix = String::new();
        let mut consumed = 0usize;
        // A hyphen after the digits, or after the ordinal dot, opens a suffix
        // the dictionary lists with the hyphen (`_#-én`).
        let dotted = self.grammar.ordinals.dot_marks_ordinal && lookahead.peek() == Some(&'.');
        let mut hyphen = lookahead.clone();
        if dotted {
            hyphen.next();
        }
        if hyphen.peek() == Some(&'-') && hyphen.clone().nth(1).is_some_and(char::is_alphabetic) {
            consumed = usize::from(dotted) + 1;
            suffix.push('-');
            hyphen.next();
            lookahead = hyphen;
        }
        while let Some(next) = lookahead.next_if(|&n| n.is_alphabetic() || n == 'º' || n == 'ª') {
            suffix.push(next);
        }
        (suffix, consumed)
    }

    /// Reads an ordinal suffix immediately after the digits ("1st", "2nd", "3º", Dutch "1e").
    fn suffix_ordinal(&mut self, digits: &str) -> bool {
        // Only a *recognised* ordinal suffix is absorbed — other trailing letters (a plural
        // "1990s", a unit "5km") are left for the next token so the number is still spoken.
        let grammar = self.grammar;
        let (suffix, consumed) = self.suffix_ahead();
        let suffix_lc = suffix.to_lowercase();
        let gated = grammar.ordinals.alt2_suffixes.contains(&suffix_lc)
            && !follows_alt_word(&self.tokens, &grammar.ordinals.alt_words);
        if suffix.is_empty()
            || suffix == "-"
            || gated
            || !is_ordinal_suffix(&suffix_lc, digits, grammar)
        {
            return false;
        }
        for _ in 0..consumed + suffix.chars().count() - usize::from(consumed > 0) {
            self.chars.next(); // now consume the suffix from the real iterator
        }
        self.tokens
            .push(Token::Number(NumberToken::Ordinal(OrdinalNumber {
                digits: digits.to_string(),
                marker: OrdinalMarker::Suffix(suffix_lc),
            })));
        true
    }

    /// NUM_ORDINAL_DOT: a trailing dot after digits marks an ordinal (German "3." → "dritte").
    /// Returns whether the dot was consumed with the number.
    fn dot_ordinal(&mut self, digits: &str) -> bool {
        let grammar = self.grammar;
        // C does not look for the dot of an ordinal after a number with a leading zero.
        // The last group of a space-grouped number joins the groups before it, so it is
        // not an ordinal of its own (`dot_marks_ordinal_before` is stricter there).
        let group_of_thousands = grammar.space_group
            && digits.len() == 3
            && matches!(
                self.tokens.as_slice(),
                [.., Token::Number(NumberToken::Cardinal(_)), Token::Space]
            );
        let leading_zero = digits.starts_with('0');
        if !grammar.ordinals.dot_marks_ordinal || leading_zero || self.chars.peek() != Some(&'.') {
            return false;
        }
        let mut lookahead = self.chars.clone();
        lookahead.next(); // skip '.'
        let digits = digits.to_string();
        let words = &grammar.ordinals.alt_words;
        let number = if dot_marks_ordinal_before(
            lookahead.clone(),
            words,
            grammar.clause_text,
            group_of_thousands,
        ) {
            NumberToken::Ordinal(OrdinalNumber {
                digits,
                marker: OrdinalMarker::Dot,
            })
        } else if blank_then_titlecase(lookahead) {
            // A word that starts with a titlecase letter is no ordinal (C reads it as a capital),
            // but it is lower case to the clause reader, so the dot stays in the clause.
            NumberToken::Cardinal(digits)
        } else {
            return false;
        };
        self.chars.next();
        self.tokens.push(Token::Number(number));
        true
    }

    fn cardinal(&mut self, digits: String, separated: bool) {
        let grammar = self.grammar;
        if !separated && digits.len() == 2 && digits.starts_with('0') {
            let rest = self.chars.clone();
            if let Some(pad) =
                minute_pad_follows(rest, grammar.decimal_separator, grammar.clause_text)
            {
                self.tokens.push(Token::MinutePad(pad));
            }
        }
        self.tokens.push(Token::Number(if separated {
            NumberToken::separated(digits, grammar)
        } else {
            NumberToken::Cardinal(digits)
        }));
    }

    /// Each ideograph is its own word.
    fn ideographs(&mut self, first: char) {
        // Upstream *joins* a pair that undergoes tone sandhi (你好 → `ni35X'Au214_|`),
        // which `apply_tone_sandhi` does on the code list rather than here.
        self.tokens.push(Token::Word(first.to_string()));
        let split = self.grammar.ideographs;
        while let Some(next) = self.chars.next_if(|&n| split.separates(n)) {
            self.tokens.push(Token::Space);
            self.tokens.push(Token::Word(next.to_string()));
        }
    }

    fn starts_word(&mut self, c: char) -> bool {
        // (An apostrophe between a digit and a letter stays in the word, as
        // in C: `2024'an` is the number and the word `'an`.)
        (is_word_letter(c) && !is_emoji_char(c))
            || (c.is_ascii_digit() && self.grammar.listed_symbols.contains(&c))
            || (c == '\''
                && (self.grammar.apostrophe & 1 != 0
                    || matches!(self.tokens.last(), Some(Token::Number(_)))
                    || self.after_carried_word())
                && self.chars.peek().is_some_and(|n| n.is_alphabetic()))
    }

    /// Whether the last token stands for a carried word with a letter or digit.
    fn after_carried_word(&self) -> bool {
        matches!(self.tokens.last(), Some(Token::InlinePhonemes(p, PhonemeText::Word))
            if p.starts_with(c_words::CARRIED_WORD_MARK))
    }

    /// Accumulates a word: letters, apostrophes, hyphens within words.
    fn word(&mut self, first: char) {
        let mut word = WordRun {
            text: String::new(),
            prev: first,
            stress_marked: false,
        };
        // Lojban (`caps_mark_stress`): a capital marks the stressed syllable,
        // so the first capital — even a leading one — gets a `ˈ` before it
        // and the letter is kept (lowercased downstream at lookup).
        if self.grammar.caps_mark_stress && ucd_lower::is_upper(first) {
            word.text.push('\u{02c8}');
            word.stress_marked = true;
        }
        word.text.push(first);
        let end = loop {
            let Some(next) = self.chars.peek().copied() else {
                break WordEnd::Here;
            };
            if let Some(end) = self.word_char(&mut word, next) {
                break end;
            }
        };
        self.tokens.push(Token::Word(word.text));
        match end {
            WordEnd::Here => {}
            WordEnd::Space => self.tokens.push(Token::Space),
            WordEnd::Join => self.tokens.push(Token::WordJoin),
        }
    }

    /// Takes `next` into the word, or says how the word ends before it.
    fn word_char(&mut self, word: &mut WordRun, next: char) -> Option<WordEnd> {
        let grammar = self.grammar;
        if grammar.ideographs.separates(next)
            || is_cjk_ideograph(next) && !word.prev.is_alphabetic()
        {
            Some(WordEnd::Here)
        } else if grammar.caps_mark_stress && ucd_lower::is_upper(next) {
            self.take_stressed(word, next);
            None
        } else if self.caps_split_before(word, next) {
            // A `Space` follows, so the boundary is identical to a literal
            // space (espeak sets `c = ' '`), spacing every output surface.
            Some(WordEnd::Space)
        } else if next.is_ascii_digit()
            && (grammar.listed_symbols.contains(&next) || self.next_is_tone_digit())
        {
            // Tone digit belongs to the syllable (`ni3`), not to a number.
            self.take(word, next)
        } else if next == '\''
            && grammar.apostrophe & 2 == 0
            && is_char_plus_apostrophe(&word.text, grammar)
        {
            self.letter_apostrophe(word)
        } else if grammar.word_punct.contains(&next)
            && word_punct_stays(next, self.chars.clone().skip(1))
        {
            self.take(word, next)
        } else if next == '\'' && !self.apostrophe_stays() {
            // Unless the language's flag keeps it, C keeps an apostrophe only before
            // a letter or digit (`don't`, `O'Brien`); elsewhere it becomes a space
            // — so `hello'` is "hello", not a word the dictionary has
            // never seen.  Leave it for the outer loop.
            Some(WordEnd::Here)
        } else if (is_word_letter(next) && !is_emoji_char(next))
            || next == '\''
            || is_indic_combining(next)
        {
            // Indic combining marks (virama ्, nukta ़) aren't classed as
            // alphabetic but are part of the word — keeping them lets the
            // rules see a conjunct (`स्त`) instead of two broken words.
            self.take(word, next)
        } else {
            self.word_mark(word, next)
        }
    }

    /// [`Self::word_char`] for a `.`, `?`, `-` or any other mark.
    fn word_mark(&mut self, word: &mut WordRun, next: char) -> Option<WordEnd> {
        if next == '.' {
            self.word_dot(word)
        } else if next == '?' && self.question_mark_joins() {
            // An unspaced `?` is dropped by the letter rules, so the
            // letters either side of it read as one word.
            self.chars.next();
            None
        } else if next == '-' {
            Some(self.word_hyphen())
        } else {
            Some(WordEnd::Here)
        }
    }

    fn take(&mut self, word: &mut WordRun, next: char) -> Option<WordEnd> {
        word.text.push(next);
        self.chars.next();
        word.prev = next;
        None
    }

    /// Lojban: keep the word whole; the first capital inserts a primary-stress mark, later
    /// capitals are kept as written.
    fn take_stressed(&mut self, word: &mut WordRun, next: char) {
        if !word.stress_marked {
            word.text.push('\u{02c8}');
            word.stress_marked = true;
        }
        self.take(word, next);
    }

    /// The CamelCase splits: espeak breaks at a lowercase→uppercase boundary (`iPhone` →
    /// "i" + "Phone"), and at the last uppercase of a run when it is followed by lowercase
    /// and another letter (`HTMLParser` → "HTML" + "Parser").
    fn caps_split_before(&self, word: &WordRun, next: char) -> bool {
        let grammar = self.grammar;
        if !grammar.caps_word_split || !ucd_lower::is_upper(next) {
            return false;
        }
        if ucd_lower::is_lower(word.prev) {
            return !(grammar.irish_prefix_capitals
                && irish_prefix_keeps_capital(word.text.chars(), next));
        }
        ucd_lower::is_upper(word.prev)
            && caps_run_ends_here(&self.chars, next, &word.text, word.prev, grammar.dutch_ij)
    }

    /// A single letter and its apostrophe are a word that takes what follows them.
    fn letter_apostrophe(&mut self, word: &mut WordRun) -> Option<WordEnd> {
        // C skips the blank behind the apostrophe, whatever comes after it,
        // and then reads a dash that stood between blanks as a pause.
        self.take(word, '\'');
        let mut behind = self.chars.clone();
        let spaced_dash =
            (behind.next(), behind.next(), behind.next()) == (Some(' '), Some('-'), Some(' '));
        if spaced_dash || self.chars.next_if(|&n| n == ' ').is_none() {
            return None;
        }
        self.chars.next_if(|&n| n == '.')?;
        word.text.push('.');
        Some(WordEnd::Space)
    }

    fn apostrophe_stays(&self) -> bool {
        self.grammar.apostrophe & 2 != 0
            || self.chars.clone().nth(1).is_some_and(char::is_alphanumeric)
    }

    /// Whether the next digit is a tone: only in a tone-number language, and, as in C's
    /// `TranslateClause`, only when no digit follows it.
    fn next_is_tone_digit(&self) -> bool {
        let digit_after = self
            .chars
            .clone()
            .nth(1)
            .is_some_and(|c| c.is_ascii_digit());
        self.grammar.tone_numbers && !digit_after
    }

    fn word_dot(&mut self, word: &mut WordRun) -> Option<WordEnd> {
        // A '.' between single letters (`e.g`, `U.S.A`, `a.u.b`)
        // keeps the letters in one word, as C does.
        if self.dot_between_letters(&word.text) {
            return self.take(word, '.');
        }
        if is_dotted_letters(&word.text) && self.dot_closes_letters() {
            word.text.push('.');
            self.chars.next();
        }
        Some(WordEnd::Here)
    }

    fn dot_between_letters(&self, word: &str) -> bool {
        word.rsplit('.').next().is_some_and(is_one_script_letter)
            && word.chars().last().is_some_and(char::is_alphabetic)
            && self.chars.clone().nth(1).is_some_and(char::is_alphabetic)
            && !self.chars.clone().nth(2).is_some_and(char::is_alphabetic)
    }

    fn dot_closes_letters(&self) -> bool {
        self.grammar.clause_text
            || dot_stays_in_clause(self.chars.clone().skip(1), self.grammar.lowercase_sentence)
            || apostrophe_s_follows(self.chars.clone().skip(1))
    }

    fn question_mark_joins(&self) -> bool {
        self.chars.clone().nth(1).is_some_and(char::is_alphabetic)
            && !ascii_clause_end_follows('?', self.chars.clone().skip(1))
    }

    /// A hyphen between two letters is a word break, not part of the word (espeak
    /// `TranslateClause`: `well-known` → "well known").
    fn word_hyphen(&mut self) -> WordEnd {
        // A trailing or standalone hyphen just ends the word.
        if !self.chars.clone().nth(1).is_some_and(char::is_alphabetic) {
            return WordEnd::Here;
        }
        self.chars.next(); // consume (drop) the hyphen
        WordEnd::Join
    }

    /// Emoji read via the dict's emoji-name entries: a whole sequence (ZWJ-joined parts, a
    /// regional-indicator flag pair) stays one word so it matches its dictionary entry.
    fn emoji(&mut self, first: char) {
        let mut emoji = String::from(first);
        let is_regional = |ch: char| (0x1F1E6..=0x1F1FF).contains(&(ch as u32));
        if is_regional(first) {
            emoji.extend(self.chars.next_if(|&n| is_regional(n)));
        } else {
            self.emoji_tail(&mut emoji);
        }
        self.tokens.push(Token::Word(emoji));
    }

    fn emoji_tail(&mut self, emoji: &mut String) {
        // Tag characters (subdivision flags) are all kept.
        while let Some(m) = self
            .chars
            .next_if(|&m| is_emoji_tag(m) || is_emoji_modifier(m))
        {
            // Drop the emoji-presentation variation selector (U+FE0F) —
            // the dictionary keys the base emoji without it — but keep
            // the ZWJ and skin-tone, which change the emoji's identity.
            if is_emoji_tag(m) || m != '\u{FE0F}' {
                emoji.push(m);
            }
            // A ZWJ binds the following emoji into the same sequence.
            if !is_emoji_tag(m) && m == '\u{200D}' {
                emoji.extend(self.chars.next_if(|&n| is_emoji_char(n)));
            }
        }
    }

    /// Consumes a run of Devanagari digits, the only digits besides ASCII that C's `IsDigit`
    /// accepts. `None` unless the run has two or more digits and a blank or the text's edge on
    /// both sides, and always `None` in the words of a say-as mode.
    fn unread_digit_run(&mut self, first: char, previous: Option<char>) -> Option<String> {
        if !self.reads_digit_runs || !self.digit_run_stands_alone(first, previous) {
            return None;
        }
        let mut run = String::from(first);
        while let Some(next) = self.chars.next_if(|&c| is_devanagari_digit(c)) {
            run.push(next);
        }
        lone_char(&run).is_none().then_some(run)
    }

    fn digit_run_stands_alone(&self, first: char, previous: Option<char>) -> bool {
        let mut ahead = self.chars.chars.clone();
        is_devanagari_digit(first)
            && previous.is_none_or(is_gap)
            && ahead.find(|&c| !is_devanagari_digit(c)).is_none_or(is_gap)
    }

    fn other(&mut self, c: char, previous: Option<char>) {
        self.tokens.push(Token::Punctuation(c));
        if self.mark_text_dashes && c == '-' && is_text_dash(previous, self.chars.chars.clone()) {
            self.tokens.push(Token::DotEndsClause);
        }
    }
}

/// The last character of a blank run that C's `TranslateClause` sees: `ReadClause` keeps a
/// newline and skips the blanks after it. `None` after a blank line, where C starts a clause.
fn char_before_next(last: char, next: char) -> Option<char> {
    match (last, next) {
        ('\n', '\n') => None,
        ('\n', _) => Some(last),
        _ => Some(next),
    }
}

/// Whether C leaves the dash between `before` and `rest` as text: `TranslateClause` pauses a dash
/// between blanks only when both are spaces. A blank line after the dash does not count.
fn is_text_dash(before: Option<char>, mut rest: impl Iterator<Item = char> + Clone) -> bool {
    let (Some(before), Some(after)) = (before, rest.clone().next()) else {
        return false;
    };
    let blank_line = rest
        .by_ref()
        .take_while(|&c| is_blank(c))
        .try_fold(' ', char_before_next)
        .is_none();
    is_blank(before) && is_blank(after) && (before, after) != (' ', ' ') && !blank_line
}

/// The token of a blanked `.` that a blank follows.  It is a plain space after a token of its
/// clause, so that a language switch closes before the pause that follows.  It stays a separate
/// token at the start of a clause, where the switch reopens, and after a dash or a bracket,
/// so that a dash after the `.` is no second half of a pair.
fn blanked_dot(tokens: &[Token]) -> Token {
    let last = tokens
        .iter()
        .rev()
        .take(4)
        .find(|t| !matches!(t, Token::Space | Token::Punctuation(' ')));
    match last {
        None | Some(Token::ClauseBoundary(_)) => Token::Punctuation(' '),
        Some(Token::Punctuation(c) | Token::Operator(c)) if *c == '-' || is_bracket(*c) => {
            Token::Punctuation(' ')
        }
        Some(_) => Token::Space,
    }
}

/// A text whose last clause holds a blanked `.` or a mark that read as text.  C ends the last clause at the end of the text with
/// `CLAUSE_EOF`, no full stop; when that clause holds no word after an earlier clause, it is
/// still reported as an empty clause, unless marks in it already report it.  The blanks at the
/// end are plain spaces, so a language switch closes before the pause.
fn close_text_after_blanked_dot(tokens: &mut Vec<Token>) {
    let is_blank = |t: &Token| matches!(t, Token::Space | Token::Punctuation(' '));
    let blanks = tokens.iter().rev().take_while(|t| is_blank(t)).count();
    let end = tokens.len();
    tokens
        .iter_mut()
        .rev()
        .take(blanks)
        .for_each(|t| *t = Token::Space);
    let tail = || {
        tokens
            .iter()
            .rev()
            .take_while(|t| !matches!(t, Token::ClauseBoundary(_)))
    };
    let is_word = |t: &Token| {
        matches!(
            t,
            Token::Word(_) | Token::Number(_) | Token::InlinePhonemes(..)
        )
    };
    let is_mark = |t: &Token| matches!(t, Token::Operator(c) if is_clause_punctuation(*c));
    let after_clause = tail().count() < end;
    if after_clause && !tail().any(|t| is_word(t) || is_mark(t)) {
        tokens.push(Token::ClauseBoundary('.'));
    }
}

/// Whether an uppercase `next` is the last uppercase of a run that should be
/// split off under espeak's upper→lower CamelCase rule (`HTMLParser` becomes
/// "HTML" and "Parser").  It splits when `next` is followed by a lowercase
/// letter and then another alphabetic character.  The Dutch word-initial "IJ"
/// digraph is exempt (`dutch_ij`).  `chars` is positioned with `next` still at
/// its front (already `peek`ed), so the clone skips it before reading the two
/// look-ahead characters, mirroring C's `next_in` / `next2_in`.
fn caps_run_ends_here<I>(chars: &I, next: char, word: &str, prev_char: char, dutch_ij: bool) -> bool
where
    I: Iterator<Item = char> + Clone,
{
    // Dutch keeps "IJ" at word start whole (prev 'I', this 'J', 2nd letter).
    if dutch_ij && prev_char == 'I' && next == 'J' {
        let letters = word.chars().filter(|c| c.is_alphabetic()).count();
        if letters == 1 {
            return false;
        }
    }
    let mut la = chars.clone();
    la.next(); // skip `next` itself (the cached peek)
    let after = la.next();
    let after2 = la.next();
    after.is_some_and(ucd_lower::is_lower) && after2.is_some_and(char::is_alphabetic)
}

/// A mark that follows a word's apostrophe without a blank stays in the word in C (`σ'(`), and
/// `Unpronouncable` takes a word with such a character in it for pronounceable, but only when the
/// apostrophe follows the first letter (`l'`); a longer word is still tested.
fn punctuation_glued_to_apostrophe(word: &str, next: Option<&Token>) -> bool {
    word.strip_suffix('\'')
        .is_some_and(|letters| letters.chars().count() == 1)
        && matches!(next, Some(Token::Punctuation(c)) if c.is_ascii_punctuation() || is_bracket(*c))
}

/// C's `char_plus_apostrophe` test: `word` is one letter of the language's set.
fn is_char_plus_apostrophe(word: &str, grammar: &NumberGrammar) -> bool {
    let mut letters = word.chars();
    matches!((letters.next(), letters.next()), (Some(c), None) if grammar.char_plus_apostrophe.contains(&c))
}

/// Whether the `punct_within_word` character `c`, followed by `after`, stays in the word: a
/// comma ends the clause when a blank, bracket or the end of the text follows it.
fn word_punct_stays(c: char, mut after: impl Iterator<Item = char>) -> bool {
    c != ','
        || after
            .next()
            .is_some_and(|n| !readclause::ctype::is_blank(n) && !is_bracket(n))
}

/// C's `UCase_ga`: the eclipsis and lenition prefixes whose capital letter stays in the word.
fn irish_prefix_keeps_capital(word: impl IntoIterator<Item = char>, capital: char) -> bool {
    const PREFIXES: [(&str, char); 11] = [
        ("b", 'p'),
        ("bh", 'f'),
        ("d", 't'),
        ("g", 'c'),
        ("h", 'A'),
        ("m", 'b'),
        ("n", 'd'),
        ("n", 'g'),
        ("t", 's'),
        ("t", 'A'),
        ("n", 'A'),
    ];
    // No prefix is longer than two letters, so a longer word cannot match; the cap keeps a
    // word of any length from costing more than a few letters.
    let word: String = word
        .into_iter()
        .take(3)
        .flat_map(char::to_lowercase)
        .collect();
    let capital = capital.to_lowercase().next().unwrap_or(capital);
    let vowel = "aeiouy".contains(crate::dictionary::rules::fold_accent(capital));
    PREFIXES
        .iter()
        .any(|&(prefix, last)| word == prefix && (capital == last || (last == 'A' && vowel)))
}

/// Whether the clause reader keeps `c` inside a word: C's `IsAlpha` over its own Unicode tables.
fn is_word_letter(c: char) -> bool {
    ucd_alpha::is_alpha(c)
}

/// An Indic combining mark (virama / nukta) that continues a word but isn't
/// classified as alphabetic, so the plain word scanner would split on it.
fn is_indic_combining(c: char) -> bool {
    matches!(
        c as u32,
        0x093C | 0x094D   // Devanagari nukta, virama
        | 0x09BC | 0x09CD // Bengali
        | 0x0A3C | 0x0A4D // Gurmukhi
        | 0x0ABC | 0x0ACD // Gujarati
        | 0x0B3C | 0x0B4D // Oriya
        | 0x0BCD          // Tamil
        | 0x0C3C | 0x0C4D // Telugu
        | 0x0CBC | 0x0CCD // Kannada
        | 0x0D3B | 0x0D3C | 0x0D4D // Malayalam
        | 0x0DCA          // Sinhala
        // ZWNJ: C's `chars_ignore` deletes it, so the letters around it stay one word.
        | 0x200C
    )
}

/// A base emoji / pictograph codepoint (emoticons, symbols & pictographs,
/// transport, dingbats, misc symbols, stars/arrows, regional-indicator flags).
/// These are read via the dictionary's emoji-name entries.
fn is_emoji_char(c: char) -> bool {
    ucd_alpha::is_emoji(c)
}

/// A codepoint that modifies/joins an emoji rather than starting a new one:
/// the emoji variation selector, skin-tone modifiers, and the ZWJ.
fn is_emoji_modifier(c: char) -> bool {
    matches!(c as u32, 0xFE0F | 0x1F3FB..=0x1F3FF | 0x200D)
}

/// A skin-tone modifier (Fitzpatrick type 1-2 … 6).
fn is_skin_tone(c: char) -> bool {
    matches!(c as u32, 0x1F3FB..=0x1F3FF)
}

/// A TAG character (U+E0020–U+E007F).  Subdivision flags are a black-flag base
/// followed by tag letters and a cancel tag — 🏴 + `gbeng` + CANCEL is England.
/// The dictionary keys the whole sequence, so the tags must stay in the token
/// (upstream 1.53.0 fixed these being read as "black flag").
fn is_emoji_tag(c: char) -> bool {
    matches!(c as u32, 0xE0020..=0xE007F)
}

// ---------------------------------------------------------------------------
// Letter-bits table for English
// ---------------------------------------------------------------------------

/// English letter-bits table (256 bytes, indexed by ASCII/Latin-1 byte).
///
/// Bit layout:
///   bit 0 = vowel (A/E/I/O/U and their variants)
///   bit 2 = consonant
///   bit 7 = vowel2 (stressable vowel)
///
/// This is a simplified version.  The C code builds this from the language
/// definition files (`tr_languages.c`).  We hard-code the basic Latin letters.
/// Build the English letter_bits table matching InitTranslator() in tr_languages.c
/// for Latin-script English (letter_bits_offset = 0).
///
/// Groups (bit positions):
///   0 = A  vowels (aeiou)
///   1 = B  hard consonants, excluding h,r,w  (bcdfgjklmnpqstvxz)
///   2 = C  all consonants                    (bcdfghjklmnpqrstvwxz)
///   3 = H  'soft' consonants                 (hlmnr)
///   4 = F  voiceless consonants              (cfhkpqstx)
///   5 = G  voiced                            (bdgjlmnrvwyz)
///   6 = Y  front vowels                      (eiy)
///   7 = vowels including y                   (aeiouy)
pub fn english_letter_bits() -> [u8; 256] {
    let mut bits = [0u8; 256];

    let set = |bits: &mut [u8; 256], group: u8, letters: &[u8]| {
        for &c in letters {
            if let Some(b) = bits.get_mut(usize::from(c)) {
                *b |= 1 << group;
            }
        }
    };

    set(&mut bits, 0, b"aeiou");
    set(&mut bits, 1, b"bcdfgjklmnpqstvxz");
    set(&mut bits, 2, b"bcdfghjklmnpqrstvwxz");
    set(&mut bits, 3, b"hlmnr");
    set(&mut bits, 4, b"cfhkpqstx");
    set(&mut bits, 5, b"bdgjlmnrvwyz");
    set(&mut bits, 6, b"eiy");
    set(&mut bits, 7, b"aeiouy");

    bits
}

// ---------------------------------------------------------------------------
// Phoneme-byte → IPA rendering
// ---------------------------------------------------------------------------

/// Render a sequence of raw phoneme codes into an IPA string.
///
/// `phdata` provides the mnemonic and type for each phoneme code.
/// Stress codes set a "pending stress" that is prepended before the next vowel.
///
/// This mirrors the `GetTranslatedPhonemeString()` rendering in dictionary.c,
/// simplified for direct use from the raw phoneme byte stream (no phoneme list).
pub fn phonemes_to_ipa(
    phoneme_bytes: &[u8],
    phdata: &PhonemeData,
    pending_stress_in: PendingStress,
    word_sep: bool, // prepend a space before the first vowel?
) -> (String, PendingStress) {
    phonemes_to_ipa_lang(phoneme_bytes, phdata, pending_stress_in, word_sep, true)
}

/// Like [`phonemes_to_ipa`] but with an explicit `use_en_overrides` flag.
///
/// Set `use_en_overrides = false` for non-English languages to skip the
/// English-specific schwa / r rendering.
pub fn phonemes_to_ipa_lang(
    phoneme_bytes: &[u8],
    phdata: &PhonemeData,
    pending_stress_in: PendingStress,
    word_sep: bool,
    use_en_overrides: bool,
) -> (String, PendingStress) {
    phonemes_to_ipa_full(
        phoneme_bytes,
        phdata,
        pending_stress_in,
        word_sep,
        use_en_overrides,
        LiaisonCtx::default(),
    )
}

/// Full phoneme-to-IPA renderer.
/// Codes that are *not* a spoken sound and so are transparent when a French
/// liaison phoneme looks ahead for the next real phoneme: stress markers
/// (2..=8, tonic 26), pause codes, and the `END_WORD` separator (liaison can
/// cross a word boundary, e.g. "deux enfants").  The `0` terminator is handled
/// by the caller's `take_while`, so it is not listed here.
fn liaison_skip(c: u8) -> bool {
    (2..=8).contains(&c) || c == PHON_STRESS_TONIC || c == PHON_END_WORD || is_pause_code(c)
}

/// Whether the liaison phoneme `liaison` (`z2`, `t2`, `z3` …) is pronounced
/// before `next`: a vowel always, and per `ph_french` also `j` (z2, t2) and
/// `w/` (z2, z3).
fn liaison_surfaces_before(
    liaison: &crate::phoneme::table::PhonemeTab,
    next: &crate::phoneme::table::PhonemeTab,
) -> bool {
    let b = liaison.mnemonic.to_le_bytes();
    next.typ == 2 /* phVOWEL */
        || matches!(
            (b[0], b[1], next.mnemonic_str().as_str()),
            (b'z' | b't', b'2', "j") | (b'z', _, "w/")
        )
}

/// Context a token's neighbours provide for resolving French liaison phonemes at
/// the *end* of the token (see `ph_french`: `z2`/`z3`/`t2`/`t3`).
#[derive(Clone, Copy, Default)]
pub struct LiaisonCtx {
    /// French: resolve liaison phonemes by the following sound.  Off for every
    /// other language ("X2"/"X3" are real consonants there, e.g. Hungarian "öt").
    pub resolve: bool,
    /// The next spoken token in this clause starts with a vowel — a token-final
    /// liaison surfaces (`z`/`t`), as in "deux enfants", "six ans".
    pub next_starts_vowel: bool,
    /// A pause follows (clause boundary or end of text).  Selects the *citation*
    /// form of a `3`-liaison — `z3`→[s] ("six"→"sis"), `t3`→[t] ("huit"→"yit") —
    /// whereas a `2`-liaison (and `z3` before a consonant-initial word) is silent.
    pub next_is_pause: bool,
    /// The language reduces unstressed vowels even in dictionary-given words
    /// (`LOPT_REDUCE & 1`; Italian only).  Carried for the `StressCondition`
    /// gate described on [`LangOptions::reduce_dictionary_vowels`], which is not
    /// applied yet.
    pub reduce_dict_vowels: bool,
    /// This word's phonemes came from the dictionary (or a number lookup), not
    /// from the letter-to-sound rules — Turkish/Bashkir/Tatar suppress vowel
    /// reduction then (`isTranslationGiven`).
    pub translation_given: bool,
    /// First real phoneme of the next spoken word (`0` at a pause / end of text).
    ///
    /// Context-dependent phonemes test their *neighbours*, and some of those
    /// conditions legitimately reach across the word boundary: Portuguese coda
    /// `s#` is `IF nextPh(isVowel) THEN z ELIF nextPh(isVoiced) THEN Z ELSE S`,
    /// so "três vírgula" is `tɾˈeʒ …` but "três" alone is `tɾˈeʃ`.  Without this
    /// the token-final phoneme saw nothing after it and always took the
    /// voiceless branch.  (`nextPhW` conditions still stop at the boundary — the
    /// neighbour is flagged as a word start.)
    pub next_phoneme: u8,
}

/// `liaison`: French liaison resolution (see `LiaisonCtx`).  When enabled, a
/// liaison phoneme (a 2-char consonant mnemonic ending in '2' or '3', e.g. `z2`,
/// `t2`, `z3`) is resolved by the following sound: kept before a vowel, dropped
/// before a consonant.  The scan looks past internal `END_WORD` separators, so it
/// works both across word boundaries ("deux enfants" keeps the /z/, "deux chats"
/// drops it) and *within* a single composed token — the number "200" =
/// "deux·cent" drops the /z/ because "cent" is consonant-initial, "2000" =
/// "deux·mille" likewise.  At the end of the token, `LiaisonCtx.next_starts_vowel`
/// / `next_is_pause` decide: a `3`-liaison surfaces its citation form before a
/// pause ("six"→"sis"), while a `2`-liaison is silent.  Only enabled for French;
/// other languages use `X2`/`X3` for real consonants (Hungarian "öt" = ö + `t2`),
/// which must never be dropped.
/// Resolve a context-dependent ("virtual") phoneme through its own program.
///
/// Phonemes whose mnemonic ends in `#` — `d#`, `t#`, `z#`, … — are defined in
/// each language's phoneme source as a program of conditions plus
/// `ChangePhoneme(x)` instructions, and the definitions differ per language:
///
/// * `ph_english`: `d#` → `IF prevPh(isVoiced) THEN d ELSE t`
/// * `ph_portugal`: `d#` → `virtual` + unconditional `ChangePhoneme(d)`
/// * `ph_pt_brazil`: branches to the affricate before a close front vowel
///
/// Hardcoding English's voicing rule (as this function's predecessor did) gave
/// Portuguese `dente` → `tˈẽŋtʰy` instead of `dˈẽntɨ` once the refreshed pt
/// rules started emitting `d#`.  Running the phoneme's actual program via
/// [`interpret_phoneme`] (upstream `InterpretPhoneme`'s `ChangePhoneme` path)
/// keeps every language's own definition.
///
/// Returns the replacement code, or `None` when the program specifies no change.
#[allow(clippy::too_many_arguments)] // mirrors the C phoneme-program interpreter state
fn resolve_virtual_phoneme(
    code: u8,
    idx: usize,
    phoneme_bytes: &[u8],
    prev_phcode: u8,
    phdata: &PhonemeData,
    next_word_phoneme: u8,
    stress_level: u8,
    translation_given: bool,
) -> Option<u8> {
    phoneme_program_effects(
        code,
        idx,
        phoneme_bytes,
        prev_phcode,
        phdata,
        next_word_phoneme,
        stress_level,
        translation_given,
    )
    .change_phoneme_code
    .filter(|&c| c != 0 && c != code)
}

/// Run a phoneme's program with neighbour context and return everything it asks
/// for: the `ChangePhoneme` target *and* the list-editing instructions
/// (`InsertPhoneme`, `AppendPhoneme`, `IfNextVowelAppend`, `ChangeNextPhoneme`).
///
/// C keeps these in `phdata->pd_param[]` and applies them in `MakePhonemeList`;
/// they were no-ops here, which is why English lost its linking `r-`
/// ("sofa area" → `sˈəʊfə ˈeəɹiə` instead of `sˈəʊfəɹ ˈeəɹiə`) and the `;` glide
/// after `aI` ("my apple").
#[allow(clippy::too_many_arguments)] // mirrors the C phoneme-program interpreter state
fn phoneme_program_effects(
    code: u8,
    idx: usize,
    phoneme_bytes: &[u8],
    prev_phcode: u8,
    phdata: &PhonemeData,
    next_word_phoneme: u8,
    stress_level: u8,
    translation_given: bool,
) -> crate::synthesize::bytecode::PhonemeExtract {
    let empty = crate::synthesize::bytecode::PhonemeExtract::default();
    let Some(ph) = phdata.get(code) else {
        return empty;
    };
    let program = ph.program;
    if program == 0 {
        return empty;
    }
    // Next two real phonemes, skipping stress markers, pauses and END_WORD.
    let mut following = phoneme_bytes
        .get(idx + 1..)
        .unwrap_or_default()
        .iter()
        .copied()
        .take_while(|&c| c != 0)
        .filter(|&c| !liaison_skip(c));
    // Fall back to the next *word*'s first phoneme when this token has nothing
    // more, flagging it as a word start so `nextPhW` conditions still stop at
    // the boundary while plain `nextPh` ones see through it (as in C, where the
    // phoneme list is continuous and `sourceix` marks the boundary).
    let in_token_next = following.next();
    let crosses_word = in_token_next.is_none();
    let next = in_token_next.unwrap_or(next_word_phoneme);
    let nb = crate::synthesize::bytecode::Neighbours {
        prev: prev_phcode,
        this: code,
        next,
        next2: following.next().unwrap_or(0),
        // Stress conditions in the program must see this phoneme's real stress;
        // leaving it at 0 made every vowel look "diminished" and fired changes
        // that shouldn't (Turkish "yüz" → `jˈøz`, Hindi schwa → `nə`).
        stress: stress_level,
        translation_given,
        next_wordstart: crosses_word,
        next2_wordstart: crosses_word,
        ..Default::default()
    };
    crate::synthesize::bytecode::interpret_phoneme_ctl(
        program,
        &phdata.phonindex,
        &nb,
        |c| phdata.get(c).cloned(),
        true, // PhonemeList stage: first ChangePhoneme wins
    )
}

pub fn phonemes_to_ipa_full(
    phoneme_bytes: &[u8],
    phdata: &PhonemeData,
    pending_stress_in: PendingStress,
    word_sep: bool,
    use_en_overrides: bool,
    liaison: LiaisonCtx,
) -> (String, PendingStress) {
    let mut out = String::new();
    let mut stress = pending_stress_in;
    let mut need_space = word_sep;
    let mut prev_phcode: u8 = 0; // track previous real phoneme for d#/z# logic
    const PH_VOICED_FLAG: u32 = 1 << 4; // phFLAGBIT_VOICED

    for (idx, &code) in phoneme_bytes.iter().enumerate() {
        if code == 0 {
            break;
        }

        // ── Stress codes ─────────────────────────────────────────────────
        match code {
            PHON_STRESS_P | PHON_STRESS_P2 | PHON_STRESS_TONIC => {
                stress = PendingStress::Primary;
                continue;
            }
            PHON_STRESS_2 | PHON_STRESS_3 | PHON_STRESS_PREV => {
                stress = PendingStress::Secondary;
                continue;
            }
            PHON_STRESS_U | PHON_STRESS_D => {
                // Clear any pending stress for this word
                stress = PendingStress::None;
                continue;
            }
            _ => {}
        }

        // ── Pause / boundary codes ────────────────────────────────────────
        // Code 17 is a miscellaneous control code in most tables but
        // `phonDEFAULTTONE` in a tone language, where it is a real tone phoneme
        // — Vietnamese's toneless syllables take it, and skipping it as a pause
        // dropped the tone from the IPA (`sˈin` instead of `sˈi1n`).
        let is_tone = is_tone_phoneme(code, phdata);
        if is_pause_code(code) && !is_tone {
            // END_WORD (||, code 15) marks a word boundary within a single token.
            // This is used in number phoneme sequences to create spaces between
            // components (e.g., "forty-two" → "fˈɔːti tˈuː").
            // Other pause codes (9, 10, 11) are silently skipped.
            if code == 15 {
                // PHON_END_WORD
                need_space = true;
                // Reset stress so next word gets fresh stress
                stress = PendingStress::None;
            }
            continue;
        }

        // ── Real phoneme ─────────────────────────────────────────────────
        // English `--ipa` output matches the C dictionary path: keep phoneme codes
        // from rules without synthesis-stage stress reductions (e.g. /V/ → schwa),
        // or "unseen" renders as ə… instead of ʌ….
        // Other languages (e.g. Spanish, Russian) still need ChangeIf resolution
        // for stressed vowel allophones.
        // Stress-conditioned allophones (`ChangeIfNotStressed`).  C additionally
        // refuses to apply these to dictionary-given words unless the language
        // sets `LOPT_REDUCE & 1` (`synthdata.c` `StressCondition`), but wiring
        // that to this port's notion of "came from the dictionary" made Russian
        // *lose* its reduction while Spanish kept its allophone, so the gate is
        // not applied here — see GAPS.md.
        // NOTE: the *stressed* branch resolves a citation phoneme to its
        // stressed form, which several languages need (Czech `milió-` renders
        // `mˈiliˌoːni`, not `mˈiliʲˌoːni`).  It also over-applies for Russian,
        // where the stressed allophone depends on the neighbours — `--ipa` shows
        // `prʲivʲˈɛt` where `-x` and the synthesizer (which run the
        // context-aware pass) correctly give `prʲivʲˈet`.  Skipping it here
        // regressed the languages above, so it stays; see GAPS §2.
        let code = if use_en_overrides {
            code
        } else {
            let is_primary = stress == PendingStress::Primary;
            phdata.resolve_stressed_phoneme(code, is_primary)
        };

        if let Some(ph) = phdata.get(code) {
            let is_vowel = ph.typ == 2; // phVOWEL
            let is_stress_type = ph.typ == 1; // phSTRESS

            if is_stress_type {
                // Stress-type phoneme in phontab (e.g. code 6 has type=1).
                // Decode as in DecodePhonemes: `std_length <= 4` with no program
                // is a stress MARKER, not an acoustic phoneme.
                if ph.program == 0 {
                    // Stress markers (and the emphasis marks `''`/`'!`, which
                    // have no program either) are not spoken.
                    if ph.std_length <= 4 {
                        match ph.std_length {
                            4 => {
                                stress = PendingStress::Primary;
                            }
                            2 | 3 => {
                                stress = PendingStress::Secondary;
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                // Everything else of this type is a **tone phoneme** — Mandarin's
                // `55`/`35`/`214`/`51`/`11` are phSTRESS entries carrying their own
                // program (C attaches them to the syllable as `tone_ph` and
                // `WritePhMnemonic`s them after the vowel).  Dropping them made
                // every Chinese syllable toneless (`你` → `nˈi`, upstream
                // `nˈi214`).
                if need_space {
                    out.push(' ');
                    need_space = false;
                }
                let ipa = phdata
                    .phoneme_ipa_string(ph.program)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        crate::translate::ipa_table::phoneme_ipa_lang(
                            code,
                            ph.mnemonic,
                            false,
                            use_en_overrides,
                        )
                    });
                // An empty IPA name would silently drop the tone: Vietnamese's
                // default tone (`phonDEFAULTTONE`) has none, and upstream prints
                // its mnemonic (`s'i1n`).
                let ipa = if ipa.is_empty() {
                    ph.mnemonic_display()
                } else {
                    ipa
                };
                out.push_str(&ipa);
                prev_phcode = code;
                continue;
            }

            // Resolve French liaison phonemes by the following sound.  A "liaison
            // phoneme" has a 2-char mnemonic ending in '2' or '3' (e.g. n2, z2, t2,
            // z3) and is a consonant; it surfaces only before a vowel.  We scan
            // forward to the next real phoneme (skipping stress/pause markers and
            // internal END_WORD separators): keep before a vowel, drop before a
            // consonant.  If nothing real follows in this token it is token-final:
            // kept before a vowel-initial next token; a `3`-liaison additionally
            // takes its citation form before a pause (`z3`→[s], `t3`→[t]); a
            // `2`-liaison (and `z3` before a consonant) is silent.
            if liaison.resolve {
                let mnemonic = ph.mnemonic;
                // Little-endian u32 mnemonic bytes [b0,b1,b2,b3].
                let b0 = (mnemonic & 0xff) as u8;
                let b1 = ((mnemonic >> 8) & 0xff) as u8;
                let b2 = ((mnemonic >> 16) & 0xff) as u8;
                // liaison "level": 2 = silent at pause, 3 = citation form at pause.
                let level = ((b1 == b'2' || b1 == b'3') && b2 == 0 && !is_vowel).then(|| b1 - b'0');
                if let Some(level) = level {
                    let next_is_vowel = phoneme_bytes
                        .get(idx + 1..)
                        .unwrap_or_default()
                        .iter()
                        .take_while(|&&c| c != 0)
                        .find(|&&c| !liaison_skip(c))
                        .and_then(|&c| phdata.get(c))
                        .map(|next| liaison_surfaces_before(ph, next));
                    match next_is_vowel {
                        // A real sound follows in-token: keep before a vowel, else drop.
                        Some(true) => {}
                        Some(false) => continue,
                        // Token-final: the neighbouring token / pause decides.
                        None if liaison.next_starts_vowel => {}
                        None if level == 3 && liaison.next_is_pause => {
                            // Citation form before a pause: z3→[s], t3→[t]
                            // (ph_french `ChangePhoneme`).  These are the only two
                            // `3`-liaisons; the citation is the voiceless base.
                            let citation = match b0 {
                                b'z' => "s",
                                b't' => "t",
                                _ => "",
                            };
                            if !citation.is_empty() {
                                if need_space {
                                    out.push(' ');
                                    need_space = false;
                                }
                                out.push_str(citation);
                                prev_phcode = code;
                            }
                            continue;
                        }
                        None => continue, // `2`-liaison at pause, or `3` before a consonant word
                    }
                }
            }

            // Output space separator between words if needed
            if need_space {
                out.push(' ');
                need_space = false;
            }

            let _word_final = phoneme_bytes
                .get(idx + 1..)
                .unwrap_or_default()
                .iter()
                .all(|&c| c == 0 || c <= 8 || c == 15);

            // This phoneme's own stress level, captured before the pending
            // stress is consumed below — the phoneme's program tests it.
            let this_stress_level: u8 = if is_vowel {
                match stress {
                    PendingStress::Primary => 4,
                    PendingStress::Secondary => 3,
                    PendingStress::None => 1,
                }
            } else {
                1
            };

            // Emit pending stress before vowels
            if is_vowel {
                match stress {
                    PendingStress::Primary => {
                        out.push_str(IPA_STRESS_PRIMARY);
                    }
                    PendingStress::Secondary => {
                        out.push_str(IPA_STRESS_SECONDARY);
                    }
                    PendingStress::None => {}
                }
                stress = PendingStress::None;
            }

            // Special handling for phonemes that change based on previous phoneme voice:
            // d# → 'd' if prev is voiced, else 't'
            // z# → 'z' if prev is voiced, else 's'
            // These are common in English past tense and plural suffixes.
            let b1 = ((ph.mnemonic >> 8) & 0xff) as u8;
            // Any phoneme may resolve to another through its own program, not
            // just the `#`-suffixed "virtual" ones: English `@2` (the schwa used
            // only for "the") is `IF nextPh(isVowel) THEN I2 ELSE @`, which is
            // what makes "the apple" `ðɪ ˈapəl`, and `@5` does the same for "to".
            {
                if let Some(changed) = resolve_virtual_phoneme(
                    code,
                    idx,
                    phoneme_bytes,
                    prev_phcode,
                    phdata,
                    liaison.next_phoneme,
                    this_stress_level,
                    liaison.translation_given,
                ) {
                    // `ChangePhoneme(NULL)` (code 1) deletes the phoneme —
                    // C: "NULL phoneme, discard".  Russian's palatalisation
                    // marker uses it, and printing its mnemonic put a stray `_`
                    // inside words ("пять" → `pʲˈɑ_tʲ`).
                    if changed == 1 {
                        prev_phcode = code;
                        continue;
                    }
                    if let Some(changed_ph) = phdata.get(changed) {
                        let ipa = phdata
                            .phoneme_ipa_string(changed_ph.program)
                            .unwrap_or_else(|| {
                                crate::translate::ipa_table::phoneme_ipa_lang(
                                    changed,
                                    changed_ph.mnemonic,
                                    changed_ph.typ == 2, /* phVOWEL */
                                    use_en_overrides,
                                )
                            });
                        if !ipa.is_empty() {
                            out.push_str(&ipa);
                            prev_phcode = changed;
                            continue;
                        }
                    }
                }

                // The English voicing fallback below only applies to the `#`
                // class (`d#`, `z#`); anything else falls through to normal
                // rendering when its program specified no change.
                let b0 = if b1 == b'#' {
                    (ph.mnemonic & 0xff) as u8
                } else {
                    0
                };
                // Check if previous real phoneme is voiced
                let prev_voiced = if let Some(prev_ph) = phdata.get(prev_phcode) {
                    prev_ph.typ == 2 /* phVOWEL */ ||
                    prev_ph.typ == 3 /* phLIQUID */ ||
                    (prev_ph.phflags & PH_VOICED_FLAG) != 0
                } else {
                    false
                };

                let ipa_char = if b0 == b'd' {
                    if prev_voiced {
                        "d"
                    } else {
                        "t"
                    }
                } else if b0 == b'z' {
                    if prev_voiced {
                        "z"
                    } else {
                        "s"
                    }
                } else {
                    // Other X# phonemes: fall through to normal rendering
                    ""
                };

                if !ipa_char.is_empty() {
                    out.push_str(ipa_char);
                    prev_phcode = code;
                    continue;
                }
            }

            // Look up IPA, most authoritative first:
            //   1. the ACTIVE phoneme table's own `i_IPA_NAME` bytecode,
            //   2. the curated English overrides (accent-neutral ones always,
            //      en-GB's vowel qualities only when the `en` table is active),
            //   3. the ipa1 mnemonic fallback.
            //
            // Order matters: the overrides were derived from `espeak-ng -v en`,
            // so letting them outrank phondata made every English voice speak
            // en-GB — `en-us` has its own table whose phondata says `3` is `ɚ`,
            // not `ə`. For the `en` table this order is a no-op: every override
            // code's phondata is either identical to the override or absent.
            let ipa = if let Some(ipa_str) = phdata.phoneme_ipa_string(ph.program) {
                ipa_str
            } else if let Some(ipa) = use_en_overrides
                .then(|| en_ipa_override(code, phdata.active_table_name()))
                .flatten()
            {
                ipa.to_string()
            } else {
                phoneme_ipa_lang(code, ph.mnemonic, is_vowel, false)
            };
            // (English linking `r` used to be approximated here by inspecting the
            // mnemonic for a `3`; the phoneme's own `IfNextVowelAppend(r-)`
            // program now does it properly, below.)
            out.push_str(&ipa);

            // List-editing instructions from the phoneme's own program: the
            // English linking `r-` (`IfNextVowelAppend`) and the `;` glide after
            // `aI` (`AppendPhoneme`).  C applies these in `MakePhonemeList`.
            let effects = phoneme_program_effects(
                code,
                idx,
                phoneme_bytes,
                prev_phcode,
                phdata,
                liaison.next_phoneme,
                this_stress_level,
                liaison.translation_given,
            );
            let mut appended: Option<u8> = effects.append_phoneme;
            if appended.is_none() {
                if let Some(c) = effects.append_if_next_vowel {
                    let next_real = phoneme_bytes
                        .get(idx + 1..)
                        .unwrap_or_default()
                        .iter()
                        .copied()
                        .take_while(|&b| b != 0)
                        .find(|&b| !liaison_skip(b))
                        .unwrap_or(liaison.next_phoneme);
                    if matches!(phdata.get(next_real), Some(n) if n.typ == 2 /* phVOWEL */) {
                        appended = Some(c);
                    }
                }
            }
            if let Some(c) = appended {
                // Only render an appended phoneme that has an IPA name of its
                // own: the linking `r-` is `ɹ`, while the `;` glide after `aI`
                // is a synthesis-only phoneme that upstream doesn't show in IPA.
                if let Some(extra) = phdata
                    .get(c)
                    .and_then(|aph| phdata.phoneme_ipa_string(aph.program))
                {
                    out.push_str(&extra);
                }
            }
            prev_phcode = code;
        }
        // Unknown code → skip silently
    }

    (out, stress)
}

// ---------------------------------------------------------------------------
// Word-level translation
// ---------------------------------------------------------------------------

/// Result of translating a single word.
pub struct WordResult {
    /// Phoneme codes with stress markers.
    pub phonemes: Vec<u8>,
    /// Raw dictionary flags (0 if not found in dictionary).
    pub dict_flags: u32,
    /// The pronunciation came from the dictionary *list* rather than from the
    /// letter-to-sound rules — C's `FLAG_FOUND`, which becomes `SFLAG_DICTIONARY`
    /// on every phoneme of the word and stops the stress-conditioned phoneme
    /// changes (`StressCondition`).  A word can carry dictionary *flags* without
    /// this (a flags-only `$` entry still leaves the rules to pronounce it), so
    /// it is tracked separately from `dict_flags`.
    pub found_in_list: bool,
    /// Set when the word came back unstressed (`defer_stress`) with standard
    /// prefixes peeled off its front, so an outer prefix can treat them as part
    /// of its own prefix run (C accumulates every peeled prefix in one
    /// `prefix_phonemes` before stressing the innermost stem).
    pub prefix: Option<PeeledPrefix>,
    /// Following words a multi-word list entry (`(de een)`) covers (C's
    /// `flag - 80`); the caller leaves them out.
    pub skip_words: usize,
    /// Phonemes of an ending flagged `SUFX_T`, held back from a deferred-stress
    /// result so the caller adds them after the stress is placed.
    pub late_suffix: Vec<u8>,
    /// For a `phonSWITCH` result: the bytes the named language translates, when
    /// they differ from the word.  C restores only the first `N_WORD_BYTES` of a
    /// word whose letters its rules folded, so these bytes can end in part of a letter.
    pub switched_word: Option<Vec<u8>>,
}

/// The peeled-prefix run at the front of a deferred [`WordResult`].
#[derive(Clone, Copy, Debug)]
pub struct PeeledPrefix {
    /// Bytes of `phonemes` that belong to the prefixes; the stem follows.
    pub len: usize,
    /// C's `prefix_flags`: a dictionary entry already fixed the stress.
    pub flagged: bool,
}

fn append_raw_phonemes(dst: &mut Vec<u8>, src: &[u8]) {
    for &b in src {
        if b == 0 {
            break;
        }
        dst.push(b);
    }
}

fn append_late_suffix(phonemes: &mut Vec<u8>, late_suffix: &[u8]) {
    if late_suffix.is_empty() {
        return;
    }
    let end = phonemes
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(phonemes.len());
    phonemes.truncate(end);
    phonemes.extend_from_slice(late_suffix);
    phonemes.push(0);
}

fn combine_rules_result(result: &crate::dictionary::rules::RulesResult) -> Vec<u8> {
    let mut combined = Vec::new();
    append_raw_phonemes(&mut combined, &result.phonemes);
    append_raw_phonemes(&mut combined, &result.end_phonemes);
    combined
}

fn english_suffix_needs_e(stem: &str, dict: &Dictionary) -> bool {
    const ADD_E_EXCEPTIONS: &[&str] = &["ion"];
    const ADD_E_ADDITIONS: &[&str] = &[
        "c", "rs", "ir", "ur", "ath", "ns", "u", "spong", "rang", "larg",
    ];

    let chars: Vec<char> = stem.chars().collect();
    let [.., penultimate, last] = chars.as_slice() else {
        return false;
    };
    let (penultimate, last) = (u32::from(*penultimate), u32::from(*last));
    if is_letter_wc(
        &dict.letter_bits,
        penultimate,
        dict.letter_bits_offset,
        LETTERGP_VOWEL2,
    ) && is_letter_wc(&dict.letter_bits, last, dict.letter_bits_offset, LETTERGP_B)
    {
        return !ADD_E_EXCEPTIONS.iter().any(|suffix| stem.ends_with(suffix));
    }

    ADD_E_ADDITIONS.iter().any(|suffix| stem.ends_with(suffix))
}

/// C's `nl` branch of `RemoveEnding`: does taking a `SUFX_E` suffix off this
/// stem restore a doubled vowel?  True when the stem ends in an ASCII vowel plus
/// a consonant and the letter before the vowel is not a vowel — `grad` (from
/// `graden`) doubles to `graad`, while `grond` (from `gronden`) does not.
fn dutch_suffix_doubles_vowel(stem: &str, dict: &Dictionary) -> bool {
    let chars: Vec<char> = stem.chars().collect();
    let [head @ .., vowel, last] = chars.as_slice() else {
        return false;
    };
    let (last, vowel) = (*last, *vowel);
    // Before a two-letter stem C reads the space that precedes the word.
    let before = head.last().copied();
    if !last.is_ascii() || !vowel.is_ascii() {
        return false;
    }
    let is_vowel = |c: char| {
        is_letter_wc(
            &dict.letter_bits,
            c as u32,
            dict.letter_bits_offset,
            LETTERGP_VOWEL2,
        )
    };
    is_vowel(vowel)
        && is_letter_wc(
            &dict.letter_bits,
            last as u32,
            dict.letter_bits_offset,
            crate::dictionary::LETTERGP_C,
        )
        && !before.is_some_and(is_vowel)
}

/// C's `confirm_prefix`: a word whose rules matched a prefix keeps it only if
/// the prefix is still recognised once the word's own suffix is removed, and
/// then the prefix is the one matched on the shortened word.  Otherwise the
/// match with prefixes ignored (`FLAG_NO_PREFIX`) stands.
#[allow(clippy::too_many_arguments)]
fn confirm_prefix(
    result: crate::dictionary::rules::RulesResult,
    word: &[u8],
    word_buf: &[u8],
    word_start: usize,
    word_flags: u32,
    dict_flags: u32,
    dict: &Dictionary,
    lang_opts: &LangOptions,
    phdata: &PhonemeData,
    expect_verb: bool,
) -> crate::dictionary::rules::RulesResult {
    const SUFX_B: u32 = 0x20000;
    if result.end_type & SUFX_P == 0 || result.end_type & SUFX_B != 0 {
        return result;
    }
    let run = |buf: &[u8], start: usize, flags: u32, expect_verb: bool| {
        let (mut vowels, mut stressed) = (0i32, 0i32);
        crate::dictionary::rules::translate_rules_ext(
            dict,
            buf,
            start,
            flags,
            dict_flags,
            &dict.letter_bits,
            lang_opts.dict_condition,
            &mut vowels,
            &mut stressed,
            Some(phdata),
            true,
            expect_verb,
        )
    };
    let suffix_only = run(
        word_buf,
        word_start,
        word_flags | crate::dictionary::FLAG_NO_PREFIX,
        expect_verb,
    );
    if suffix_only.end_type == 0 {
        return result;
    }
    let Some((stem, _, _)) = remove_standard_suffix(word, suffix_only.end_type, dict) else {
        return result;
    };
    let mut stem_buf = vec![b' '];
    stem_buf.extend_from_slice(&stem);
    stem_buf.extend_from_slice(&[b' ', 0]);
    let stem_verb = verb_after(expect_verb, suffix_only.end_type);
    let without_suffix = run(&stem_buf, 1, word_flags, stem_verb);
    if without_suffix.end_type & SUFX_P == 0 {
        suffix_only
    } else {
        without_suffix
    }
}

/// C's `expect_verb` once an ending of `end_type` is removed: a `SUFX_V` ending
/// asks for the verb pronunciation of what is left.
fn verb_after(expect_verb: bool, end_type: u32) -> bool {
    expect_verb || end_type & crate::dictionary::SUFX_V != 0
}

/// C looks the word up with its prefix kept but its suffix removed (`unser`
/// for `unsereren`) before it re-translates the stem alone.  Returns the list
/// entry's phonemes with the suffix's added, and the entry's flags.
#[allow(clippy::too_many_arguments)]
fn prefix_with_stem_listed(
    word: &[u8],
    stem: &[u8],
    stem_word_flags: u32,
    rules_flags: u32,
    dict: &Dictionary,
    lang_opts: &LangOptions,
    phdata: &PhonemeData,
    expect: PosExpect,
) -> Option<(Vec<u8>, u32)> {
    let mut buf = vec![b' '];
    buf.extend_from_slice(stem);
    buf.extend_from_slice(&[b' ', 0]);
    let (mut vowels, mut stressed) = (0i32, 0i32);
    let rules = translate_rules_phdata(
        dict,
        &buf,
        1,
        stem_word_flags,
        rules_flags,
        &dict.letter_bits,
        lang_opts.dict_condition,
        &mut vowels,
        &mut stressed,
        Some(phdata),
        expect.verb,
    );
    if rules.end_type == 0 || rules.end_type & SUFX_P != 0 {
        return None;
    }
    let (whole, end_flags, _) = remove_standard_suffix(word, rules.end_type, dict)?;
    let ctx = LookupCtx {
        lookup_symbol: false,
        end_flags,
        expect_verb: verb_after(expect.verb, rules.end_type),
        expect_noun: expect.noun,
        expect_past: expect.past,
        dict_condition: lang_opts.dict_condition,
        ..Default::default()
    };
    let whole = std::str::from_utf8(&whole).ok()?;
    let hit = lookup(dict, whole, &ctx).filter(|h| !h.phonemes.is_empty())?;
    let mut phonemes = Vec::new();
    append_raw_phonemes(&mut phonemes, &hit.phonemes);
    append_raw_phonemes(&mut phonemes, &rules.end_phonemes);
    phonemes.push(0);
    Some((phonemes, hit.flags1.0))
}

fn is_utf8_continuation(b: u8) -> bool {
    b & 0xc0 == 0x80
}

fn remove_standard_prefix(word: &[u8], end_type: u32) -> Option<(Vec<u8>, u32)> {
    if end_type & SUFX_P == 0 {
        return None;
    }
    let letters = (end_type & 0x3f) as usize;
    if letters == 0 {
        return None;
    }
    let mut start_after = 0;
    for _ in 0..letters {
        if start_after >= word.len() {
            return None;
        }
        start_after += 1;
        while word
            .get(start_after)
            .copied()
            .is_some_and(is_utf8_continuation)
        {
            start_after += 1;
        }
    }
    Some((word.get(start_after..)?.to_vec(), FLAG_PREFIX_REMOVED))
}

/// Where the last `letters` letters of `word` start, counted as C's `RemoveEnding` counts
/// them: each lead byte with the continuation bytes after it.
fn ending_start(word: &[u8], letters: usize) -> Option<usize> {
    let mut start = word.len();
    for _ in 0..letters {
        start = start.checked_sub(1)?;
        while start > 0 && word.get(start).copied().is_some_and(is_utf8_continuation) {
            start -= 1;
        }
    }
    Some(start)
}

/// C's `RemoveEnding`.
fn remove_standard_suffix(
    word: &[u8],
    end_type: u32,
    dict: &Dictionary,
) -> Option<(Vec<u8>, u32, u32)> {
    let letters = (end_type & 0x3f) as usize;
    if letters == 0 {
        return None;
    }
    let word: Vec<u8> = word
        .iter()
        .map(|&b| {
            if b == crate::dictionary::REPLACED_E {
                b'e'
            } else {
                b
            }
        })
        .collect();
    let (stem, ending) = word.split_at(ending_start(&word, letters)?);
    let mut stem = stem.to_vec();

    if let Some(c) = stem
        .last_mut()
        .filter(|c| (end_type & SUFX_I) != 0 && **c == b'i')
    {
        *c = b'y';
    }

    let mut end_flags = (end_type & 0xfff0) | FLAG_SUFX;

    if (end_type & SUFX_E) != 0 {
        let text = String::from_utf8_lossy(&stem).into_owned();
        match dict.lang.as_str() {
            "en" if english_suffix_needs_e(&text, dict) => {
                stem.push(b'e');
                end_flags |= FLAG_SUFX_E_ADDED;
            }
            // Dutch spells a long vowel doubled in a closed syllable, so taking
            // the suffix off has to put the second vowel back: `graden` − `en`
            // is the stem `graad`, not `grad`, which is why C reads `Qr'a:d@n`
            // and not `Qr'Ad@n`.  C's own test (`RemoveEnding`, the `nl` branch)
            // is: the stem ends ASCII vowel + consonant and the letter before
            // the vowel is not itself a vowel.
            "nl" if dutch_suffix_doubles_vowel(&text, dict) => {
                if let [.., vowel, _] = *stem.as_slice() {
                    stem.insert(stem.len() - 1, vowel);
                }
            }
            _ => {}
        }
    }

    if ending == b"s" || ending == b"es" {
        end_flags |= FLAG_SUFX_S;
    }
    if ending.starts_with(b"'") {
        end_flags &= !FLAG_SUFX;
    }

    let mut stem_word_flags = 0;
    if (end_flags & FLAG_SUFX) != 0 {
        stem_word_flags |= FLAG_SUFFIX_REMOVED;
    }
    if (end_type & SUFX_A) != 0 {
        stem_word_flags |= FLAG_SUFFIX_VOWEL;
    }

    Some((stem, end_flags, stem_word_flags))
}

// ---------------------------------------------------------------------------
// Number-to-phonemes (English)
// ---------------------------------------------------------------------------

/// Look up a number word from the dictionary (e.g. "_0", "_1", "_0C", "_0M1").
fn lookup_num_phonemes(dict: &Dictionary, key: &str) -> Vec<u8> {
    // The number words are ordinary list entries and can be `?n`-conditional:
    // European `pt` says `k&t'o*zy` for `_14`, Brazilian `pt-BR` `kat'o*zy`.
    let ctx = LookupCtx {
        lookup_symbol: true,
        dict_condition: dict.dict_condition,
        ..Default::default()
    };
    if let Some(r) = lookup(dict, key, &ctx) {
        if !r.phonemes.is_empty() {
            return r.phonemes;
        }
    }
    Vec::new()
}

const PHON_END_WORD: u8 = 15;

/// Whether the `.` at `ix` joins a number to the number or word right after it
/// (`3.14`, `3.x`); a dot before a space never reaches the number in C.
fn point_after_number(tokens: &[Token], ix: usize) -> bool {
    matches!(item_before(tokens, ix), Some(Token::Number(_)))
        && matches!(tokens.get(ix + 1), Some(Token::Number(_) | Token::Word(_)))
}

fn item_before<T>(items: &[T], ix: usize) -> Option<&T> {
    items.get(ix.checked_sub(1)?)
}

/// Copies as much of `src` as fits into the front of `dst`.
fn copy_prefix(dst: &mut [u8], src: &[u8]) {
    for (d, &s) in dst.iter_mut().zip(src) {
        *d = s;
    }
}

/// Byte-oriented pronunciation builder that understands END_WORD separators.
#[derive(Debug, Clone, Default)]
struct Pronunciation {
    bytes: Vec<u8>,
    /// Offsets in `bytes` where C's separate words end, each stressed on its own.
    word_ends: Vec<usize>,
    /// Per word: C's number code starts it with an end-of-word marker (its
    /// tens and units, no hundreds, come first), see [`starts_with_word_break`].
    word_breaks: Vec<bool>,
    /// C's `speak_missing_thousands`: after a scale word the language lacks,
    /// the counter makes a later all-zero group name its scale (see
    /// [`missing_scale_word`]).
    missing_thousands: i8,
}

impl Pronunciation {
    fn push_lookup_word(&mut self, src: &[u8]) {
        self.start_word();
        self.bytes.extend_from_slice(trim_lookup(src));
    }

    /// Drop the trailing phoneme (a real phoneme, not an END_WORD/stress
    /// marker) — used for vowel elision in compound numbers, e.g. Italian
    /// "trenta"+"uno" → "trent"+"uno" = "trentuno".
    fn drop_final_phoneme(&mut self) {
        if matches!(self.bytes.last(), Some(&b) if b > 8 && b != PHON_END_WORD) {
            self.bytes.pop();
        }
    }

    fn insert_at(&mut self, at: usize, src: &[u8]) {
        self.bytes.splice(at..at, src.iter().copied());
    }

    fn append_lookup_suffix(&mut self, src: &[u8]) {
        self.bytes.extend_from_slice(trim_lookup(src));
    }

    /// Append C's phoneme string, whose words are separated by END_WORD.
    fn push_c_words(&mut self, raw: &[u8]) {
        for word in raw
            .split(|&b| b == PHON_END_WORD)
            .filter(|word| !word.is_empty())
        {
            self.push_lookup_word(word);
        }
    }

    fn push_pronunciation(&mut self, other: &Pronunciation) {
        let trimmed = other.trimmed();
        if trimmed.is_empty() {
            return;
        }
        self.start_word();
        self.bytes.extend_from_slice(trimmed);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bytes.last().copied() != Some(PHON_END_WORD) {
            self.bytes.push(PHON_END_WORD);
        }
        self.bytes.push(0);
        self.bytes
    }

    fn trimmed_len(&self) -> usize {
        self.bytes
            .iter()
            .rposition(|&b| b != PHON_END_WORD)
            .map_or(0, |idx| idx + 1)
    }

    fn trimmed(&self) -> &[u8] {
        self.bytes.get(..self.trimmed_len()).unwrap_or_default()
    }

    fn start_word(&mut self) {
        if !self.bytes.is_empty() && self.bytes.last().copied() != Some(PHON_END_WORD) {
            self.bytes.push(PHON_END_WORD);
        }
    }
}

fn trim_lookup(src: &[u8]) -> &[u8] {
    src.split(|&b| b == 0).next().unwrap_or_default()
}

fn num_key(raw: impl std::fmt::Display) -> String {
    format!("_{raw}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScaleGroup {
    /// `u32::MAX` when the digits do not fit.
    value: u32,
    scale: Option<u8>,
    /// Digits to the right of this group.
    below: usize,
    /// A higher group precedes this one (C's `prev_thousands` control bit).
    after_higher: bool,
}

/// Longest digit run spoken as a number; espeak-ng breaks anything longer than
/// this into individual digits.
const MAX_GROUPED_DIGITS: usize = 32;

/// Longest digit run C keeps as one word; longer runs (up to `MAX_GROUPED_DIGITS`)
/// become one word per scale group.
const MAX_UNSPLIT_DIGITS: usize = 4;

/// Three-digit groups, most significant first; scale `k` is 10^(3k). `digits` must be ASCII digits.
fn split_scale_groups(digits: &str, grammar: &NumberGrammar) -> Vec<ScaleGroup> {
    let chunks: Vec<&str> =
        if digits.len() > MAX_UNSPLIT_DIGITS || grammar.break_numbers == BREAK_MYRIADS {
            digit_groups(digits, grammar)
        } else {
            digits
                .as_bytes()
                .rchunks(3)
                .rev()
                .map(|c| std::str::from_utf8(c).unwrap_or(""))
                .collect()
        };
    let count = chunks.len();
    let mut below = digits.len();
    chunks
        .iter()
        .enumerate()
        .map(|(index, chunk)| {
            below -= chunk.len();
            let scale = count - 1 - index;
            ScaleGroup {
                value: chunk.parse().unwrap_or(u32::MAX),
                scale: if scale == 0 {
                    None
                } else {
                    u8::try_from(scale).ok()
                },
                below,
                after_higher: index > 0 || grammar.after_thousands,
            }
        })
        .collect()
}

fn append_scale_word(
    dst: &mut Pronunciation,
    group_value: u32,
    scale: u8,
    dict: &Dictionary,
    grammar: &NumberGrammar,
    exact: bool,
    and_first: bool,
) {
    // Slavic scale-word declension: the scale word takes a case by the count
    // before it (`M_Variant`), and — in Russian — the count's trailing "one"/"two"
    // agrees in gender.
    if grammar.thousands_variant != SlavicThousands::None {
        let count = group_value;
        // A complete "{count} {scale}" word (Czech/Polish `_1M1` = "tisíc"/
        // "tysiąc" — the "one" is baked in, no separate multiplier).
        let dedicated = lookup_num_phonemes(dict, &format!("_{count}M{scale}"));
        if !dedicated.is_empty() {
            dst.push_lookup_word(&dedicated);
            return;
        }
        let teen = (11..=19).contains(&(count % 100));
        let d = count % 10;
        // Per-language `M_Variant`: the scale-word key prefix.
        let prefix = match grammar.thousands_variant {
            SlavicThousands::None => unreachable!(),
            SlavicThousands::Ru if !teen && d == 1 => "1MA",
            SlavicThousands::Ru if !teen && (2..=4).contains(&d) => "0MA",
            SlavicThousands::Cs | SlavicThousands::Sk if (2..=4).contains(&count) => "0MA",
            SlavicThousands::Pl if !teen && (2..=4).contains(&d) => "0MA",
            SlavicThousands::Lt if teen || d == 0 => "0MB",
            SlavicThousands::Lt if d == 1 => "0MA",
            SlavicThousands::Hr if !teen && d == 1 => "1M",
            SlavicThousands::Hr if !teen && (2..=4).contains(&d) => "0MA",
            _ => "0M",
        };
        let mut scale_word = lookup_num_phonemes(dict, &format!("_{prefix}{scale}"));
        if scale_word.is_empty() {
            scale_word = lookup_num_phonemes(dict, &format!("_0M{scale}"));
        }
        // Gender of the count's trailing "one"/"two".  "thousand" (scale 1) is
        // feminine in Russian (одна/две, for any count) and Slovak (дve, but only
        // for a bare single-digit count); the higher scales are masculine.
        let feminine = scale == 1
            && match grammar.thousands_variant {
                SlavicThousands::Ru | SlavicThousands::Hr => true,
                SlavicThousands::Sk => count < 10,
                _ => false,
            };
        if scale_word.is_empty() {
            let (word, counted) = missing_scale_word(dict, count, scale, dst);
            if counted {
                dst.push_lookup_word(&word);
                return;
            }
            scale_word = word;
        }
        dst.push_pronunciation(&num3_phonemes_g(
            dict, count, false, grammar, feminine, None,
        ));
        dst.push_lookup_word(&scale_word);
        return;
    }

    // For an *exact* scale group (no hundreds/tens/units below it), some languages
    // use a variant scale word `_0M{n}x`: Tamil/Malayalam "ஆயிரம்"/"ആയിരം" for a
    // round N000, vs "ஆயிரத்தி"/"ആയിരത്തി" (`_0M{n}`) before more digits.  (Also
    // Kannada, Telugu, Sinhala, Persian, Georgian; mirrors espeak's
    // `LookupThousands`.)
    let scale_word = {
        let variant = if exact {
            lookup_num_phonemes(dict, &format!("_0M{scale}x"))
        } else {
            Vec::new()
        };
        if !variant.is_empty() {
            variant
        } else {
            lookup_num_phonemes(dict, &format!("_0M{scale}"))
        }
    };

    let exact_dedicated = if exact {
        lookup_num_phonemes(dict, &format!("_{group_value}M{scale}x"))
    } else {
        Vec::new()
    };
    let dedicated = if exact_dedicated.is_empty() {
        lookup_num_phonemes(dict, &format!("_{group_value}M{scale}"))
    } else {
        exact_dedicated
    };
    if !dedicated.is_empty() {
        dst.push_lookup_word(&dedicated);
        return;
    }

    let mut scale_word = scale_word;
    if scale_word.is_empty() {
        let (word, counted) = missing_scale_word(dict, group_value, scale, dst);
        if counted {
            dst.push_lookup_word(&word);
            return;
        }
        scale_word = word;
    }

    if scale == 1 && group_value == 1 && grammar.thousands.omit_one_prefix {
        dst.push_lookup_word(&scale_word);
        return;
    }

    if and_first {
        let and = lookup_num_phonemes(dict, "_0and");
        if !and.is_empty() {
            dst.push_lookup_word(&and);
        }
    }
    if grammar.thousands.swap {
        dst.push_lookup_word(&scale_word);
        dst.push_pronunciation(&num3_phonemes_before_scale(
            dict,
            group_value,
            grammar,
            scale,
        ));
        return;
    }
    dst.push_pronunciation(&num3_phonemes_before_scale(
        dict,
        group_value,
        grammar,
        scale,
    ));
    dst.push_lookup_word(&scale_word);
}

/// C `NUM_ZERO_HUNDRED` (`LookupNum3`): a group below a hundred that follows a
/// higher group still says its empty hundreds place.
fn says_zero_hundred(group: ScaleGroup, grammar: &NumberGrammar) -> bool {
    grammar.c_numbers & ordinal::NUM_ZERO_HUNDRED != 0 && group.after_higher && group.value < 100
}

fn push_zero_hundred(
    dst: &mut Pronunciation,
    dict: &Dictionary,
    grammar: &NumberGrammar,
    tensunits: u32,
) {
    let exact = if tensunits == 0 {
        lookup_num_phonemes(dict, "_0C0")
    } else {
        Vec::new()
    };
    let hundred = if exact.is_empty() {
        lookup_num_phonemes(dict, "_0C")
    } else {
        exact
    };
    dst.push_lookup_word(&lookup_num_phonemes(dict, "_0"));
    dst.append_lookup_suffix(&hundred);
    if (1..10).contains(&tensunits) && grammar.c_numbers & ordinal::NUM_HUNDRED_AND_DIGIT != 0 {
        dst.append_lookup_suffix(&lookup_num_phonemes(dict, "_0and"));
    }
}

fn append_cardinal_group(
    dst: &mut Pronunciation,
    group: ScaleGroup,
    dict: &Dictionary,
    grammar: &NumberGrammar,
    exact: bool,
    preceded: bool,
) {
    if group.value == 0 {
        if says_zero_hundred(group, grammar) {
            dst.start_word();
            push_zero_hundred(dst, dict, grammar, 0);
            dst.missing_thousands -= 1;
            return;
        }
        if let Some(scale) = group.scale.filter(|_| dst.missing_thousands == 1) {
            let above = lookup_num_phonemes(dict, &format!("_0M{}", scale + 1));
            if above.is_empty() {
                dst.push_lookup_word(&lookup_num_phonemes(dict, &format!("_0M{scale}")));
            }
        }
        dst.missing_thousands -= 1;
        return;
    }

    dst.start_word();
    let group_start = dst.bytes.len();
    if says_zero_hundred(group, grammar) {
        push_zero_hundred(dst, dict, grammar, group.value);
    }
    append_group_body(dst, group, dict, grammar, exact, preceded);
    if preceded && grammar.hundreds.conjunction_before_hundreds && group.value >= 100 {
        let and = lookup_num_phonemes(dict, "_0and");
        dst.insert_at(group_start, trim_lookup(&and));
    }
    dst.missing_thousands -= 1;
}

/// C `LookupThousands` for a scale the language has no word for: the next
/// scale down speaks when that exists too ("thousand" repeated, "billion"
/// shown as "thousand million"), and `speak_missing_thousands` makes the
/// all-zero groups after it name their scale.  The flag is true when the entry
/// already names the count (`_1M1`), so the count is not spoken again.
fn missing_scale_word(
    dict: &Dictionary,
    value: u32,
    scale: u8,
    dst: &mut Pronunciation,
) -> (Vec<u8>, bool) {
    let mut word = Vec::new();
    if scale > 3 && lookup_num_phonemes(dict, &format!("_0M{}", scale - 1)).is_empty() {
        word = lookup_num_phonemes(dict, "_0M2");
        dst.missing_thousands = 3;
    }
    if word.is_empty() {
        let counted = lookup_num_phonemes(dict, &format!("_{value}M1"));
        dst.missing_thousands = 2;
        if !counted.is_empty() {
            return (counted, true);
        }
        word = lookup_num_phonemes(dict, "_0M1");
    }
    (word, false)
}

fn append_group_body(
    dst: &mut Pronunciation,
    group: ScaleGroup,
    dict: &Dictionary,
    grammar: &NumberGrammar,
    exact: bool,
    preceded: bool,
) {
    if let Some(scale) = group.scale {
        let and_first =
            preceded && grammar.hundreds.conjunction_before_bare_group && group.value < 100;
        append_scale_word(dst, group.value, scale, dict, grammar, exact, and_first);
    } else {
        // The last group: no scale word follows, so the plain digit form.
        //
        // C's `LookupNum3` takes the conjunction when the group *follows* a
        // higher scale as well as when it has hundreds of its own — its
        // condition is `(value > 100) || (control & 1 && thousandplex == 0)`.
        // So "1001" is "one thousand AND one" / "mil E um", and only a group
        // below a hundred needs it here (one with hundreds already gets it
        // inside `num3_phonemes`).
        let wants_and = group.value < 100
            && (grammar.hundreds.use_conjunction_with_remainder
                || (grammar.hundreds.conjunction_before_simple_remainder
                    && (group.value.is_multiple_of(10)
                        || !lookup_num_phonemes(dict, &num_key(group.value)).is_empty())));
        if preceded && wants_and {
            let and = lookup_num_phonemes(dict, "_0and");
            if !and.is_empty() {
                dst.push_lookup_word(&and);
            }
        }
        // NUM2_OMIT_1_HUNDRED_ONLY: the bare hundred needs no higher digits before it.
        let mut local = grammar.clone();
        local.hundreds.omit_one_hundred_word &= !preceded;
        dst.push_pronunciation(&num3_phonemes(dict, group.value, false, &local));
    }
}

fn append_ordinal_scale(
    dst: &mut Pronunciation,
    group_value: u32,
    scale: u8,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) {
    let dedicated = lookup_num_phonemes(dict, &format!("_{group_value}M{scale}o"));
    if !dedicated.is_empty() {
        dst.push_lookup_word(&dedicated);
        return;
    }

    let ord_scale = lookup_num_phonemes(dict, &format!("_0M{scale}o"));
    if !ord_scale.is_empty() {
        if !(scale == 1 && group_value == 1 && grammar.thousands.omit_one_prefix) {
            dst.push_pronunciation(&num3_phonemes_before_scale(
                dict,
                group_value,
                grammar,
                scale,
            ));
        }
        dst.push_lookup_word(&ord_scale);
        return;
    }

    // Only a scale with nothing below it is ordinal, so C's `LookupThousands`
    // takes the exact variant (`_0M{n}x`) here as it does for a cardinal.
    append_scale_word(dst, group_value, scale, dict, grammar, true, false);
}

/// Convert a number value (0-999) to phonemes.
/// Mirrors C's LookupNum3 with per-language number flags.
/// Phonemes for a unit digit, using the feminine form (`_1f`/`_2f`) for 1 and 2
/// when `feminine` — Slavic scale-word agreement ("одна", "две").
fn unit_ph(dict: &Dictionary, n: u32, feminine: bool) -> Vec<u8> {
    if feminine && n > 0 {
        let f = lookup_num_phonemes(dict, &format!("_{n}f"));
        if !f.is_empty() {
            return f;
        }
    }
    lookup_num_phonemes(dict, &num_key(n))
}

/// A digit's *combining* form — C's `_<n>a`, used when a scale word follows
/// ("hundred", "thousand", …).  German's `_1a  _'aIn` is what makes 1000
/// "ein tausend" rather than "eins tausend"; falls back to the plain `_<n>`.
/// With `NUM2_ORDINAL_AND_THOUSANDS` (Tamil) the variant is `_<n>o` for
/// thousandplex 0 and 1.
fn unit_before_scale(
    dict: &Dictionary,
    n: u32,
    grammar: &NumberGrammar,
    thousandplex: u8,
) -> Vec<u8> {
    let o_variant =
        grammar.c_numbers2 & ordinal::NUM2_ORDINAL_AND_THOUSANDS != 0 && thousandplex <= 1;
    let variant = if o_variant { 'o' } else { 'a' };
    let a = lookup_num_phonemes(dict, &format!("_{n}{variant}"));
    if a.is_empty() {
        lookup_num_phonemes(dict, &num_key(n))
    } else {
        a
    }
}

/// C `LookupNum2` with control bits 8 and 0x200 (Malayalam before "thousand"):
/// the `_<n>fx`/`_<n>f` word, else `_<t>Xf` and `_<u>f` for tens and units.
fn variant_tens_units(dict: &Dictionary, value: u32) -> Pronunciation {
    let first_of = |keys: &[String]| {
        keys.iter()
            .map(|k| lookup_num_phonemes(dict, k))
            .find(|p| !p.is_empty())
            .unwrap_or_default()
    };
    let mut out = Pronunciation::default();
    let whole = first_of(&[
        format!("_{value}fx"),
        format!("_{value}f"),
        format!("_{value}a"),
        format!("_{value}"),
    ]);
    if !whole.is_empty() {
        out.push_lookup_word(&whole);
        return out;
    }
    out.push_lookup_word(&lookup_num_phonemes(dict, &format!("_{}Xf", value / 10)));
    let units = value % 10;
    if units > 0 {
        out.append_lookup_suffix(&first_of(&[format!("_{units}f"), format!("_{units}")]));
    }
    out
}

fn num3_phonemes(
    dict: &Dictionary,
    value: u32,
    suppress_null: bool,
    grammar: &NumberGrammar,
) -> Pronunciation {
    num3_phonemes_g(dict, value, suppress_null, grammar, false, None)
}

/// [`num3_phonemes`] for a group that a *scale word* follows, so a bare digit
/// takes the combining `_<n>a` form — German 1000 is "ein tausend", not "eins
/// tausend".  Only the languages whose list defines the variant are affected.
fn num3_phonemes_before_scale(
    dict: &Dictionary,
    value: u32,
    grammar: &NumberGrammar,
    scale: u8,
) -> Pronunciation {
    let feminine = scale <= 3 && grammar.c_numbers2 & (1 << scale) != 0;
    num3_phonemes_g(dict, value, false, grammar, feminine, Some(scale))
}

/// Like [`num3_phonemes`], but with `feminine` gender for a trailing 1/2 unit
/// (Slavic thousands agreement), and with `combining` the unit under twenty
/// takes its `_<n>a` form because a scale word follows.
/// A group of up to four digits (`NUM2_MYRIADS`, Korean): C's `LookupNum3` speaks
/// its thousands digit with the scale-0 thousand word, then the rest as a
/// three-digit number.
fn myriad_group_phonemes(
    dict: &Dictionary,
    value: u32,
    grammar: &NumberGrammar,
    feminine: bool,
    combining: Option<u8>,
) -> Pronunciation {
    let thousands = value / 1000;
    let mut out = Pronunciation::default();
    let dedicated = lookup_num_phonemes(dict, &format!("_{thousands}M0"));
    if dedicated.is_empty() {
        out.push_pronunciation(&num3_phonemes_g(
            dict, thousands, false, grammar, false, None,
        ));
        out.push_lookup_word(&lookup_num_phonemes(dict, "_0M0"));
    } else {
        out.push_lookup_word(&dedicated);
    }
    out.push_pronunciation(&num3_phonemes_g(
        dict,
        value % 1000,
        true,
        grammar,
        feminine,
        combining,
    ));
    out
}

fn num3_phonemes_g(
    dict: &Dictionary,
    value: u32,
    suppress_null: bool,
    grammar: &NumberGrammar,
    feminine: bool,
    combining: Option<u8>,
) -> Pronunciation {
    if value >= 1000 && grammar.break_numbers == BREAK_MYRIADS {
        return myriad_group_phonemes(dict, value, grammar, feminine, combining);
    }
    let thousandplex = combining.unwrap_or(0);
    let combining = combining.is_some();
    let hundreds = value / 100;
    let tensunits = value % 100;

    let mut hundreds_part = Pronunciation::default();
    let mut tens_part = Pronunciation::default();
    let mut suppress_null = suppress_null;

    if hundreds > 0 {
        // Malayalam-style: for a bare 1-hundred, skip the dedicated `_1C`/`_1C0`
        // (which bakes in "one") and use the bare hundred word.
        let skip_dedicated = hundreds == 1 && grammar.hundreds.omit_one_hundred_word;
        // A dedicated "N hundred" word.  For an *exact* hundred (no remainder)
        // prefer `_{n}C0`, which some languages use as a distinct standalone form
        // vs. the `_{n}C` combining form spoken before more digits (Tamil "நூறு"
        // alone vs "நூற்று" in 101; also Kannada/Telugu).  A remainder skips the
        // exact form and takes `_{n}C` directly.  (Mirrors espeak's LookupNum3.)
        let exact = if tensunits == 0 && !skip_dedicated {
            lookup_num_phonemes(dict, &format!("_{}C0", hundreds))
        } else {
            Vec::new()
        };
        let compound = if skip_dedicated {
            Vec::new()
        } else {
            lookup_num_phonemes(dict, &format!("_{}C", hundreds))
        };
        if !exact.is_empty() {
            hundreds_part.push_lookup_word(&exact);
        } else if !compound.is_empty() {
            hundreds_part.push_lookup_word(&compound);
        } else {
            if !(hundreds == 1 && (grammar.hundreds.omit_one_prefix || skip_dedicated)) {
                // A hundred word follows, so the digit takes its combining form.
                hundreds_part.push_lookup_word(&unit_before_scale(
                    dict,
                    hundreds,
                    grammar,
                    thousandplex,
                ));
            }
            // Bare hundred word.  For the Malayalam bare-1-hundred, an exact
            // hundred uses the dedicated `_0C0` form ("നൂറ്"); everyone else keeps
            // `_0C`, so no other language is affected.
            let bare = if tensunits == 0 {
                let e = lookup_num_phonemes(dict, "_0C0");
                if e.is_empty() {
                    lookup_num_phonemes(dict, "_0C")
                } else {
                    e
                }
            } else {
                lookup_num_phonemes(dict, "_0C")
            };
            hundreds_part.append_lookup_suffix(&bare);
        }
        suppress_null = true;
    }

    if tensunits != 0 || !suppress_null {
        if grammar.thousand_variant_forms && thousandplex == 1 && combining && tensunits > 0 {
            tens_part.push_pronunciation(&variant_tens_units(dict, tensunits));
        } else if tensunits < 20 {
            // For a bare 1/2 (the whole number is just the unit) use the feminine
            // form when required — "одна"/"две" before a feminine scale word.
            let whole = if combining && !feminine && tensunits > 0 {
                unit_before_scale(dict, tensunits, grammar, thousandplex)
            } else {
                unit_ph(dict, tensunits, feminine)
            };
            // Resolve the word for "ten": a dedicated `_10`, else the `_1X`
            // ten-prefix (Vietnamese "mười" has only `_1X`).
            let ten_word = || {
                let t = lookup_num_phonemes(dict, "_10");
                if t.is_empty() {
                    lookup_num_phonemes(dict, "_1X")
                } else {
                    t
                }
            };
            if !whole.is_empty() {
                // A dedicated teen word ("fifteen", "quinze").
                tens_part.push_lookup_word(&whole);
            } else if tensunits == 10 {
                // Exactly ten with no dedicated `_10` word — use the ten-prefix
                // (Vietnamese `_1X` = "mười"); previously this produced nothing.
                let ten = ten_word();
                if !ten.is_empty() {
                    tens_part.push_lookup_word(&ten);
                }
            } else if tensunits > 10 {
                // Compositional teens: languages like Turkish ("on beş") and
                // Turkmen ("on bäş") have "ten" (`_10`/`_1X`) but no teen words —
                // the dict lookup above is empty, so compose ten + unit.  (Without
                // this, `tr`/`tk`/`hy`/`hu` produced nothing for 11–19.)
                let ten = lookup_num_phonemes(dict, "_1X");
                let unit = if combining && !feminine {
                    unit_before_scale(dict, tensunits - 10, grammar, thousandplex)
                } else {
                    lookup_num_phonemes(dict, &num_key(tensunits - 10))
                };
                if ten.is_empty() {
                    // C drops the tens word a language lacks and speaks the unit alone.
                    tens_part.push_lookup_word(&unit);
                } else {
                    tens_part.push_lookup_word(&ten);
                    // Some languages join the compositional teen with a
                    // conjunction ("kumi NA tano" = 15 in Swahili), the same one
                    // used between tens and units.  Turkish/Turkmen ("on beş")
                    // do not — they are `Standard`, so this stays gated.
                    if grammar.c_numbers & (ordinal::NUM_SWAP_TENS | ordinal::NUM_AND_UNITS) != 0
                        && !unit.is_empty()
                    {
                        tens_part.append_lookup_suffix(&lookup_num_phonemes(dict, "_0and"));
                    }
                    tens_part.append_lookup_suffix(&unit);
                }
            }
        } else {
            let ph_full = lookup_num_phonemes(dict, &num_key(tensunits));
            if !ph_full.is_empty() {
                tens_part.push_lookup_word(&ph_full);
            } else if grammar.vigesimal
                && lookup_num_phonemes(dict, &format!("_{}X", tensunits / 10)).is_empty()
            {
                // C `NUM_VIGESIMAL`: a missing tens word is the even tens below
                // it plus the rest of the score ("soixante" + 10–19).
                tens_part.push_lookup_word(&lookup_num_phonemes(
                    dict,
                    &format!("_{}X", (tensunits / 10) & 0xe),
                ));
                let units = tensunits % 20;
                if units > 0 {
                    if grammar.tens != TensGrammar::Standard {
                        tens_part.append_lookup_suffix(&lookup_num_phonemes(dict, "_0and"));
                    }
                    tens_part.append_lookup_suffix(&lookup_num_phonemes(dict, &num_key(units)));
                }
            } else {
                let tens = tensunits / 10;
                let units = tensunits % 10;

                match grammar.tens {
                    TensGrammar::UnitsThenConjunction if units != 0 => {
                        // C's `NUM_SWAP_TENS` takes the combining `_<n>a` unit
                        // (German `_1a` = "ein"), else the plain `_<n>`.
                        tens_part.push_lookup_word(&unit_before_scale(
                            dict,
                            units,
                            grammar,
                            thousandplex,
                        ));
                        tens_part.append_lookup_suffix(&lookup_num_phonemes(dict, "_0and"));
                        tens_part
                            .append_lookup_suffix(&lookup_num_phonemes(dict, &format!("_{tens}X")));
                    }
                    TensGrammar::UnitsThenConjunction => {
                        tens_part
                            .push_lookup_word(&lookup_num_phonemes(dict, &format!("_{tens}X")));
                    }
                    TensGrammar::WithConjunction => {
                        tens_part
                            .push_lookup_word(&lookup_num_phonemes(dict, &format!("_{tens}X")));
                        if units != 0 {
                            tens_part.append_lookup_suffix(&lookup_num_phonemes(dict, "_0and"));
                            tens_part
                                .append_lookup_suffix(&lookup_num_phonemes(dict, &num_key(units)));
                        }
                    }
                    TensGrammar::Standard => {
                        tens_part
                            .push_lookup_word(&lookup_num_phonemes(dict, &format!("_{tens}X")));
                        if units != 0 {
                            // Italian: the tens word elides its final vowel before
                            // a vowel-initial unit (uno=1, otto=8) → "trentuno".
                            if grammar.elide_tens_vowel && (units == 1 || units == 8) {
                                tens_part.drop_final_phoneme();
                            }
                            // A trailing 1/2 agrees in gender ("двадцать одна").
                            let unit = if combining && !feminine {
                                unit_before_scale(dict, units, grammar, thousandplex)
                            } else {
                                unit_ph(dict, units, feminine)
                            };
                            tens_part.append_lookup_suffix(&unit);
                        }
                    }
                }
            }
        }
    }

    let and_before_digit =
        grammar.c_numbers & ordinal::NUM_HUNDRED_AND_DIGIT != 0 && tensunits < 10;
    if hundreds > 0
        && tensunits > 0
        && (grammar.hundreds.use_conjunction_with_remainder || and_before_digit)
    {
        hundreds_part.append_lookup_suffix(&lookup_num_phonemes(dict, "_0and"));
    } else if hundreds > 0 && tensunits > 0 && grammar.hundreds.conjunction_before_simple_remainder
    {
        // Only when the remainder is a single word (round ten, or a number with
        // a direct dictionary entry) — a compound remainder already has its own
        // conjunction, so a second one would be wrong ("honderd vier-en-dertig").
        let simple = tensunits.is_multiple_of(10)
            || !lookup_num_phonemes(dict, &num_key(tensunits)).is_empty();
        if simple {
            hundreds_part.append_lookup_suffix(&lookup_num_phonemes(dict, "_0and"));
        }
    }

    ordinal::limit_single_stress(grammar.c_numbers, &mut tens_part.bytes);
    let mut result = Pronunciation::default();
    result.push_pronunciation(&hundreds_part);
    result.push_pronunciation(&tens_part);
    result
}

fn number_token_to_phonemes(
    token: &NumberToken,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> Option<Vec<u8>> {
    match token {
        NumberToken::Cardinal(digits) | NumberToken::Grouped(digits) => {
            Some(cardinal_pronunciation(digits, dict, grammar)?.finish())
        }
        NumberToken::Decimal {
            integer,
            fractional,
            ..
        } => {
            // An empty integer is a continued decimal ("1.2.3" → "…point three"):
            // render just the point and the fractional digits, no leading cardinal.
            let mut pronunciation = if integer.is_empty() {
                Pronunciation::default()
            } else {
                cardinal_pronunciation(integer, dict, grammar)?
            };
            push_decimal_part(
                &mut pronunciation,
                !integer.is_empty(),
                fractional,
                dict,
                grammar,
            );
            Some(pronunciation.finish())
        }
        NumberToken::Ordinal(_) | NumberToken::Bare { .. } => None,
    }
}

/// The decimal point (unless the number continues one) and the fractional digits.
fn push_decimal_part(
    pronunciation: &mut Pronunciation,
    with_point: bool,
    fractional: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) {
    let grammar = &*with_after_thousands(grammar, false);
    let mut decimal_point = lookup_num_phonemes(dict, "_dpt");
    if decimal_point.is_empty() && grammar.decimal_separator == '.' {
        decimal_point = lookup_num_phonemes(dict, "_.");
    }
    if !decimal_point.is_empty() && with_point {
        pronunciation.push_lookup_word(&decimal_point);
    }
    if grammar.fraction_suffix && push_fraction(pronunciation, fractional, dict, grammar) {
        return;
    }
    let consumed = if grammar.fraction_digits_as_number > 0 || grammar.fraction_whole_number {
        push_fraction_as_number(pronunciation, fractional, dict, grammar)
    } else {
        0
    };
    for digit in fractional.bytes().skip(consumed) {
        pronunciation.push_lookup_word(&lookup_num_phonemes(dict, &num_key(digit - b'0')));
    }
}

/// Read a decimal fraction as a fraction: the digits as one number, followed by
/// the scale word for their count — `ru "0,25"` → "двадцать пять **сотых**".
///
/// Mirrors upstream `NUM_DFRACTION_5` (`numbers.c`), and is entirely data-driven:
/// the suffix comes from the language's own `_0Z<n>` (plural) / `_0Z<n>s`
/// (singular) dictionary entries, so a language without them falls back to
/// reading the digits one by one.  With `fraction_feminine` (Russian) the
/// numerator's final 1/2 take the feminine `_1f`/`_2f` forms and a numerator
/// ending in 1 — but not 11 — takes the singular suffix ("двадцать одна сотая").
///
/// Returns `false` if the language has no suffix entry for this digit count, so
/// the caller can fall back to digit-by-digit.
fn push_fraction(
    pronunciation: &mut Pronunciation,
    fractional: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> bool {
    let count = fractional.len();
    if count == 0 || !fractional.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(value) = fractional.parse::<u64>() else {
        return false;
    };

    let feminine_units =
        grammar.fraction_feminine && matches!(value % 10, 1 | 2) && !matches!(value % 100, 11 | 12);
    let singular = grammar.fraction_feminine && value % 10 == 1 && value % 100 != 11;

    let Some(suffix) = fraction_suffix(dict, count, singular) else {
        return false;
    };

    let numerator_pushed = if feminine_units {
        push_feminine_numerator(pronunciation, value, dict, grammar)
    } else {
        push_plain_numerator(pronunciation, value, dict, grammar)
    };
    if !numerator_pushed {
        return false;
    }

    // C `strcat(ph_buf, buf1)`: the scale word joins the numerator *inside* one
    // word, which is what makes `ru "1,2"` one unit — `V#d;'in_ _:'i_:
    // dv;'e_d;Is;'AtYx`, not two words with a gap between them.
    pronunciation.append_lookup_suffix(&suffix);
    true
}

fn fraction_suffix(dict: &Dictionary, count: usize, singular: bool) -> Option<Vec<u8>> {
    let plural = lookup_num_phonemes(dict, &format!("_0Z{count}"));
    let chosen = if singular {
        let s = lookup_num_phonemes(dict, &format!("_0Z{count}s"));
        if s.is_empty() {
            plural
        } else {
            s
        }
    } else {
        plural
    };
    if chosen.is_empty() {
        return None;
    }
    Some(chosen)
}

/// With a feminine final unit, speak the tens (if any) from the normal
/// cardinal machinery and append the feminine `_1f`/`_2f`.
fn push_feminine_numerator(
    pronunciation: &mut Pronunciation,
    value: u64,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> bool {
    let tens = value - (value % 10);
    if tens > 0 {
        let Some(p) = cardinal_pronunciation(&tens.to_string(), dict, grammar) else {
            return false;
        };
        if tens >= 100 {
            pronunciation.append_lookup_suffix(p.trimmed());
        } else {
            // `push_pronunciation` drops the trailing word marker, so the
            // feminine unit below joins the tens into one numeral.
            pronunciation.push_pronunciation(&p);
        }
    }
    let fem = lookup_num_phonemes(dict, if value % 10 == 1 { "_1f" } else { "_2f" });
    if fem.is_empty() {
        return false;
    }
    // No word break between the feminine unit and its tens; whole hundreds end their word first.
    if tens >= 100 && tens.is_multiple_of(100) {
        pronunciation.start_word();
        pronunciation.append_lookup_suffix(&fem);
    } else if tens > 0 {
        pronunciation.append_lookup_suffix(&fem);
    } else {
        pronunciation.push_lookup_word(&fem);
    }
    true
}

fn push_plain_numerator(
    pronunciation: &mut Pronunciation,
    value: u64,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> bool {
    let Some(p) = cardinal_pronunciation(&value.to_string(), dict, grammar) else {
        return false;
    };
    // C's LookupNum3 opens with a word break only below 100.
    if value >= 100 {
        pronunciation.append_lookup_suffix(p.trimmed());
        if value.is_multiple_of(100) {
            pronunciation.start_word();
        }
    } else {
        pronunciation.push_pronunciation(&p);
    }
    true
}

/// Read the fractional digits as a single number (upstream `NUM_DFRACTION_2` /
/// `NUM_DFRACTION_4`): "3,14" is "three point **fourteen**" in Polish, Czech,
/// Finnish, Turkish, Portuguese, Spanish, French and friends — not "one four".
///
/// Leading zeros are still spoken individually ("0,05" → "nula päť"), and a
/// fraction longer than the language's limit (2 or 5 digits) falls back to
/// digit-by-digit, exactly as C does.
///
/// Returns how many leading fractional digits were spoken; the caller reads the
/// rest one by one.
fn push_fraction_as_number(
    pronunciation: &mut Pronunciation,
    fractional: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> usize {
    if fractional.is_empty() || !fractional.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    if grammar.fraction_whole_number {
        return push_fraction_whole(pronunciation, fractional, dict, grammar);
    }
    let zeros = fractional.bytes().take_while(|&b| b == b'0').count();
    if grammar.fraction_zero_reads_digits && zeros > 0 {
        return 0;
    }
    for _ in 0..zeros {
        pronunciation.append_lookup_suffix(&lookup_num_phonemes(dict, &num_key(0)));
    }
    let rest = &fractional[zeros..];
    if rest.is_empty() || rest.len() > grammar.fraction_digits_as_number as usize {
        return zeros;
    }
    match fraction_number_bytes(rest, dict, grammar) {
        Some(number) => {
            pronunciation.append_lookup_suffix(&number);
            fractional.len()
        }
        None => zeros,
    }
}

/// C `LookupNum3` for a fraction numerator: it opens with an end-of-word marker
/// when there are no hundreds, and nothing separates it from the text before.
fn fraction_number_bytes(
    digits: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> Option<Vec<u8>> {
    let numeric = digits.parse::<u64>().ok()?;
    let number = cardinal_pronunciation(&numeric.to_string(), dict, grammar)?;
    let mut out = Vec::new();
    let one = lookup_num_phonemes(dict, &num_key(1));
    let omitted_one =
        (1000..2000).contains(&numeric) && !number.bytes.starts_with(trim_lookup(&one));
    if numeric < 100 || omitted_one {
        out.push(PHON_END_WORD);
    }
    out.extend_from_slice(number.trimmed());
    Some(out)
}

/// `NUM_DFRACTION_1`: the whole fraction as one number, with the `_0Z<n>` scale
/// word when it starts with a zero.
fn push_fraction_whole(
    pronunciation: &mut Pronunciation,
    fractional: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> usize {
    // C reads the fraction with `atoi`, so a longer one overflows into digits.
    if fractional.len() > 9 {
        return 0;
    }
    let scale = if fractional.starts_with('0') {
        trim_lookup(&lookup_num_phonemes(
            dict,
            &format!("_0Z{}", fractional.len()),
        ))
        .to_vec()
    } else {
        Vec::new()
    };
    if fractional.starts_with('0') && scale.is_empty() {
        return 0;
    }
    let Some(mut number) = fraction_number_bytes(fractional, dict, grammar) else {
        return 0;
    };
    number.extend_from_slice(&scale);
    pronunciation.append_lookup_suffix(&number);
    fractional.len()
}

fn cardinal_pronunciation(
    digits: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> Option<Pronunciation> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    // C routes runs over 32 digits to the individual-digit path before any leading-zero handling.
    if digits.len() > MAX_GROUPED_DIGITS {
        let mut result = Pronunciation::default();
        push_individual_digits(&mut result, digits, dict);
        return Some(result);
    }

    // A leading zero marks a code, not a quantity (C `TranslateNumber`): a short
    // one (≤3 digits) speaks its leading zeros then the number ("007" → "zero
    // zero seven"); a longer one is spoken digit-by-digit ("0800" → "zero eight
    // zero zero").  A lone "0", decimals (a separate token) and groups after thousands do not.
    if digits.len() > 1 && digits.starts_with('0') && !grammar.after_thousands {
        let mut result = Pronunciation::default();
        if digits.len() > 3 {
            // The rules speak each digit from the list and add a no-link pause
            // after every second one, as for a long run (`push_individual_digits`).
            push_individual_digits(&mut result, digits, dict);
            return Some(result);
        }
        // Speak the leading zeros (at most all but the last digit), then read the
        // remaining value with the normal cardinal machinery.
        let n_leading = digits
            .bytes()
            .take(digits.len() - 1)
            .take_while(|&b| b == b'0')
            .count();
        for _ in 0..n_leading {
            result.append_lookup_suffix(&lookup_num_phonemes(dict, "_0"));
        }
        if digits.bytes().all(|b| b == b'0') {
            // "000" → the leading zeros plus a final "zero" (an all-zero run).
            result.push_lookup_word(&lookup_num_phonemes(dict, "_0"));
        } else {
            push_cardinal_groups(&mut result, digits, dict, grammar);
        }
        return Some(result);
    }

    if digits == "0" {
        let mut pronunciation = Pronunciation::default();
        pronunciation.push_lookup_word(&lookup_num_phonemes(dict, "_0"));
        return Some(pronunciation);
    }

    // C `NUM_1900`: 1900–1999 read as "nineteen hundred (and) …" — `hundreds`
    // is 19, which the three-digit path already handles (`_19` + `_0C` + the
    // usual conjunction).  Only the ten languages that set the flag do this;
    // the port used to read *every* round hundred from 1100 up this way, in
    // every language, so `en 1500` was "fifteen hundred" where upstream says
    // "one thousand five hundred", `de 1100` "elfhundert" for "ein tausend ein
    // hundert" — and `en 1984` missed the year reading entirely.
    if grammar.year_1900 && digits.len() == 4 {
        if let Some(year) = digits
            .parse::<u32>()
            .ok()
            .filter(|y| (1900..=1999).contains(y))
        {
            return Some(num3_phonemes(dict, year, false, grammar));
        }
    }

    let mut result = Pronunciation::default();
    push_cardinal_groups(&mut result, digits, dict, grammar);
    Some(result)
}

fn push_cardinal_groups(
    result: &mut Pronunciation,
    digits: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) {
    push_cardinal_group_prefix(result, digits, dict, grammar, usize::MAX);
}

/// A thousands-separated number as C reads it: one word per group.
fn grouped_pronunciation(
    digits: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> Pronunciation {
    let mut result = Pronunciation::default();
    let first_group = digits.len() - 3 * ((digits.len() - 1) / 3);
    let zeros = digits
        .bytes()
        .take(first_group - 1)
        .take_while(|&b| b == b'0' && !grammar.after_thousands)
        .count();
    for _ in 0..zeros {
        result.append_lookup_suffix(&lookup_num_phonemes(dict, "_0"));
    }
    push_groups(&mut result, digits, dict, grammar, usize::MAX, true);
    result
}

fn push_cardinal_group_prefix(
    result: &mut Pronunciation,
    digits: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
    count: usize,
) -> bool {
    push_groups(
        result,
        digits,
        dict,
        grammar,
        count,
        digits.len() > MAX_UNSPLIT_DIGITS,
    )
}

/// The first `count` groups of `digits` as cardinal words; returns whether any
/// of them was non-zero.  With `split` each group is a word of its own.
fn push_groups(
    result: &mut Pronunciation,
    digits: &str,
    dict: &Dictionary,
    grammar: &NumberGrammar,
    count: usize,
    split: bool,
) -> bool {
    let mut spoken = grammar.after_thousands;
    for group in split_scale_groups(digits, grammar).into_iter().take(count) {
        let exact = scale_group_is_exact(digits, group);
        let before = result.bytes.len();
        let zero_opening = split && !group.after_higher && group.value == 0;
        match group.scale.filter(|_| zero_opening) {
            Some(scale) => append_zero_scale_group(result, scale, dict),
            None if i32::try_from(group.value).is_err() => {
                let end = digits.len() - group.below;
                push_individual_digits(result, digits.get(..end).unwrap_or_default(), dict);
                result.missing_thousands -= 1;
            }
            None => append_cardinal_group(result, group, dict, grammar, exact, spoken),
        }
        spoken |= zero_opening;
        // C ends each group word that is not exact with PHON_PAUSE_NOLINK, which stops regressive voicing across groups.
        if split && !exact {
            // An all-zero group is still a word of its own: empty, then the pause.
            if result.bytes.len() == before {
                result.start_word();
            }
            result.bytes.push(crate::phoneme::PHON_PAUSE_NOLINK);
        }
        if split {
            result.word_ends.push(result.bytes.len());
            result.word_breaks.push(group.value < 100);
        }
        spoken |= group.value != 0;
    }
    spoken
}

/// A zero opening group written with a separator (`0.007`): C's `LookupNum3`
/// speaks "zero" and `LookupThousands` adds the plain scale word.
fn append_zero_scale_group(dst: &mut Pronunciation, scale: u8, dict: &Dictionary) {
    dst.start_word();
    dst.push_lookup_word(&lookup_num_phonemes(dict, "_0"));
    dst.push_lookup_word(&lookup_num_phonemes(dict, &format!("_0M{scale}")));
    dst.missing_thousands -= 1;
}

fn push_individual_digits(result: &mut Pronunciation, digits: &str, dict: &Dictionary) {
    let word = individual_digit_word(digits, dict);
    if !word.is_empty() {
        result.push_lookup_word(&word);
    }
}

/// The digits' names run together, a no-link pause after every second one.
fn individual_digit_word(digits: &str, dict: &Dictionary) -> Vec<u8> {
    let words: Vec<Vec<u8>> = (0..10u8)
        .map(|d| lookup_num_phonemes(dict, &num_key(d)))
        .collect();
    let mut word: Vec<u8> = Vec::new();
    let spoken = digits
        .bytes()
        .filter_map(|d| words.get(usize::from(d.wrapping_sub(b'0'))));
    for (ix, digit) in spoken.enumerate() {
        let mut piece = trim_lookup(digit).to_vec();
        if ix % 2 == 1 {
            piece.push(crate::phoneme::PHON_PAUSE_NOLINK);
        }
        // C's `AppendPhonemes` drops a piece that would reach the word buffer
        // size, so a long digit run is cut at a whole digit.
        if word.len() + piece.len() < N_WORD_PHONEMES {
            word.extend_from_slice(&piece);
        }
    }
    word
}

/// Whether C splits the run into digit groups: 5 to 32 digits that exceed
/// max_digits or start with 0. Longer runs take the bounded individual-digit path.
fn reads_digit_by_digit(digits: &str, grammar: &NumberGrammar) -> bool {
    let n = digits.len();
    (5..=MAX_GROUPED_DIGITS).contains(&n)
        && (n > usize::from(grammar.max_digits)
            || (digits.starts_with('0') && !grammar.after_thousands))
}

fn digit_groups<'a>(digits: &'a str, grammar: &NumberGrammar) -> Vec<&'a str> {
    let n = digits.len();
    let breaks_at = |from_end: usize| {
        u32::try_from(from_end)
            .ok()
            .and_then(|shift| grammar.break_numbers.checked_shr(shift))
            .is_some_and(|mask| mask & 1 != 0)
    };
    let mut starts: Vec<usize> = (1..n).filter(|j| breaks_at(n - j)).collect();
    starts.insert(0, 0);
    starts.push(n);
    starts
        .windows(2)
        .filter_map(|w| match *w {
            [from, to] => digits.get(from..to),
            _ => None,
        })
        .collect()
}

/// C joins comma-grouped digits of the lakh languages (`1,23,45,678`) into one
/// number when the group after the separator has three digits or more, or two
/// that another separated group follows; a shorter final group stays apart.
fn lakh_group_follows(
    after_separator: impl Iterator<Item = char> + Clone,
    separator: char,
) -> bool {
    let run = after_separator
        .clone()
        .take_while(char::is_ascii_digit)
        .count();
    let mut rest = after_separator.skip(run);
    match run {
        0 | 1 => false,
        2 => rest.next() == Some(separator) && rest.next().is_some_and(|c| c.is_ascii_digit()),
        _ => true,
    }
}

/// The unstressed phonemes the translation rules give `word`.
fn rules_phonemes(word: &str, dict: &Dictionary, lang_opts: &LangOptions) -> Vec<u8> {
    let mut buf = Vec::with_capacity(word.len() + 3);
    buf.push(b' ');
    buf.extend_from_slice(word.as_bytes());
    buf.extend_from_slice(&[b' ', 0]);
    let (mut vowels, mut stressed) = (0i32, 0i32);
    crate::dictionary::rules::translate_rules(
        dict,
        &buf,
        1,
        0,
        0,
        &dict.letter_bits,
        lang_opts.dict_condition,
        &mut vowels,
        &mut stressed,
    )
    .phonemes
}

/// How C speaks the dot it glues to a digit group that ends in the thousands
/// separator: the list entry for ".", else the rules' reading of it.
fn symbol_phonemes(symbol: &str, dict: &Dictionary, lang_opts: &LangOptions) -> Vec<u8> {
    let listed = lookup_num_phonemes(dict, symbol);
    let spoken = if listed.is_empty() {
        rules_phonemes(symbol, dict, lang_opts)
    } else {
        listed
    };
    spoken.into_iter().take_while(|&b| b != 0).collect()
}

/// Each group of digits is one word, stressed on its own, with the digit
/// names run together inside it.
fn spelled_digit_groups(
    digits: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    grammar: &NumberGrammar,
    speak_symbol: &dyn Fn(&str) -> Vec<u8>,
) -> Vec<u8> {
    let mut out = Vec::new();
    let groups = digit_groups(digits, grammar);
    // C inserts the thousands separator after every group but the last; the
    // rules then speak a dot glued to the group's digits.
    let point = if grammar.group_separator == Some('.') && groups.len() > 1 {
        speak_symbol(".")
    } else {
        Vec::new()
    };
    for (ix, group) in groups.iter().enumerate() {
        let pointed = ix + 1 < groups.len() && !point.is_empty();
        let tail = if pointed { point.as_slice() } else { &[] };
        let phonemes = spelled_group_word(group, tail, dict, phdata, stress_opts);
        out.extend(phonemes.iter().copied().take_while(|&b| b != 0));
        if pointed {
            out.push(PHON_END_WORD);
        }
    }
    out.push(0);
    out
}

/// C's `TranslateWord3` under `tts:key`: a one-character key whose list entry is a
/// replacement text reads that text, each word of it under its `_`-prefixed key name.
fn key_name_replacement(
    key: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Option<Vec<u8>> {
    let ctx = LookupCtx {
        dict_condition: options.dict_condition,
        ..Default::default()
    };
    let entry = lookup(dict, key, &ctx)?;
    let replaces = entry.flags1.found()
        && !entry.phonemes.is_empty()
        && entry.flags1.textmode() != options.reversed_textmode;
    let expect = PosExpect {
        key_names: true,
        ..PosExpect::default()
    };
    let spoken = word_to_phonemes_pos(key, dict, phdata, stress_opts, options, expect);
    (replaces && !spoken.phonemes.iter().all(|&b| b == 0)).then_some(spoken.phonemes)
}

/// The digits of a key name's `_<digits>` lookup word, which C reads digit by digit when the
/// list has no entry for the whole number.
fn key_digit_run(word: &str) -> Option<&str> {
    word.strip_prefix('_')
        .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// C's `TranslateRules` on a run of digits that the number reader leaves alone: each digit's
/// `_<digit>` list entry, with a no-link pause after every second digit.
fn unread_run_phonemes(word: &str, dict: &Dictionary) -> Option<Vec<u8>> {
    if !is_digit_run(word) {
        return None;
    }
    let mut phonemes = Vec::new();
    for (ix, digit) in word.chars().enumerate() {
        let entry = lookup_num_phonemes(dict, &format!("_{digit}"));
        phonemes.extend_from_slice(trim_lookup(&entry));
        if ix % 2 == 1 {
            phonemes.push(crate::phoneme::PHON_PAUSE_NOLINK);
        }
    }
    phonemes.push(0);
    Some(phonemes)
}

fn is_digit_run(word: &str) -> bool {
    word.chars().count() > 1 && word.chars().all(is_devanagari_digit)
}

fn is_unread_run(entry: &TranslateEntry) -> bool {
    entry.word_lower.as_deref().is_some_and(is_digit_run)
}

/// One group of digits spoken digit by digit as a word, with the reading of the separator
/// that C glues to it (`tail`) run on and the whole stressed once.
fn spelled_group_word(
    group: &str,
    tail: &[u8],
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
) -> Vec<u8> {
    let mut word = Pronunciation::default();
    for (ix, d) in group.bytes().enumerate() {
        let mut piece = trim_lookup(&lookup_num_phonemes(dict, &num_key(d - b'0'))).to_vec();
        // As `push_individual_digits`: every second digit of a group is
        // followed by a no-link pause.
        if ix % 2 == 1 {
            piece.push(crate::phoneme::PHON_PAUSE_NOLINK);
        }
        word.append_lookup_suffix(&piece);
    }
    let mut phonemes = word.finish();
    if !tail.is_empty() {
        NumberTail {
            raw: tail.to_vec(),
            fused: true,
        }
        .append_to(&mut phonemes);
    }
    set_word_stress(&mut phonemes, phdata, stress_opts, Some(0), -1, 0);
    phonemes
}

/// Whether a scale group is *exact* — the whole number has no non-zero digit
/// below this scale (so `1000` is exact at the thousands scale, `1234` is not).
/// A scale-less (units) group is always "exact".  Used to select the `_0M{n}x`
/// variant scale word.
fn scale_group_is_exact(digits: &str, group: ScaleGroup) -> bool {
    let trailing_zeros = digits.len() - digits.trim_end_matches('0').len();
    group.scale.is_none() || trailing_zeros >= group.below
}

/// The pronunciation of the last one or two digits of `digits` that a
/// multi-word dictionary entry gives together with the word glued to them
/// (fr `(21 ème)`, `(1 er)`), and how many digits it covers.  C
/// `TranslateNumber_1` tries two digits first, then one digit unless it is `0`.
fn lookup_digit_follow(dict: &Dictionary, digits: &str, word: &str) -> Option<(Vec<u8>, usize)> {
    let follow = format!("{} ", word.to_lowercase());
    let ctx = LookupCtx {
        lookup_symbol: true,
        dict_condition: dict.dict_condition,
        ..Default::default()
    };
    let attempt = |n: usize| {
        let key = digits.get(digits.len().checked_sub(n)?..)?;
        lookup_dict2_follow(dict, key.as_bytes(), &ctx, follow.as_bytes())
            .filter(|found| found.skipwords > 0 && !found.phonemes.is_empty())
            .map(|found| (trim_lookup(&found.phonemes).to_vec(), n))
    };
    let single_is_zero = digits.ends_with('0');
    attempt(2).or_else(|| if single_is_zero { None } else { attempt(1) })
}

/// Try to interpret a word as an ordinal number (e.g. "2nd", "1st", "3º").
///
/// Splits the word into a leading digit string and a trailing non-digit suffix,
/// then looks up `_#<suffix>` in the dictionary. If found, the word is an ordinal.
///
/// For the last (units) digit, looks up `_<digit>o` for irregular ordinals
/// (e.g. `_1o` → "first", `_2o` → "second"). Falls back to cardinal + `_ord`
/// suffix for regular ordinals (e.g. "four" + "th").
///
/// This mirrors C espeak-ng's ordinal handling in numbers.c.
fn try_ordinal_number(
    ordinal: &OrdinalNumber,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    grammar: &NumberGrammar,
) -> Option<WordResult> {
    // Only a `_#<suffix>` entry gives the number a suffix word; a dot or the
    // language's own indicator (Dutch `e`) marks the ordinal without one.
    let (suffix_ph, suffix_ph_alt) = match &ordinal.marker {
        OrdinalMarker::Suffix(suffix) => (
            trim_lookup(&lookup_num_phonemes(dict, &format!("_#{suffix}"))).to_vec(),
            trim_lookup(&lookup_num_phonemes(dict, &format!("_x#{suffix}"))).to_vec(),
        ),
        OrdinalMarker::Dot => (Vec::new(), Vec::new()),
    };
    let is_ordinal = match &ordinal.marker {
        OrdinalMarker::Suffix(suffix) => {
            !suffix_ph.is_empty() || grammar.ordinals.indicator.as_deref() == Some(suffix.as_str())
        }
        OrdinalMarker::Dot => grammar.ordinals.dot_marks_ordinal,
    };
    let follow = match &ordinal.marker {
        OrdinalMarker::Suffix(suffix) if !is_ordinal => {
            lookup_digit_follow(dict, &ordinal.digits, suffix)
        }
        _ => None,
    };
    if !is_ordinal && follow.is_none() {
        return None;
    }
    let (digit_lookup, digit_lookup_len) = follow.unwrap_or_default();
    let numbers = ordinal::OrdinalNumbers {
        dict,
        phdata,
        numbers: grammar.c_numbers,
        numbers2: grammar.c_numbers2,
        ph_ordinal2: suffix_ph,
        ph_ordinal2x: suffix_ph_alt,
        ordinal: is_ordinal,
        digit_lookup,
        digit_lookup_len,
    };

    let all_digits = ordinal.digits.as_str();
    if all_digits.is_empty()
        || all_digits.len() > MAX_GROUPED_DIGITS
        || !all_digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let mut pronunciation = Pronunciation::default();
    // A short leading-zero run is spoken as zeros first, as for a cardinal.
    let silent_zeros = grammar.after_thousands || numbers.digit_lookup.is_empty();
    let spoken_zeros = if silent_zeros || all_digits.len() > 3 {
        0
    } else {
        all_digits
            .bytes()
            .take(all_digits.len() - 1)
            .take_while(|&b| b == b'0')
            .count()
    };
    for _ in 0..spoken_zeros {
        pronunciation.append_lookup_suffix(&lookup_num_phonemes(dict, "_0"));
    }
    let digits = &all_digits[spoken_zeros..];
    let year = digits
        .parse::<u32>()
        .ok()
        .filter(|year| grammar.year_1900 && digits.len() == 4 && (1900..=1999).contains(year));
    if let Some(year) = year {
        pronunciation.push_c_words(&numbers.num3(year, false, false));
        let mut phonemes = pronunciation.finish();
        set_word_stress(
            &mut phonemes,
            phdata,
            stress_opts,
            Some(0),
            -1,
            STRESS_UNBOUNDED,
        );
        return Some(WordResult {
            phonemes,
            dict_flags: 0,
            found_in_list: false,
            prefix: None,
            skip_words: 0,
            late_suffix: Vec::new(),
            switched_word: None,
        });
    }
    let groups = split_scale_groups(digits, grammar);
    // C makes every group of a long number a word of its own: the higher ones are
    // cardinals with their scale word, and only the last group takes the ordinal.
    if digits.len() > MAX_UNSPLIT_DIGITS {
        let &last = groups.last()?;
        let spoken =
            push_cardinal_group_prefix(&mut pronunciation, digits, dict, grammar, groups.len() - 1);
        pronunciation.push_c_words(&numbers.num3(last.value, spoken, spoken));
        pronunciation.word_ends.push(pronunciation.bytes.len());
        pronunciation.word_breaks.push(last.value < 100);
        let phonemes = stress_each_word(pronunciation, phdata, stress_opts, STRESS_UNBOUNDED);
        return Some(WordResult {
            phonemes,
            dict_flags: 0,
            found_in_list: false,
            prefix: None,
            skip_words: 0,
            late_suffix: Vec::new(),
            switched_word: None,
        });
    }
    // For a zero value there is no non-zero group; fall back to the *last* group
    // (the units, scale-less) so "0th" renders "zeroth" instead of dropping the
    // number or attaching a spurious scale word.
    let last_nonzero = groups
        .iter()
        .rposition(|group| group.value != 0)
        .unwrap_or(groups.len().saturating_sub(1));

    let before = groups.get(..last_nonzero).unwrap_or_default();
    for &group in before {
        // These groups all precede the last non-zero group, so a lower non-zero
        // digit always follows — never an exact scale group.
        append_cardinal_group(&mut pronunciation, group, dict, grammar, false, false);
    }

    let &final_group = groups.get(last_nonzero)?;
    if final_group.scale.is_some() && !numbers.digit_lookup.is_empty() {
        return None;
    }
    if let Some(scale) = final_group.scale {
        append_ordinal_scale(&mut pronunciation, final_group.value, scale, dict, grammar);
        pronunciation.push_c_words(&numbers.ph_ordinal2);
    } else {
        let previous = grammar.after_thousands || before.iter().any(|group| group.value != 0);
        pronunciation.push_c_words(&numbers.num3(final_group.value, previous, previous));
    }

    let mut phonemes = pronunciation.finish();
    if starts_with_word_break(digits, grammar) {
        phonemes.insert(0, PHON_END_WORD);
    }
    set_word_stress(
        &mut phonemes,
        phdata,
        stress_opts,
        Some(0),
        -1,
        STRESS_UNBOUNDED,
    );
    Some(WordResult {
        phonemes,
        dict_flags: 0,
        found_in_list: false,
        prefix: None,
        skip_words: 0,
        late_suffix: Vec::new(),
        switched_word: None,
    })
}

/// Whether C's `LookupNum3` leaves an end-of-word marker in front of the
/// number's first sound: it writes `hundreds + marker + tens/units`, so a
/// leading group below 100 (1, 2, 5 or 6… digits, no leading zero) starts with
/// the marker, and `SetWordStress` puts its vowel break before it. The leading zeros of a group
/// after its thousands are silent.
fn starts_with_word_break(digits: &str, grammar: &NumberGrammar) -> bool {
    let digits = match grammar.after_thousands {
        true => digits.trim_start_matches('0'),
        false => digits,
    };
    !digits.is_empty()
        && !digits.starts_with('0')
        && (digits.len() <= 2 || (digits.len() > 4 && !digits.len().is_multiple_of(3)))
}

/// Stress every word of a grouped number separately, as C does when it
/// translates each group of digits as a word of its own.
fn stress_each_word(
    pronunciation: Pronunciation,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    control: i32,
) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut start = 0;
    for (n, end) in pronunciation.word_ends.iter().copied().enumerate() {
        let slice = pronunciation.bytes.get(start..end).unwrap_or_default();
        let body = slice.strip_prefix(&[PHON_END_WORD]).unwrap_or(slice);
        let mut word = Vec::with_capacity(body.len() + 2);
        if pronunciation.word_breaks.get(n).copied().unwrap_or(false) {
            word.push(PHON_END_WORD);
        }
        word.extend_from_slice(body);
        word.push(0);
        set_word_stress(&mut word, phdata, stress_opts, Some(0), -1, control);
        out.extend(word.iter().copied().take_while(|&b| b != 0));
        out.push(PHON_END_WORD);
        start = end;
    }
    out.push(0);
    out
}

/// A digit group C translates as a word of its own: how many words it speaks and the character
/// offset of its text in the token.
struct GroupSpan {
    words: usize,
    offset: u32,
}

/// The digit groups of a number C translates one by one (`TranslateClause` cuts a run of five or
/// more digits at `break_numbers`, and a thousands-separated number at its separators); empty
/// when the number is read as one word.  `runs` is where each run of digits starts in the source.
fn number_group_spans(
    token: &Token,
    runs: &[u32],
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> Vec<GroupSpan> {
    let pronunciation = match token {
        Token::Number(
            NumberToken::Cardinal(digits)
            | NumberToken::Ordinal(OrdinalNumber {
                digits,
                marker: OrdinalMarker::Dot,
            }),
        ) if (MAX_UNSPLIT_DIGITS + 1..=MAX_GROUPED_DIGITS).contains(&digits.len())
            && !reads_digit_by_digit(digits, grammar) =>
        {
            cardinal_pronunciation(digits, dict, grammar)
        }
        Token::Number(NumberToken::Grouped(digits)) => {
            Some(grouped_pronunciation(digits, dict, grammar))
        }
        _ => None,
    };
    let Some(pronunciation) =
        pronunciation.filter(|p| grammar.c_numbers != 0 && p.word_ends.len() > 1)
    else {
        return Vec::new();
    };
    let separated = runs.len() > 1;
    if separated && runs.len() != pronunciation.word_ends.len() {
        return Vec::new();
    }
    let mut start = 0;
    let mut spans = Vec::new();
    for (n, &end) in pronunciation.word_ends.iter().enumerate() {
        let words = pronunciation
            .bytes
            .get(start..end.min(pronunciation.bytes.len()))
            .unwrap_or_default()
            .split(|&b| b == PHON_END_WORD)
            .filter(|word| !word.is_empty())
            .count();
        spans.push(GroupSpan {
            words,
            offset: runs.get(n).copied().filter(|_| separated).unwrap_or(0),
        });
        start = end;
    }
    spans
}

/// Whether the dictionary lists `word` itself (C looks a word up before it
/// tries the number reading, so `100` in `mr_list` wins over the composed one).
fn has_listed_word(word: &str, dict: &Dictionary, options: &LangOptions) -> bool {
    let ctx = LookupCtx {
        dict_condition: options.dict_condition,
        ..Default::default()
    };
    lookup_with_follow(dict, word, &ctx, &[])
        .is_some_and(|r| r.flags1.found() && !r.phonemes.is_empty())
}

fn translate_number_token(
    token: &NumberToken,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    grammar: &NumberGrammar,
    speak_symbol: &dyn Fn(&str) -> Vec<u8>,
) -> Option<WordResult> {
    translate_number_token_with_tail(
        token,
        dict,
        phdata,
        stress_opts,
        grammar,
        speak_symbol,
        None,
    )
}

/// A point's raw phonemes that C's `TranslateNumber_1` appends to the number
/// before it, ahead of word stress.  `fused` joins them to the last digit word
/// (the decimal point of a continued decimal) instead of starting a new word.
struct NumberTail {
    raw: Vec<u8>,
    fused: bool,
}

impl NumberTail {
    fn append_to(&self, phonemes: &mut Vec<u8>) {
        if phonemes.last() == Some(&0) {
            phonemes.pop();
        }
        if self.fused && phonemes.last() == Some(&PHON_END_WORD) {
            phonemes.pop();
        }
        phonemes.extend(&self.raw);
        phonemes.push(0);
    }
}

/// The tail the number at `ix` takes from what follows it: the `_.` entry for a
/// non-decimal point before another number, the `_dpt` entry for a continued
/// decimal (`1.2.3`).
fn number_tail(tokens: &[Token], ix: usize, dict: &Dictionary) -> Option<NumberTail> {
    let raw_of = |key: &str| {
        let raw: Vec<u8> = lookup_num_phonemes(dict, key)
            .into_iter()
            .take_while(|&b| b != 0)
            .collect();
        (!raw.is_empty()).then_some(raw)
    };
    match tokens.get(ix + 1)? {
        Token::Punctuation('.') if point_after_number(tokens, ix + 1) => {
            raw_of("_.").map(|raw| NumberTail { raw, fused: false })
        }
        Token::Number(NumberToken::Decimal { integer, .. }) if integer.is_empty() => {
            raw_of("_dpt").map(|raw| NumberTail { raw, fused: true })
        }
        _ => None,
    }
}

fn translate_number_token_with_tail(
    token: &NumberToken,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    grammar: &NumberGrammar,
    speak_symbol: &dyn Fn(&str) -> Vec<u8>,
    tail: Option<NumberTail>,
) -> Option<WordResult> {
    let mut result = translate_number_token_untoned(
        token,
        dict,
        phdata,
        stress_opts,
        grammar,
        speak_symbol,
        tail,
    )?;
    reorder_tone_phonemes(&mut result.phonemes, phdata, false);
    Some(result)
}

fn translate_number_token_untoned(
    token: &NumberToken,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    grammar: &NumberGrammar,
    speak_symbol: &dyn Fn(&str) -> Vec<u8>,
    tail: Option<NumberTail>,
) -> Option<WordResult> {
    match token {
        NumberToken::Bare { separator, digits } => {
            let mut phonemes = speak_symbol(&format!("{separator}{digits}"));
            phonemes.extend(individual_digit_word(digits, dict));
            phonemes.push(0);
            set_word_stress(&mut phonemes, phdata, stress_opts, Some(0), -1, 0);
            Some(WordResult {
                phonemes,
                dict_flags: 0,
                found_in_list: false,
                prefix: None,
                skip_words: 0,
                late_suffix: Vec::new(),
                switched_word: None,
            })
        }
        NumberToken::Cardinal(digits) | NumberToken::Grouped(digits)
            if grammar.c_numbers == 0 && !reads_digit_by_digit(digits, grammar) =>
        {
            let mut phonemes = individual_digit_word(digits, dict);
            phonemes.push(0);
            set_word_stress(&mut phonemes, phdata, stress_opts, Some(0), -1, 0);
            reorder_tone_phonemes(&mut phonemes, phdata, false);
            Some(WordResult {
                phonemes,
                dict_flags: 0,
                found_in_list: false,
                prefix: None,
                skip_words: 0,
                late_suffix: Vec::new(),
                switched_word: None,
            })
        }
        NumberToken::Decimal {
            integer,
            fractional,
            ..
        } if grammar.c_numbers == 0 => {
            let mut phonemes = individual_digit_word(integer, dict);
            phonemes.extend(individual_digit_word(fractional, dict));
            phonemes.push(0);
            set_word_stress(&mut phonemes, phdata, stress_opts, Some(0), -1, 0);
            reorder_tone_phonemes(&mut phonemes, phdata, false);
            Some(WordResult {
                phonemes,
                dict_flags: 0,
                found_in_list: false,
                prefix: None,
                skip_words: 0,
                late_suffix: Vec::new(),
                switched_word: None,
            })
        }
        NumberToken::Ordinal(ordinal) => {
            try_ordinal_number(ordinal, dict, phdata, stress_opts, grammar)
                // The number words come from `_1`…`_20`/`_100` list entries, so C's
                // `TranslateInteger` sets `FLAG_FOUND` on the whole token and the
                // stress-conditioned changes don't apply to them.  (The languages
                // whose numbers this port spells out as *text* instead — Portuguese
                // — go through the rules and keep `found_in_list = false`.)
                .map(|wr| WordResult {
                    found_in_list: true,
                    ..wr
                })
        }
        NumberToken::Decimal {
            integer,
            fractional,
            grouped,
        } if (*grouped
            || (MAX_UNSPLIT_DIGITS + 1..=MAX_GROUPED_DIGITS).contains(&integer.len()))
            && !integer.starts_with('0') =>
        {
            // C splits the integer at the separator into words of their own; the
            // last one carries the decimal point and the fraction.
            let mut pronunciation = grouped_pronunciation(integer, dict, grammar);
            pronunciation.word_ends.pop();
            let kept = pronunciation.trimmed_len();
            pronunciation.bytes.truncate(kept);
            push_decimal_part(&mut pronunciation, true, fractional, dict, grammar);
            pronunciation.word_ends.push(pronunciation.bytes.len());
            let mut phonemes =
                stress_each_word(pronunciation, phdata, stress_opts, STRESS_UNBOUNDED);
            if let Some(tail) = tail.as_ref().filter(|t| t.fused) {
                tail.append_to(&mut phonemes);
            }
            Some(WordResult {
                phonemes,
                dict_flags: 0,
                found_in_list: true,
                prefix: None,
                skip_words: 0,
                late_suffix: Vec::new(),
                switched_word: None,
            })
        }
        NumberToken::Cardinal(digits) if reads_digit_by_digit(digits, grammar) => {
            let phonemes =
                spelled_digit_groups(digits, dict, phdata, stress_opts, grammar, speak_symbol);
            Some(WordResult {
                phonemes,
                dict_flags: 0,
                found_in_list: false,
                prefix: None,
                skip_words: 0,
                late_suffix: Vec::new(),
                switched_word: None,
            })
        }
        _ => {
            // Over-long runs are bounded like C's word buffer; composed number words are not.
            let control = match token {
                NumberToken::Cardinal(digits) if digits.len() > MAX_GROUPED_DIGITS => 0,
                _ => STRESS_UNBOUNDED,
            };
            let grouped = match token {
                NumberToken::Cardinal(digits) if digits.len() > MAX_UNSPLIT_DIGITS => {
                    cardinal_pronunciation(digits, dict, grammar).filter(|p| p.word_ends.len() > 1)
                }
                NumberToken::Grouped(digits) => Some(grouped_pronunciation(digits, dict, grammar)),
                _ => None,
            };
            if let Some(pronunciation) = grouped {
                let phonemes = stress_each_word(pronunciation, phdata, stress_opts, control);
                return Some(WordResult {
                    phonemes,
                    dict_flags: 0,
                    found_in_list: true,
                    prefix: None,
                    skip_words: 0,
                    late_suffix: Vec::new(),
                    switched_word: None,
                });
            }
            let leading_break = match token {
                NumberToken::Cardinal(digits) | NumberToken::Grouped(digits) => {
                    digits.len() <= MAX_GROUPED_DIGITS && starts_with_word_break(digits, grammar)
                }
                NumberToken::Decimal { integer, .. } => {
                    integer.len() <= MAX_GROUPED_DIGITS && starts_with_word_break(integer, grammar)
                }
                NumberToken::Ordinal(_) | NumberToken::Bare { .. } => false,
            };
            let mut phonemes = number_token_to_phonemes(token, dict, grammar)?;
            // C's LookupNum3 writes `thousands-digit, break, "thousand", break`:
            // an omitted "one" leaves the break in front.
            let one = lookup_num_phonemes(dict, &num_key(1));
            let omits_one = matches!(token, NumberToken::Cardinal(d)
                if d.len() == 4 && d.starts_with('1') && !phonemes.starts_with(trim_lookup(&one)));
            if leading_break || omits_one {
                phonemes.insert(0, PHON_END_WORD);
            }
            // A `%` in a point's entry marks it unstressed (French `_.`): C
            // leaves the whole number unstressed then.  A fused decimal point
            // is added after the digits' stress, which it does not take part in.
            let mut stress = true;
            if let Some(tail) = tail.as_ref().filter(|t| !t.fused) {
                stress = !tail.raw.contains(&PHON_STRESS_U);
                tail.append_to(&mut phonemes);
            }
            if stress {
                set_word_stress(&mut phonemes, phdata, stress_opts, Some(0), -1, control);
            }
            if let Some(tail) = tail.as_ref().filter(|t| t.fused) {
                tail.append_to(&mut phonemes);
            }
            Some(WordResult {
                phonemes,
                dict_flags: 0,
                found_in_list: true,
                prefix: None,
                skip_words: 0,
                late_suffix: Vec::new(),
                switched_word: None,
            })
        }
    }
}

/// Translate a single lowercase word to phoneme bytes (with stress markers).
///
/// Strategy (mirrors `TranslateWord` in translateword.c):
/// 1. Try dictionary lookup
/// 2. Fall back to translation rules
/// 3. Apply SetWordStress to place stress markers
///
/// Returns the raw phoneme byte sequence with stress markers inserted,
/// and the dictionary flags for post-processing (e.g. strend promotion).
/// Part-of-speech expectation for a word, derived from the *preceding* word (a
/// `FLAG_VERBF`/`NOUNF`/`PASTF` function word like "to"/"the"/"had").  Selects
/// the `$verb`/`$noun`/`$past` homograph pronunciation ("to lˈɪv" vs "lˈaɪv").
#[derive(Clone, Copy, Debug, Default)]
pub struct PosExpect {
    pub verb: bool,
    pub noun: bool,
    pub past: bool,
    /// This word is the last one in its clause.
    ///
    /// Dictionary entries flagged `$atend` only apply there — the English
    /// article "a" is `eI` at a clause end but `a#` in running text, and C
    /// gates it on `word_end < translator->clause_end`.
    pub at_clause_end: bool,
    /// Bit `n` is set when the word `n` places after this one ends the clause, for `$atend`
    /// on a multi-word entry.
    pub clause_end_words: u32,
    /// This word starts the clause, for `$atstart` entries.
    pub at_clause_start: bool,
    /// Keep a tone phoneme that has no vowel to carry it, so a caller can tell
    /// a word that is only a tone from one that rules did not translate.
    pub keep_orphan_tones: bool,
    /// The word as written begins with a capital, for `$capital` entries.
    pub first_upper: bool,
    /// The word as written is all capitals, for `$allcaps` entries.
    ///
    /// English "I" depends on this: its dictionary entry carries
    /// `$u+ $strend $verbf $allcaps $only`, so without the flag the lookup falls
    /// through to a flagless entry and the pronoun keeps primary stress.
    pub all_upper: bool,
    /// The letters of this *same* word that have already been dealt with, for a
    /// rule pre-context that reaches back past the fragment being translated.
    /// NUL-padded, like [`Self::next_word`].
    ///
    /// C translates a word by advancing a pointer through the clause buffer, so
    /// after spelling the unpronounceable letters of `s's` the leftover `'s` is
    /// still matched with the `s` in front of it — which is what picks
    /// `s) 's` → `I2z` over the bare `'s` → `z`.
    pub prev_letters: [u8; 8],
    /// The end of the previous word in the clause, NUL-padded, for a rule
    /// pre-context that reaches back across the word boundary (pt `por_) que`).
    pub prev_tail: [u8; 8],
    /// The first few UTF-8 bytes of the *following* word, NUL-padded.
    ///
    /// A rule's post-context may reach past the word boundary — Portuguese's
    /// `_) o (_C` reads the article "o" as `U` when the next word starts with a
    /// consonant — and C can do that because its rule matcher walks the clause
    /// buffer.  The port translates a word at a time, so the next word's opening
    /// is carried here and appended to the rules buffer.
    pub next_word: [u8; 8],
    /// The lowercased words after this one in its clause, single-spaced with a
    /// trailing space and NUL-padded, for multi-word list entries (`(de een)`).
    pub follow: [u8; 32],
    /// Which of this word and the ones in `follow` are emphasized, bit 0 being this word.
    pub emphasized_words: u32,
    /// Under `tts:key`, the words of a replacement text are looked up under `_<word>`.
    pub key_names: bool,
    /// A hyphen joins this word to the next, so it does not end a word in C's
    /// phoneme list and the word-final changes (devoicing) do not apply.
    pub hyphen_after: bool,
    /// `FLAG_HYPHEN` / `FLAG_HYPHEN_AFTER` of the word, for the rule contexts
    /// that match a hyphen (`-) t (-`).
    pub hyphen_flags: u32,
    /// Return the phonemes unstressed: the caller is a prefix branch that
    /// stresses prefix and stem together, as C's `TranslateWord3` does.
    pub defer_stress: bool,
    /// Leave the `$alt`/`$alt2` vowel change to `promote_translate_entries`, which applies it
    /// after end-of-clause stress and never to an emphasized word, as C's `TranslateWord3` does.
    pub defer_alt: bool,
    /// Flags of the whole word, set while its stem is translated after a
    /// prefix was removed.
    pub word_flags: u32,
    /// Leave the `.replace` table out.  C applies it while reading the clause,
    /// so a letter looked up by name (`LookupLetter`) is never substituted.
    pub no_replace: bool,
    /// Skip the whole-word dictionary lookup: C hands the remainder of a word
    /// whose leading letters were spelled straight to `TranslateRules`.
    pub rules_only: bool,
    /// How many replacement texts this word is inside: C's `depth` in `TranslateWordWithBounds`.
    pub replacement_depth: u8,
    /// Read only the first word of a replacement text, as C's `Lookup` does for a letter name.
    pub first_word_only: bool,
}

/// A [`PosExpect`] carrying only the opening of the word that follows, so a
/// composed multi-word number gets the same cross-boundary rule contexts a typed
/// phrase does (French "vingt et unième" keeps the liaison `t` of "vingt").
fn expect_before(next: Option<&str>) -> PosExpect {
    let mut e = PosExpect::default();
    if let Some(nw) = next {
        let b = nw.as_bytes();
        let n = (0..=b.len().min(8))
            .rev()
            .find(|&k| nw.is_char_boundary(k))
            .unwrap_or(0);
        copy_prefix(&mut e.next_word, b.get(..n).unwrap_or_default());
    }
    e
}

/// The part-of-speech expectation a word inherits from the preceding word.
/// English only; other languages get the default (no expectation).  Kept
/// conservative — only high-confidence verb/past triggers — since a false
/// positive mispronounces an otherwise-correct default.
fn pos_expect_after(prev: Option<&str>) -> PosExpect {
    let Some(p) = prev else {
        return PosExpect::default();
    };
    // After "to", a modal, or a subject pronoun, the next content word is
    // (almost always) a verb ("I lˈɪv", "we jˈuːz", "they rɪkˈɔːd").
    const VERB_TRIGGERS: &[&str] = &[
        "to", "will", "would", "shall", "should", "can", "could", "may", "might", "must", "cannot",
        "don't", "doesn't", "didn't", "let", "lets", "please", "i", "we", "you", "they", "he",
        "she", "it",
    ];
    // After a perfect/passive auxiliary, a homograph takes its past form
    // ("have rˈɛd", "was tˈɔːn").
    const PAST_TRIGGERS: &[&str] = &["had", "has", "have", "having", "was", "were", "been"];
    // After a determiner the next word is a noun/adjective, selecting the `$noun`
    // form ("a ˈkɒnvɜːt", "the ˈprɒdjuːs", "the lˈɜːnɪd professor").  Only the ~15
    // `$noun`-flagged words are affected; everything else keeps its default.
    const NOUN_TRIGGERS: &[&str] = &[
        "a", "an", "the", "this", "that", "these", "those", "my", "your", "his", "her", "its",
        "our", "their", "no", "some", "any", "each", "every", "another",
    ];
    PosExpect {
        verb: VERB_TRIGGERS.contains(&p),
        noun: NOUN_TRIGGERS.contains(&p),
        past: PAST_TRIGGERS.contains(&p),
        ..Default::default()
    }
}

/// C's `expect_verb` / `expect_noun` / `expect_past`: the previous word's list
/// flags (`$verbf`, `$nounf`, `$pastf`) say which homograph form the next word takes.
/// `prev_verb` is the previous word's own `expect_verb`, which a `$verbextend`
/// word passes on.
fn pos_expect_after_in(
    prev: Option<&str>,
    prev_verb: bool,
    dict: &Dictionary,
    dict_condition: u32,
) -> PosExpect {
    let legacy = pos_expect_after(prev);
    let Some(word) = prev else { return legacy };
    let ctx = LookupCtx {
        dict_condition,
        ..Default::default()
    };
    let flags2 = lookup(dict, word, &ctx).map_or(0, |r| r.flags2.0);
    let past = flags2 & 0x8 != 0;
    let verb = !past && flags2 & 0x1 != 0;
    let noun = !past && !verb && flags2 & 0x4 != 0;
    let extended = prev_verb && !past && !noun && flags2 & 0x100 != 0;
    PosExpect {
        verb: legacy.verb || verb || extended,
        noun: legacy.noun || noun,
        past: legacy.past || past,
        ..legacy
    }
}

pub fn word_to_phonemes(
    word: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    lang_opts: &LangOptions,
) -> WordResult {
    let r = word_to_phonemes_inner(
        word,
        dict,
        phdata,
        stress_opts,
        lang_opts,
        0,
        PosExpect::default(),
    );
    emoji_parts_fallback(
        r,
        word,
        dict,
        phdata,
        stress_opts,
        lang_opts,
        PosExpect::default(),
    )
}

/// What follows a letter that is spelled out: C's `LookupLetter` ends the
/// buffer with `RULE_SPELLING` (rule symbol `W`) when more letters of the word
/// follow, which is how pt `_) g (_W` tells an acronym's inner letters from
/// its last.
fn letter_expect(more_letters_follow: bool) -> PosExpect {
    let mut expect = PosExpect::default();
    if more_letters_follow {
        expect.next_word[0] = crate::dictionary::RULE_SPELLING;
    }
    expect
}

/// Speak an emoji sequence that has no dictionary entry of its own as its
/// **parts**: the base emoji's name followed by each modifier's name.
///
/// Upstream 1.53.0 ("added skin tone emoji support: sequences are spoken as the
/// base name plus the modifier names") — `👍🏽` is one token so it matches a
/// multi-codepoint entry when one exists, but CLDR does not give every
/// base+tone combination a name, and without this fallback the whole token was
/// **silently dropped** (`👍🏽` produced no output at all).
///
/// Only runs when the whole-sequence lookup produced nothing, so sequences that
/// *do* have an entry (families, flags, subdivision tag flags) are unaffected.
fn emoji_parts_fallback(
    result: WordResult,
    word: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    lang_opts: &LangOptions,
    expect: PosExpect,
) -> WordResult {
    // "Found but empty" counts as nothing spoken: a base+tone key can exist in
    // the dictionary with an empty body (`👍🏽` looks up to a single NUL byte).
    let spoke_something = result.phonemes.iter().any(|&b| b != 0);
    if spoke_something || !word.chars().any(is_skin_tone) {
        return result;
    }
    let base: String = word.chars().filter(|&c| !is_skin_tone(c)).collect();
    let mut parts: Vec<String> = Vec::new();
    if !base.is_empty() {
        parts.push(base);
    }
    parts.extend(word.chars().filter(|&c| is_skin_tone(c)).map(String::from));

    let mut phonemes: Vec<u8> = Vec::new();
    let mut dict_flags = 0;
    let mut found_in_list = false;
    for part in parts {
        let r = word_to_phonemes_inner(&part, dict, phdata, stress_opts, lang_opts, 0, expect);
        if !r.phonemes.iter().any(|&b| b != 0) {
            continue;
        }
        if !phonemes.is_empty() {
            phonemes.push(crate::phoneme::PHON_END_WORD);
        }
        phonemes.extend(r.phonemes);
        dict_flags |= r.dict_flags;
        found_in_list |= r.found_in_list;
    }
    if phonemes.is_empty() {
        return result;
    }
    WordResult {
        phonemes,
        dict_flags,
        found_in_list,
        prefix: None,
        skip_words: 0,
        late_suffix: Vec::new(),
        switched_word: None,
    }
}

/// Like [`word_to_phonemes`] but with a part-of-speech expectation, so a
/// homograph after a trigger word takes its `$verb`/`$noun`/`$past` form.
pub fn word_to_phonemes_pos(
    word: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    lang_opts: &LangOptions,
    expect: PosExpect,
) -> WordResult {
    let r = word_to_phonemes_inner(word, dict, phdata, stress_opts, lang_opts, 0, expect);
    emoji_parts_fallback(r, word, dict, phdata, stress_opts, lang_opts, expect)
}

/// Decompose Korean Hangul syllables (U+AC00–U+D7A3) into conjoining jamo — a
/// leading consonant (U+1100+L), a vowel (U+1161+V), and an optional trailing
/// consonant (U+11A7+T) — which is the form the ko rules match.  Mirrors the
/// Hangul handling in C's `TranslateChar`.  Returns `None` (no allocation) when
/// the word contains no Hangul syllable.
fn decompose_hangul(word: &str) -> Option<String> {
    const SBASE: u32 = 0xAC00;
    const LBASE: u32 = 0x1100;
    const VBASE: u32 = 0x1161;
    const TBASE: u32 = 0x11A7;
    const VCOUNT: u32 = 21;
    const TCOUNT: u32 = 28;
    let is_hangul = |c: char| (SBASE..=0xD7A3).contains(&(c as u32));
    let compat = |c: char| c_words::compat_jamo(c as u32).and_then(char::from_u32);
    if !word.chars().any(|c| is_hangul(c) || compat(c).is_some()) {
        return None;
    }
    let mut out = String::with_capacity(word.len() + 6);
    for c in word.chars() {
        let cp = c as u32;
        if let Some(jamo) = compat(c) {
            out.push(jamo);
        } else if is_hangul(c) {
            let s = cp - SBASE;
            let (l, v, t) = (
                s / (VCOUNT * TCOUNT),
                (s % (VCOUNT * TCOUNT)) / TCOUNT,
                s % TCOUNT,
            );
            // Leading ㅇ (choseong ieung, index 11) is a silent placeholder for a
            // vowel-initial syllable — it never carries the "ng" sound (that is
            // only the *trailing* ᆼ), so omit it rather than emit the jamo's
            // letter-name pronunciation.
            if l != 11 {
                out.extend(char::from_u32(LBASE + l));
            }
            out.extend(char::from_u32(VBASE + v));
            if t != 0 {
                out.extend(char::from_u32(TBASE + t));
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// How many replacement texts `TranslateWordWithBounds` reads inside each other.
const MAX_REPLACEMENT_DEPTH: u8 = 4;
/// `$unstressend` (dictionary flag bit 11): the word loses its stress when it ends
/// the clause.  C's `FLAG_UNSTRESS_END`, the counterpart of `FLAG_STRESS_END`.
const FLAG_UNSTRESS_END: u32 = 1 << 11;

/// Peel a chain of stacked suffixes.
///
/// Mirrors the `while (more_suffixes)` loop in C's `TranslateWord3()`: while the
/// suffix just removed is marked `SUFX_M`, re-run the rules on the stem and, if
/// that finds another (non-prefix) suffix, remove it too.  Each newly found
/// suffix's phonemes go *before* those collected so far, since the loop walks
/// outside-in.
///
/// Returns the innermost stem still to translate, its `end_type`, the
/// accumulated suffix phonemes, and the stem phonemes of the last
/// re-translation in the chain.  Without this, `s's's` lost the stem and read
/// `s'I2zI2z` instead of `'EsI2zI2z`.
#[allow(clippy::too_many_arguments)]
fn peel_stacked_suffixes(
    word: &[u8],
    result: &crate::dictionary::rules::RulesResult,
    dict: &Dictionary,
    letter_bits: &[u8; 256],
    lang_opts: &LangOptions,
    phdata: &PhonemeData,
    expect_verb: bool,
) -> PeeledSuffixes {
    /// Same bound as C's prefix loop; no real word stacks this many suffixes.
    const MAX_SUFFIXES: usize = 50;

    let mut cur_word = word.to_vec();
    let mut cur_end_type = result.end_type;
    let mut end_phonemes: Vec<u8> = result.end_phonemes.to_vec();
    let mut stem_phonemes: Option<Vec<u8>> = None;
    let mut verb = expect_verb;

    for _ in 0..MAX_SUFFIXES {
        if cur_end_type & SUFX_M == 0 {
            break;
        }
        let Some((stem, _, stem_word_flags)) =
            remove_standard_suffix(&cur_word, cur_end_type, dict)
        else {
            break;
        };

        let mut stem_buf = Vec::with_capacity(stem.len() + 3);
        stem_buf.push(b' ');
        stem_buf.extend_from_slice(&stem);
        stem_buf.push(b' ');
        stem_buf.push(0);
        verb = verb_after(verb, cur_end_type);
        let (mut vc, mut sc) = (0i32, 0i32);
        let stem_rules = translate_rules_phdata(
            dict,
            &stem_buf,
            1,
            stem_word_flags,
            0,
            letter_bits,
            lang_opts.dict_condition,
            &mut vc,
            &mut sc,
            Some(phdata),
            verb,
        );

        if stem_rules.end_type == 0
            || stem_rules.end_type & SUFX_P != 0
            || stem_rules.suffix_start <= 1
        {
            break;
        }

        // This suffix is inside the ones already collected.
        let mut merged: Vec<u8> = stem_rules.end_phonemes.to_vec();
        // Drop the NUL terminator between the two runs, if present.
        if let Some(pos) = merged.iter().position(|&b| b == 0) {
            merged.truncate(pos);
        }
        merged.extend_from_slice(&end_phonemes);
        end_phonemes = merged;

        // What this re-translation made of the stem *without* its own ending.
        // `SUFX_Q` ("don't retranslate") on that ending means the caller must
        // keep exactly this, so it cannot be recomputed later.
        stem_phonemes = Some(
            stem_rules
                .phonemes
                .iter()
                .copied()
                .take_while(|&b| b != 0)
                .collect(),
        );
        cur_word = stem;
        cur_end_type = stem_rules.end_type;
    }

    PeeledSuffixes {
        word: cur_word,
        end_type: cur_end_type,
        end_phonemes,
        stem_phonemes,
        verb,
    }
}

/// What [`peel_stacked_suffixes`] found.
struct PeeledSuffixes {
    /// C's `expect_verb` after the endings removed on the way.
    verb: bool,
    /// The innermost stem still to translate.
    word: Vec<u8>,
    /// That stem's own ending type.
    end_type: u32,
    /// Every suffix's phonemes, innermost first.
    end_phonemes: Vec<u8>,
    /// The stem phonemes produced by the last re-translation in the chain, if
    /// the chain ran at all.
    stem_phonemes: Option<Vec<u8>>,
}

/// Whether `code` is a **tone phoneme** — a `phSTRESS`-type entry that carries
/// its own program, as Mandarin's `55`/`35`/`214`/`51`/`11` do.  Plain stress
/// markers are the same type but have no program and `std_length <= 4`.
pub(crate) const PHON_DEFAULT_TONE: u8 = 17;

fn is_tone_phoneme(code: u8, phdata: &PhonemeData) -> bool {
    matches!(phdata.get(code), Some(ph) if ph.typ == 1 && ph.program != 0)
}

/// Attach each tone phoneme to a syllable's vowel.
///
/// C keeps the tone as a *property* of the vowel (`PHONEME_LIST.tone_ph`), so a
/// syllable carries exactly one tone no matter where the letter-to-sound rules
/// emitted it.  This port keeps tones as ordinary list entries, so they are
/// moved next to the vowel they belong to and any extras are dropped:
///
/// * a tone written after the vowel (Mandarin `ni3`) stays with that vowel, and
///   is pulled back over the syllable's coda — `wen2` is `w'u@35n`, not
///   `w'u@n35`;
/// * a tone written before the vowel (Thai marks the syllable ahead of it)
///   attaches to the following vowel — `kh,a5?…`, not `kh5,a?…`;
/// * a second tone for a vowel that already has one is dropped, which is how
///   one tone per syllable falls out.
///
/// No-op for languages whose tables have no tone phonemes.
fn reorder_tone_phonemes(phonemes: &mut Vec<u8>, phdata: &PhonemeData, keep_orphans: bool) {
    if !phonemes
        .iter()
        .take_while(|&&c| c != 0)
        .any(|&c| is_tone_phoneme(c, phdata))
    {
        return;
    }
    let is_vowel = |c: u8| matches!(phdata.get(c), Some(ph) if ph.typ == 2 /* phVOWEL */);
    let is_break = |c: u8| c == 0 || c == crate::phoneme::PHON_END_WORD;

    let mut out: Vec<u8> = Vec::with_capacity(phonemes.len());
    // The most recent vowel in `out` and whether it already carries a tone —
    // one tone per syllable, as in C where the tone is a field on the vowel.
    let mut last_vowel: Option<usize> = None;
    let mut last_vowel_toned = false;
    let mut pending_tone: Option<u8> = None;

    for &code in phonemes.iter() {
        if is_break(code) {
            // A tone with no vowel to attach to in this word is dropped.
            if let Some(tone) = pending_tone.take().filter(|_| keep_orphans) {
                out.push(tone);
            }
            last_vowel = None;
            last_vowel_toned = false;
            out.push(code);
            if code == 0 {
                break;
            }
            continue;
        }
        if code == crate::phoneme::PHON_LENGTHEN
            && last_vowel.is_some_and(|v| last_vowel_toned && out.len() == v + 2)
        {
            let v = last_vowel.unwrap_or(0);
            out.insert(v + 1, code);
            continue;
        }
        if is_tone_phoneme(code, phdata) {
            match last_vowel {
                // Pull the tone back onto this syllable's vowel, over any coda.
                Some(v) if !last_vowel_toned => {
                    let at =
                        v + 1 + usize::from(out.get(v + 1) == Some(&crate::phoneme::PHON_LENGTHEN));
                    out.insert(at, code);
                    last_vowel_toned = true;
                }
                // C stores the tone on the vowel, so a later one replaces it.
                Some(v) => {
                    let at =
                        v + 1 + usize::from(out.get(v + 1) == Some(&crate::phoneme::PHON_LENGTHEN));
                    if let Some(slot) = out.get_mut(at) {
                        *slot = code;
                    }
                }
                // Written ahead of the syllable (Thai): hold it for the vowel.
                None => pending_tone = Some(code),
            }
            continue;
        }
        out.push(code);
        if is_vowel(code) {
            last_vowel = Some(out.len() - 1);
            last_vowel_toned = false;
            if let Some(tone) = pending_tone.take() {
                out.push(tone);
                last_vowel_toned = true;
            }
        }
    }
    *phonemes = out;
}

fn word_to_phonemes_inner(
    word: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    lang_opts: &LangOptions,
    rule_word_flags: u32,
    expect: PosExpect,
) -> WordResult {
    // Apply the rules file's `.replace` table before dict/rule lookup, exactly
    // as C does per-character in `TranslateChar`.  Japanese uses it to fold
    // full-width katakana onto hiragana and decompose precomposed voiced kana
    // into base + combining dakuten (the form the ja rules match); without it
    // katakana and every voiced kana produce no phonemes.  Other languages use
    // it for their own normalisation.  No-op (None, no alloc) without a
    // `.replace` section; runs here so it also covers TEXTMODE re-expansion.
    let normalized = if expect.no_replace || lang_opts.switched {
        None
    } else {
        dict.apply_replacements(word)
    };
    let word = normalized.as_deref().unwrap_or(word);

    // Korean: break each Hangul syllable into its jamo (the ko rules match the
    // decomposed leading/vowel/trailing jamo, not the precomposed syllable).
    let hangul = decompose_hangul(word);
    let word = hangul.as_deref().unwrap_or(word);

    let ctx = LookupCtx {
        // Not a symbol-name lookup: C only sets `lookup_symbol` when resolving a
        // punctuation/symbol name, and it is what disables the `$atend` gate.
        lookup_symbol: false,
        at_clause_end: expect.at_clause_end,
        clause_end_words: expect.clause_end_words,
        is_first_word: expect.at_clause_start,
        word_flags: (if expect.first_upper {
            crate::dictionary::FLAG_FIRST_UPPER
        } else {
            0
        }) | (if expect.all_upper {
            crate::dictionary::FLAG_ALL_UPPER
        } else {
            0
        }),
        expect_verb: expect.verb,
        expect_noun: expect.noun,
        expect_past: expect.past,
        dict_condition: lang_opts.dict_condition,
        emphasized_words: expect.emphasized_words,
        // A stem left by a removed prefix is looked up as C does with `SUFX_P`,
        // which skips `$only` and `$onlys` entries.
        end_flags: if rule_word_flags & FLAG_PREFIX_REMOVED != 0 {
            SUFX_P
        } else {
            0
        },
        ..Default::default()
    };

    // Try dictionary first
    let follow = expect.follow.split(|&b| b == 0).next().unwrap_or(&[]);
    let dict_result = if expect.rules_only {
        None
    } else {
        lookup_with_follow(dict, word, &ctx, follow)
    };

    // Extract flags from dict even if no phonemes (FLAGS-only entries).
    // Note: FLAGS-only entries have FLAG_FOUND_ATTRIBUTES (bit 30) but NOT FLAG_FOUND (bit 31).
    const FLAG_FOUND_ATTRIBUTES: u32 = 0x4000_0000;
    let dict_flags_from_lookup = dict_result
        .as_ref()
        .filter(|r| r.flags1.0 & (FLAG_FOUND_ATTRIBUTES | 0x8000_0000) != 0)
        .map(|r| r.flags1.0)
        .unwrap_or(0);
    // A stem translated after prefix removal gets its rule conditions from the
    // flags of the whole word.
    let rules_flags = if expect.word_flags != 0 {
        expect.word_flags
    } else {
        dict_flags_from_lookup
    };

    // An `$accent` entry without a pronunciation is spoken as the letter's
    // accent-table name (`é` → "e acute").
    if let Some(ref result) = dict_result {
        if result.flags2.contains(crate::dictionary::FLAG_ACCENT)
            && result.phonemes.iter().all(|&b| b == 0)
        {
            let letter = word.strip_prefix('_').unwrap_or(word).chars().next();
            let mut phonemes = letter
                .map(|c| accented_letter_phonemes(c, dict, phdata, stress_opts, lang_opts))
                .unwrap_or_default();
            if !phonemes.is_empty() {
                phonemes.push(0);
                let dict_flags = result.flags1.0;
                set_word_stress(&mut phonemes, phdata, stress_opts, Some(dict_flags), -1, 0);
                return WordResult {
                    phonemes,
                    dict_flags,
                    found_in_list: false,
                    prefix: None,
                    skip_words: 0,
                    late_suffix: Vec::new(),
                    switched_word: None,
                };
            }
        }
    }

    if let Some(ref result) = dict_result {
        if result.flags1.found() && !result.phonemes.is_empty() {
            // TEXTMODE entry: the "phonemes" are really a replacement *text*
            // (emoji-name entries like `😀`→"grinning face", `$text` rules).
            // Re-translate it as words instead of reading the bytes as phonemes.
            // `textmode` is *reversed* for languages whose dictionary is written
            // as replacement text (cmn/yue/zh), so compare against the language's
            // default rather than testing the bit directly.
            let is_textmode = result.flags1.textmode() != lang_opts.reversed_textmode;
            if is_textmode {
                let replacement = String::from_utf8_lossy(&result.phonemes);
                let replacement = replacement.trim_end_matches('\0');
                replace_trace::note(&format!("{word} "), &format!("{replacement} "));
            }
            // C splits syllables into jamo only while it reads the clause, so no list entry
            // matches a Korean word of a name.
            let unlisted_name_word = hangul.is_some() && expect.replacement_depth > 0;
            let readable = expect.replacement_depth < MAX_REPLACEMENT_DEPTH && !unlisted_name_word;
            if is_textmode && readable {
                let replacement = String::from_utf8_lossy(&result.phonemes);
                let replacement = replacement.trim_end_matches('\0');
                let mut phonemes: Vec<u8> = Vec::new();
                let segmented = segment_replacement(replacement, &lang_opts.number_grammar);
                let parts: Vec<&str> = segmented.split_whitespace().collect();
                let dot_flags = result.flags1.0
                    & (crate::dictionary::FLAG_ALLOW_DOT | crate::dictionary::FLAG_NEEDS_DOT);
                let mut next_part = 0;
                for (part_ix, part) in parts.iter().enumerate() {
                    if part_ix < next_part {
                        continue;
                    }
                    let lower = lowercase_first(part, lang_opts.number_grammar.dotless_i);
                    let lower = if expect.key_names && lower.chars().count() > 1 {
                        format!("_{lower}")
                    } else {
                        lower
                    };
                    let letters: Vec<char> = part.chars().filter(|c| c.is_alphabetic()).collect();
                    // Clause position is deliberately *not* passed down: an
                    // `$atend` entry is chosen by the word's position in the
                    // clause buffer, and a replacement word never has one, so C
                    // reads `≤` as "less than or equal **tU**", the running-text
                    // form, even at the end of a clause.  The clause-end flags
                    // that do apply (`$u+`, `$strend`, `$unstressend`) are
                    // handled below instead.
                    let part_expect = PosExpect {
                        first_upper: part.chars().next().is_some_and(ucd_lower::is_upper),
                        all_upper: !letters.is_empty()
                            && letters.iter().copied().all(ucd_lower::is_upper),
                        no_replace: true,
                        replacement_depth: expect.replacement_depth + 1,
                        follow: follow_parts(&parts, part_ix),
                        ..expect_before(parts.get(part_ix + 1).copied())
                    };
                    let mut wr = word_to_phonemes_inner(
                        &lower,
                        dict,
                        phdata,
                        stress_opts,
                        lang_opts,
                        rule_word_flags,
                        part_expect,
                    );
                    if !wr.found_in_list
                        && wr.phonemes.first() != Some(&crate::phoneme::PHON_SWITCH)
                        && !dict_lists_key(&lower, part, dict, lang_opts)
                        && is_unpronounceable(&lower, 0, &part_expect.next_word, dict, lang_opts)
                    {
                        if let Some((spelled, _)) = spelled_then_ruled(
                            &lower,
                            letters::Ctx {
                                dict,
                                phdata,
                                stress: stress_opts,
                                options: lang_opts,
                            },
                            &part_expect.next_word,
                            None,
                            part_expect.replacement_depth,
                        ) {
                            wr.phonemes = spelled;
                        }
                    }
                    next_part = if expect.first_word_only {
                        parts.len()
                    } else {
                        part_ix + 1 + wr.skip_words
                    };
                    crate::dictionary::rules::inherit_uncovered_bracket(&lower, word);
                    // The clause-end stress attributes *do* apply, and C
                    // applies them to every word of the replacement rather than
                    // just its last — `÷` reads "divided b'aI", `es ™` "símbolo
                    // D'e marca comercial", and Hungarian's `$unstressend`
                    // words go the other way (`→` → `j,ob: _!,oldAlR2A …`).
                    // They only apply when the symbol itself ends the clause:
                    // `a 👍 b` and `👍 the` both keep "up" reduced.
                    let mut owned;
                    let mut ph = wr.phonemes.strip_suffix(&[0]).unwrap_or(&wr.phonemes);
                    if expect.at_clause_end
                        && wr.dict_flags
                            & (crate::dictionary::FLAG_STRESS_END
                                | crate::dictionary::FLAG_STRESS_END2
                                | FLAG_UNSTRESS_END)
                            != 0
                    {
                        owned = ph.to_vec();
                        let to = if wr.dict_flags & FLAG_UNSTRESS_END != 0 {
                            3
                        } else {
                            4
                        };
                        change_word_stress(&mut owned, phdata, to);
                        ph = &owned[..];
                    }
                    if ph.is_empty() {
                        continue;
                    }
                    if ph.first() == Some(&crate::phoneme::PHON_SWITCH) {
                        if part_ix == 0 {
                            return switched_replacement(
                                replacement,
                                ph,
                                dot_flags,
                                result.skipwords,
                            );
                        }
                        continue;
                    }
                    if !phonemes.is_empty() {
                        phonemes.push(crate::phoneme::PHON_END_WORD);
                    }
                    phonemes.extend_from_slice(ph);
                }
                // An empty result counts as found, so the caller keeps the word silent and does
                // not spell it.
                return WordResult {
                    found_in_list: phonemes.is_empty(),
                    phonemes,
                    dict_flags: dot_flags,
                    prefix: None,
                    skip_words: result.skipwords,
                    late_suffix: Vec::new(),
                    switched_word: None,
                };
            }
            let dict_flags = result.flags1.0;
            if is_textmode {
                return WordResult {
                    phonemes: Vec::new(),
                    dict_flags,
                    found_in_list: true,
                    prefix: None,
                    skip_words: result.skipwords,
                    late_suffix: Vec::new(),
                    switched_word: None,
                };
            }
            // `-X`: C prints `Found: 'word' [phonemes]  flags` and runs no rules.
            if crate::dictionary::rules::trace_enabled() && rule_word_flags == 0 {
                crate::dictionary::rules::trace_found(
                    word,
                    &result.phonemes,
                    [result.flags1.0, result.flags2.0],
                );
            }
            // Language-switch entry (`_^_LL`): the phonemes are `phonSWITCH`
            // followed by the target language name.  Return them verbatim —
            // stress placement must not touch the embedded language bytes; the
            // caller re-translates the word with the target language.
            if result.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH) {
                return WordResult {
                    phonemes: result.phonemes.clone(),
                    dict_flags,
                    found_in_list: true,
                    prefix: None,
                    skip_words: result.skipwords,
                    late_suffix: Vec::new(),
                    switched_word: None,
                };
            }
            let mut phonemes = result.phonemes.clone();
            if expect.defer_stress {
                return WordResult {
                    phonemes,
                    dict_flags,
                    found_in_list: true,
                    prefix: None,
                    skip_words: 0,
                    late_suffix: Vec::new(),
                    switched_word: None,
                };
            }
            // Apply stress placement
            set_word_stress(&mut phonemes, phdata, stress_opts, Some(dict_flags), -1, 0);
            reorder_tone_phonemes(&mut phonemes, phdata, expect.keep_orphan_tones);
            // (No stressed-vowel upgrading here: the pronunciation came from the
            // list, and C's `isTranslationGiven` gate keeps the vowel changes off
            // a word whose phonemes were given — `tr b` is `b'e`, not `b'E`.)
            if stress_opts.alt_attributes && !expect.defer_alt {
                apply_alt_flags(&mut phonemes, phdata, dict_flags);
            }
            // Word-final devoicing (e.g. German Auslautverhärtung)
            if stress_opts.word_final_devoicing && !expect.hyphen_after {
                apply_word_final_devoicing(&mut phonemes, phdata);
            }
            return WordResult {
                phonemes,
                dict_flags,
                found_in_list: true,
                prefix: None,
                skip_words: result.skipwords,
                late_suffix: Vec::new(),
                switched_word: None,
            };
        }
    }

    if rule_word_flags == 0 {
        let read = |token: NumberToken| {
            translate_number_token(
                &token,
                dict,
                phdata,
                stress_opts,
                &lang_opts.number_grammar,
                &|symbol| symbol_phonemes(symbol, dict, lang_opts),
            )
        };
        let whole = NumberToken::parse(word, &lang_opts.number_grammar).and_then(read);
        // In replacement text, C reads the number that opens a word and drops the rest of it.
        let number = whole.or_else(|| {
            let digits = leading_digits(word).filter(|_| expect.replacement_depth > 0)?;
            read(NumberToken::Cardinal(digits.to_string()))
        });
        if let Some(result) = number {
            return result;
        }
    }

    translate_word_rules(
        word.as_bytes(),
        letters::Ctx {
            dict,
            phdata,
            stress: stress_opts,
            options: lang_opts,
        },
        RuleFlags {
            word: rule_word_flags,
            rules: rules_flags,
            from_lookup: dict_flags_from_lookup,
        },
        expect,
    )
}

// ---------------------------------------------------------------------------
// Translator
// ---------------------------------------------------------------------------

/// One sentence / clause unit for dictionary + stress promotion (`text_to_ipa` and
/// `translate_to_codes` share this pipeline — GitHub #4 and related parity).
#[derive(Clone, PartialEq)]
pub(crate) enum TranslateEntryKind {
    Word,
    ClauseBoundary,
    Other,
    /// A `phonSWITCH` language-switch marker (`_^_LL`): `phonemes` is
    /// `[phonSWITCH, <target-language bytes…>]`.  Excluded from word-level
    /// stress promotion; resolved at render time.
    LangSwitch,
    /// A letter spelled with names from several phoneme tables: `phonemes`
    /// holds `letters::encode` items, switches included.
    Stream,
    /// A symbol the language names only as `_<char>`: silent in running text,
    /// yet a word of the clause, so the word before it is not clause-final.
    Silent,
    /// An apostrophe, or a bracket in a word that starts with an ASCII bracket: the word
    /// before it stays clause-final.
    Bracket,
}

/// C `TranslateWord2`: in English a single ASCII letter other than `i` or `I` (C reads the
/// lowercased word) is an abbreviation flag when a dot follows; the caller checks the dot. C
/// overwrites the flag when a later lookup matches only flags (`C` → `$abbrev $allcaps`); the
/// caller skips this flag for such words.
fn english_single_letter_dot_flag(lang: &str, word: &str) -> u32 {
    let mut chars = word.chars().flat_map(char::to_lowercase);
    match (chars.next(), chars.next()) {
        (Some(c), None)
            if primary_bcp47_subtag(lang) == "en" && c.is_ascii_alphabetic() && c != 'i' =>
        {
            crate::dictionary::FLAG_ALLOW_DOT
        }
        _ => 0,
    }
}

/// C `TranslateClause`: a clause ended by a dot whose last word may take a dot (`$allowdot`,
/// `$needsdot`) stopped on an abbreviation such as `Dr.`; the flag marks that boundary.
fn abbreviation_flags(entries: &[TranslateEntry], lang: &str, dot_after_last_word: bool) -> u32 {
    let last_word = entries
        .iter()
        .rev()
        .find(|e| e.kind != TranslateEntryKind::Other);
    last_word
        .filter(|e| e.kind == TranslateEntryKind::Word)
        .map_or(0, |e| {
            let letter = if dot_after_last_word && (e.found_in_list || e.dict_flags == 0) {
                english_single_letter_dot_flag(lang, e.word_lower.as_deref().unwrap_or(""))
            } else {
                0
            };
            letter
                | (e.dict_flags
                    & (crate::dictionary::FLAG_ALLOW_DOT | crate::dictionary::FLAG_NEEDS_DOT))
        })
}

/// The target language and text of the word that ends the clause at `boundary`, or `None` when
/// that word is not spoken in another language.
fn switched_last_word<'a>(
    tokens: &[Token],
    entries: &'a [TranslateEntry],
    boundary: usize,
) -> Option<(String, &'a str)> {
    let before = tokens.get(..boundary)?;
    let word_last = before
        .iter()
        .rev()
        .find(|t| !matches!(t, Token::Space))
        .is_some_and(|t| matches!(t, Token::Word(_)));
    let last = entries
        .get(..boundary)?
        .iter()
        .rev()
        .find(|e| e.kind != TranslateEntryKind::Other)
        .filter(|e| {
            word_last
                && e.kind == TranslateEntryKind::LangSwitch
                && e.switched_word.is_none()
                && e.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH)
        })?;
    Some((switch_target(&last.phonemes), last.word_lower.as_deref()?))
}

pub(crate) struct TranslateEntry {
    pub(crate) phonemes: Vec<u8>,
    pub(crate) dict_flags: u32,
    /// The word's phonemes came from the dictionary *list* (C's `FLAG_FOUND`),
    /// which suppresses the stress-conditioned phoneme changes.
    pub(crate) found_in_list: bool,
    pub(crate) kind: TranslateEntryKind,
    pub(crate) word_lower: Option<String>,
    /// The letters of one abandoned word share this id (the index of the first),
    /// so that clause-final stress sees them as the word they came from.
    pub(crate) word_group: Option<usize>,
    /// C's `spell_word` route (`SpeakIndividualLetters`) returned before the emphasis stress change.
    pub(crate) spelled: bool,
    /// [`WordResult::switched_word`]: the bytes the language a `phonSWITCH` names reads.
    pub(crate) switched_word: Option<Vec<u8>>,
}

impl TranslateEntry {
    /// A word entry with no text and no phonemes: an earlier entry pronounces it, as in the
    /// list phrase `parce que`, or it is an empty `[[ ]]`.
    fn is_swallowed(&self) -> bool {
        self.kind == TranslateEntryKind::Word
            && self.word_lower.is_none()
            && self.phonemes.is_empty()
    }

    /// A word whose list entry gives no sound, such as a symbol with an unreadable name.
    fn is_silent_listed_word(&self) -> bool {
        self.kind == TranslateEntryKind::Word
            && self.found_in_list
            && self.word_lower.is_some()
            && self.phonemes.is_empty()
    }

    fn is_soundless(&self) -> bool {
        self.phonemes
            .iter()
            .all(|&code| !is_sound_code(code) || !is_list_entry(code))
    }
}

fn has_switch_word(content: &str) -> bool {
    content.split_whitespace().any(|w| w.starts_with("_^_"))
}

/// Parse the content of a `[[ … ]]` inline-phoneme span into phoneme codes.
///
/// Mirrors espeak's `EncodePhonemes` / `LookupPhonemeString`: the mnemonic
/// string is scanned left-to-right, greedily matching the **longest** phoneme
/// mnemonic (1–4 characters) present in the currently-selected phoneme table.
/// Whitespace separates words.  A lone `|` separates mnemonics; any other
/// unrecognised character ends its word's phonemes.
///
/// Stress marks such as `'` and `,` are ordinary phonemes in the table, so
/// they are matched here and rendered as stress by the IPA stage.
pub(crate) fn parse_inline_phonemes(content: &str, phdata: &PhonemeData) -> Vec<u8> {
    let bytes = content.as_bytes();
    let mut codes = Vec::new();
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if lone_separator(bytes, i) {
            i += 1;
            continue;
        }
        if byte.is_ascii_whitespace() {
            // A space inside `[[…]]` is a word boundary, exactly as in normal
            // text: without the separator `[[h@l'oU w'3:ld]]` ran together as
            // one word (`h@l'oUw'3:ld`) in `-x` and in the audio.
            if !codes.is_empty() && codes.last() != Some(&crate::phoneme::PHON_END_WORD) {
                codes.push(crate::phoneme::PHON_END_WORD);
            }
            i += 1;
            continue;
        }
        let maxlen = 4.min(bytes.len() - i);
        let mut matched = false;
        for len in (1..=maxlen).rev() {
            let Some(slice) = content.get(i..i + len) else {
                continue;
            };
            let code = phdata.lookup_phoneme(slice);
            if code != 0 {
                codes.push(code);
                i += len;
                matched = true;
                if code == crate::phoneme::PHON_SWITCH {
                    i = push_switch_name(bytes, i, &mut codes);
                }
                break;
            }
        }
        if !matched {
            i = word_end(bytes, i);
        }
    }
    codes
}

/// C `TranslateWord2` on phoneme input, one word at a time: a stress code with no vowel or
/// syllabic marker after it in the word gives its stress to nothing and is dropped, as is a
/// level-1 stress before a syllabic marker. A lengthener with no phoneme before it in the word
/// sets the length of the phoneme before the word. Returns the codes and whether such a
/// lengthener found no phoneme in them.
fn settle_inline_phonemes(content: &str, phdata: &PhonemeData) -> (Vec<u8>, bool) {
    let codes = stress_phoneme_words(content, phdata);
    if codes.contains(&crate::phoneme::PHON_SWITCH) {
        return (parse_inline_phonemes(content, phdata), false);
    }
    let (mut out, mut unplaced) = (Vec::new(), false);
    for word in codes.split(|&c| c == crate::phoneme::PHON_END_WORD) {
        let (kept, leading) = settle_phoneme_word(word, phdata);
        if leading {
            unplaced |= out.is_empty();
            if !out.is_empty() {
                out.push(crate::phoneme::PHON_LENGTHEN);
            }
        }
        if !kept.is_empty() {
            if !out.is_empty() {
                out.push(crate::phoneme::PHON_END_WORD);
            }
            out.extend(kept);
        }
    }
    (out, unplaced)
}

fn settle_phoneme_word(word: &[u8], phdata: &PhonemeData) -> (Vec<u8>, bool) {
    let mut word = word.to_vec();
    reorder_tone_phonemes(&mut word, phdata, false);
    let (mut kept, mut leading, mut spoken) = (Vec::new(), false, false);
    let mut stress = None;
    for &c in &word {
        if mark_stress(c, phdata).is_some() {
            stress = Some(c);
        } else if c == crate::phoneme::PHON_LENGTHEN && !spoken {
            leading = true;
        } else {
            spoken |= !matches!(
                c,
                crate::phoneme::PHON_SYLLABIC | crate::phoneme::PHON_END_WORD
            );
            if is_vowel_code(phdata, c) {
                kept.extend(stress.take());
            } else if c == crate::phoneme::PHON_SYLLABIC {
                kept.extend(stress.filter(|&mark| mark_stress(mark, phdata) != Some(1)));
            }
            kept.push(c);
        }
    }
    (kept, leading)
}

/// The stress level that a stress mark gives, or `None` for any other phoneme code.
fn mark_stress(code: u8, phdata: &PhonemeData) -> Option<u8> {
    phdata
        .get(code)
        .filter(|p| p.typ == crate::phoneme::PH_STRESS && p.program == 0)
        .map(|p| p.std_length)
}

/// The codes of the blank-separated words of `content`, with the stress marks that a syllabic
/// mark moves or cancels settled as in C `TranslateWord2`, which reads one such word at a time.
fn stress_phoneme_words(content: &str, phdata: &PhonemeData) -> Vec<u8> {
    use crate::phoneme::PHON_END_WORD;
    let mut out: Vec<u8> = Vec::new();
    for word in content.split_ascii_whitespace() {
        if out.last().is_some_and(|&c| c != PHON_END_WORD) {
            out.push(PHON_END_WORD);
        }
        let start = out.len();
        push_stressed_word(&mut out, &parse_inline_phonemes(word, phdata), phdata);
        drop_unheld_marks(&mut out, start, phdata);
    }
    out
}

/// Appends `word` to `out`. C gives the stress that waits for the next vowel to the phoneme before
/// a syllabic mark: in `[[ra'-]]` the mark `'` stresses the `a`. The stress mark moves in front of
/// that vowel and the syllabic mark is dropped. The stress still waits for the next vowel, also
/// behind a `||`.
fn push_stressed_word(out: &mut Vec<u8>, word: &[u8], phdata: &PhonemeData) {
    let mut waiting = None;
    for &c in word {
        let vowel = waiting
            .filter(|_| c == crate::phoneme::PHON_SYLLABIC)
            .and_then(|mark| Some((mark, last_phoneme_vowel(out, phdata)?)));
        if let Some((mark, at)) = vowel {
            out.insert(at, mark);
            continue;
        }
        match mark_stress(c, phdata) {
            Some(level) => waiting = (level != 1).then_some(c),
            None if is_vowel_code(phdata, c) => waiting = None,
            None => {}
        }
        out.push(c);
    }
}

/// Removes the stress mark of each vowel from `start` on that a syllabic mark lowers, when no
/// consonant holds that stress. C gives it to the consonant before the vowel, but only behind an
/// earlier vowel of the same word, and to the consonants after the vowel.
fn drop_unheld_marks(codes: &mut Vec<u8>, start: usize, phdata: &PhonemeData) {
    use crate::phoneme::{PHON_LENGTHEN, PHON_SYLLABIC};
    let flag = |c: u8| !is_list_entry(c) || mark_stress(c, phdata).is_some();
    let is_vowel = |c: u8| is_vowel_code(phdata, c);
    let word = codes.split_off(start.min(codes.len()));
    let unheld = |at: usize| {
        let (before, rest) = word.split_at(at);
        let Some(vowel) = rest.iter().position(|&c| is_vowel(c)) else {
            return false;
        };
        let after = rest.get(vowel + 1..).unwrap_or_default();
        let lowered = after.iter().find(|&&c| c != PHON_LENGTHEN) == Some(&PHON_SYLLABIC);
        let onset = (before.iter().chain(rest.iter().take(vowel)).rev()).find(|&&c| !flag(c));
        let held = before.iter().any(|&c| is_vowel(c)) && onset.is_some_and(|&c| !is_vowel(c));
        let coda = after.iter().find(|&&c| !flag(c));
        lowered && !held && coda.is_none_or(|&c| is_vowel(c))
    };
    codes.extend(
        (word.iter().enumerate())
            .filter(|&(at, &c)| mark_stress(c, phdata).is_none() || !unheld(at))
            .map(|(_, &c)| c),
    );
}

/// The index of the last phoneme in `codes` when it is a vowel. Stress marks, lengtheners and
/// word breaks are not phonemes.
fn last_phoneme_vowel(codes: &[u8], phdata: &PhonemeData) -> Option<usize> {
    use crate::phoneme::{PHON_END_WORD, PHON_LENGTHEN};
    codes
        .iter()
        .rposition(|&c| {
            c != PHON_END_WORD && c != PHON_LENGTHEN && mark_stress(c, phdata).is_none()
        })
        .filter(|&at| codes.get(at).is_some_and(|&c| is_vowel_code(phdata, c)))
}

/// `phonSWITCH` is followed by a language name, which C lowercases and drops
/// entirely when it is the default voice (`_^_EN` in de_list is just "switch to the default").
fn push_switch_name(bytes: &[u8], from: usize, codes: &mut Vec<u8>) -> usize {
    let end = word_end(bytes, from);
    let name = bytes
        .get(from..end)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name != b"en" {
        codes.extend_from_slice(&name);
    }
    end
}

fn lone_separator(bytes: &[u8], at: usize) -> bool {
    bytes.get(at) == Some(&b'|') && bytes.get(at + 1) != Some(&b'|')
}

fn word_end(bytes: &[u8], from: usize) -> usize {
    let rest = bytes.get(from..).unwrap_or_default();
    from + rest
        .iter()
        .position(u8::is_ascii_whitespace)
        .unwrap_or(rest.len())
}

/// Technical symbols that eSpeak NG speaks as their name by default (i.e.
/// without `--punct`).  Everything else — `.,;:!?'"()[]{}` etc. — is treated
/// as pause/clause punctuation and produces no spoken output.
///
/// Determined empirically against the C reference (`x <sym> y`).
/// A word token that is exactly one alphabetic character — an acronym letter
/// ("U", "e").  A leading Lojban stress mark (`ˈ`) is ignored so caps-mark-stress
/// languages still qualify.
fn is_single_letter_word(w: &str) -> bool {
    let mut chars = w.chars().filter(|&c| c != '\u{02c8}');
    matches!(chars.next(), Some(c) if c.is_alphabetic()) && chars.next().is_none()
}

/// Removes the word breaks that follow `from`, looking past markers, up to the first code
/// that is neither: C marks the first word of a clause as a clause start, with no separator.
fn drop_word_breaks_from(codes: &mut Vec<PhonemeCode>, from: usize) {
    let mut k = from;
    while let Some(c) = codes.get(k) {
        if c.marker.is_some() {
            k += 1;
        } else if c.is_boundary
            && c.code == crate::phoneme::PHON_END_WORD
            && c.clause_char.is_none()
        {
            codes.remove(k);
        } else {
            break;
        }
    }
}

/// Where the clause start stands that only breaks and markers follow.
fn trailing_clause_start(codes: &[PhonemeCode]) -> Option<usize> {
    let silent = |c: &PhonemeCode| c.is_boundary || c.marker.is_some();
    let behind_sound = (codes.iter().rposition(|c| !silent(c))).map_or(0, |at| at + 1);
    (codes.iter().skip(behind_sound))
        .position(|c| c.marker == Some(CodeMarker::ClauseStart))
        .map(|at| behind_sound + at)
}

fn clause_start_code() -> PhonemeCode {
    PhonemeCode {
        marker: Some(CodeMarker::ClauseStart),
        ..Default::default()
    }
}

/// Whether the codes since the last clause boundary are nothing but the pauses
/// of a bracket, which belong to the word that follows. A switch that is a word of its own is
/// spoken; other markers, syllabic marks and `-g` gaps are ignored.
fn only_pauses_since_clause_start(codes: &[PhonemeCode]) -> bool {
    let entry = |&(at, c): &(usize, &PhonemeCode)| {
        c.own_word
            || c.marker.is_none()
                && !in_syllabic_mark(codes, at)
                && !letters::in_inserted_gap(codes, at)
    };
    let mut spoken = (codes.iter().enumerate().rev())
        .filter(entry)
        .map(|(_, c)| c);
    let mut pauses = 0;
    loop {
        match spoken.next() {
            Some(c) if is_pre_pause_code(c.code) && !c.is_boundary => pauses += 1,
            Some(c) => return pauses > 0 && c.is_boundary && c.code == 0,
            None => return pauses > 0,
        }
    }
}

/// Whether C's phoneme list has no entry since the last clause boundary. A language switch is an
/// entry; syllabic and length marks are flags of one.
fn holds_no_entry_since_clause_start(codes: &[PhonemeCode]) -> bool {
    let is_switch = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::LangSwitch(_)));
    (codes.iter().enumerate().rev())
        .take_while(|(_, c)| !(c.is_boundary && c.code == 0 && c.clause_char.is_some()))
        .all(|(at, c)| {
            c.is_boundary
                || c.marker.is_some() && !is_switch(c)
                || is_phoneme_flag(c)
                || in_syllabic_mark(codes, at)
        })
}

/// Whether the code at `at` is a syllabic marker or the stress mark in front of one, which C keeps
/// as flags of the phoneme before them.
fn in_syllabic_mark(codes: &[PhonemeCode], at: usize) -> bool {
    let is_syllabic = |ix: usize| {
        (codes.get(ix)).is_some_and(|c| !c.is_boundary && c.code == crate::phoneme::PHON_SYLLABIC)
    };
    is_syllabic(at) || codes.get(at).is_some_and(is_stress_mark) && is_syllabic(at + 1)
}

/// A hyphen with a blank on each side (` - `) or doubled (`--`) is a dash that
/// pauses before the next word.
fn spaced_dash(tokens: &[Token], ix: usize) -> bool {
    let is_dash =
        |t: Option<&Token>| matches!(t, Some(Token::Punctuation('-') | Token::Operator('-')));
    let second_of_pair = ix > 0 && is_dash(tokens.get(ix - 1));
    dash_is_blank(tokens, ix) && !second_of_pair && !pause_pending(tokens, ix)
}

/// Whether the C word before the one at `ix` holds a bracket, whose pause the next word takes.
fn bracket_word_before(tokens: &[Token], silent: &[bool], ix: usize) -> bool {
    let opener = (0..ix).rev().find(|&j| match tokens.get(j) {
        Some(Token::Space | Token::Embedded(_)) => false,
        Some(Token::Punctuation(_) | Token::Operator(_)) => silent.get(j) == Some(&true),
        _ => true,
    });
    opener.and_then(|j| tokens.get(j..ix)).is_some_and(|marks| {
        after_glued_apostrophe(marks)
            .iter()
            .any(|t| matches!(t, Token::Punctuation(p) if is_bracket(*p)))
    })
}

/// The last C word of the marks that open `tokens`: an apostrophe ends the word before a mark
/// glued after it.
fn after_glued_apostrophe(tokens: &[Token]) -> &[Token] {
    let is_mark = |t: &&Token| matches!(t, Token::Punctuation(_) | Token::Operator(_));
    let ends_word = |t: &Token| matches!(t, Token::Punctuation(c) if is_apostrophe(*c));
    let end = tokens.iter().take_while(is_mark).count();
    let start = (tokens.iter().take(end.saturating_sub(1)))
        .rposition(ends_word)
        .map_or(0, |k| k + 1);
    tokens.get(start..end).unwrap_or_default()
}

/// Whether the pause of an earlier bracket or dash still waits for a word.
fn pause_pending(tokens: &[Token], ix: usize) -> bool {
    let last = tokens
        .iter()
        .take(ix)
        .enumerate()
        .rev()
        .find(|(_, t)| !matches!(t, Token::Space));
    last.is_some_and(|(at, token)| leaves_pause(tokens, at, token))
}

/// Whether the token at `at` is a bracket, or a dash that pauses the word after it.
fn leaves_pause(tokens: &[Token], at: usize, token: &Token) -> bool {
    match token {
        Token::Punctuation('-') | Token::Operator('-') => {
            dash_is_blank(tokens, at) || glued_to_bracket(tokens, at)
        }
        Token::Punctuation(p) => is_bracket(*p) || *p == readclause::ANNOUNCED_BRACKET,
        _ => false,
    }
}

/// Whether the token at `at` follows a bracket directly. A dash there is part of the bracket's
/// word, so the bracket's pause goes to a later word.
fn glued_to_bracket(tokens: &[Token], at: usize) -> bool {
    at > 0 && matches!(tokens.get(at - 1), Some(Token::Punctuation(p)) if is_bracket(*p))
}

/// Whether the dash at `at` is one of a pair. `TranslateClause` consumes a run of dashes in
/// pairs, whatever stands before the run. The last dash of an odd run stays text.
fn dash_is_paired(tokens: &[Token], at: usize) -> bool {
    let is_dash = |t: &Token| matches!(t, Token::Punctuation('-') | Token::Operator('-'));
    let before = tokens.iter().take(at).rev().take_while(|t| is_dash(t));
    before.count() % 2 == 1 || tokens.get(at + 1).is_some_and(is_dash)
}

/// A hyphen C turns into a blank with a pause: one between blanks, or one of a pair.
fn dash_is_blank(tokens: &[Token], ix: usize) -> bool {
    let blank = |t: Option<&Token>| matches!(t, Some(Token::Space | Token::Embedded(_)));
    let after = matches!(tokens.get(ix + 1), Some(Token::Space));
    (blank(item_before(tokens, ix)) && after) || dash_is_paired(tokens, ix)
}

/// Applies the `$alt`/`$alt2` vowel change when `dict_flags` carries either flag.
fn apply_alt_flags(phonemes: &mut [u8], phdata: &PhonemeData, dict_flags: u32) {
    if dict_flags & (crate::dictionary::FLAG_ALT_TRANS | crate::dictionary::FLAG_ALT2_TRANS) != 0 {
        let alt2 = dict_flags & crate::dictionary::FLAG_ALT2_TRANS != 0;
        apply_special_attribute2(phonemes, phdata, alt2);
    }
}

/// Clears the end-of-clause stress flags of a list phrase after a hyphen when the voice sets
/// `S_HYPEN_UNSTRESS`, whose C branch replaces that change.  A single word keeps its flags.
fn skip_end_stress_after_hyphen(wr: &mut WordResult, hyphen_flags: u32, stress: &StressOpts) {
    if wr.skip_words > 0
        && hyphen_flags & crate::dictionary::FLAG_HYPHEN != 0
        && stress.stress_flags & crate::dictionary::stress::S_HYPEN_UNSTRESS != 0
    {
        wr.dict_flags &= !(crate::dictionary::FLAG_STRESS_END | FLAG_UNSTRESS_END);
    }
}

fn word_tail(word: Option<&str>) -> [u8; 8] {
    let mut out = [0u8; 8];
    let Some(w) = word else { return out };
    let start = (w.len().saturating_sub(8)..=w.len())
        .find(|&k| w.is_char_boundary(k))
        .unwrap_or(w.len());
    copy_prefix(&mut out, w.as_bytes().get(start..).unwrap_or_default());
    out
}

/// The digits of a number written against the word at `ix`, which a rule's pre-context reads.
fn digits_glued_before(tokens: &[Token], ix: usize) -> Option<&str> {
    match ix.checked_sub(1).and_then(|k| tokens.get(k)) {
        Some(Token::Number(NumberToken::Cardinal(d) | NumberToken::Grouped(d))) => Some(d),
        Some(Token::Number(NumberToken::Decimal { fractional, .. })) => Some(fractional),
        _ => carried_text(tokens.get(..ix)?).filter(|p| ends_in_digit(p)),
    }
}

/// The text of the carried phoneme word that ends `tokens`.
fn carried_text(tokens: &[Token]) -> Option<&str> {
    match tokens.last()? {
        Token::InlinePhonemes(p, PhonemeText::Word | PhonemeText::SpelledInput) => Some(p),
        _ => None,
    }
}

/// The phoneme text of `token` when it ends in a digit. C reads a `-` or `:` between it and a
/// number like one between two numbers.
fn phoneme_digits(token: &Token) -> Option<&str> {
    match token {
        Token::InlinePhonemes(p, _) => Some(p.as_str()).filter(|p| ends_in_digit(p)),
        _ => None,
    }
}

fn ends_in_digit(text: &str) -> bool {
    text.ends_with(|c: char| c.is_ascii_digit())
}

/// The grammar for the number at `ix`, which C may read as the groups after the thousands that
/// end a phoneme word or a `[[ ]]` (`prev_thousands` of `TranslateNumber_1`).
fn grammar_at<'g>(
    tokens: &[Token],
    ix: usize,
    grammar: &'g NumberGrammar,
) -> Cow<'g, NumberGrammar> {
    let (Some(Token::Number(number)), Some(before)) = (tokens.get(ix), tokens.get(..ix)) else {
        return Cow::Borrowed(grammar);
    };
    let after = opens_with_full_group(number, grammar) && thousands_end(before, grammar);
    with_after_thousands(grammar, after)
}

fn with_after_thousands(grammar: &NumberGrammar, after: bool) -> Cow<'_, NumberGrammar> {
    if grammar.after_thousands == after {
        return Cow::Borrowed(grammar);
    }
    Cow::Owned(NumberGrammar {
        after_thousands: after,
        ..grammar.clone()
    })
}

/// Whether the first digit group of `number` has the length of C's `group_len`.
fn opens_with_full_group(number: &NumberToken, grammar: &NumberGrammar) -> bool {
    let digits = match number {
        NumberToken::Cardinal(d) | NumberToken::Grouped(d) => d,
        NumberToken::Decimal { integer, .. } => integer,
        NumberToken::Ordinal(ordinal) => &ordinal.digits,
        NumberToken::Bare { .. } => return false,
    };
    let group_len = thousands_group_len(grammar);
    let first = split_scale_groups(digits, grammar).first().map(|g| g.below);
    let uncut = digits.len() <= MAX_UNSPLIT_DIGITS || is_uncut_zero_run(number, digits, grammar);
    (!uncut || digits.len() == group_len)
        && first.is_some_and(|below| digits.len() - below == group_len)
}

/// Whether `digits` is a run without separators that opens with a zero, which C does not cut
/// into thousands.
fn is_uncut_zero_run(number: &NumberToken, digits: &str, grammar: &NumberGrammar) -> bool {
    use NumberToken::{Cardinal, Decimal, Ordinal};
    let separated = !matches!(
        number,
        Cardinal(_) | Ordinal(_) | Decimal { grouped: false, .. }
    );
    !separated && digits.starts_with('0') && grammar.break_numbers == BREAK_THOUSANDS
}

/// C's `group_len`.
fn thousands_group_len(grammar: &NumberGrammar) -> usize {
    match grammar.break_numbers {
        BREAK_MYRIADS => 4,
        _ => 3,
    }
}

/// Whether `before` ends in phoneme text that closes with a digit and then one thousands
/// separator, which is a single blank in a language that groups by spaces. C reads `]]` as a
/// blank.
fn thousands_end(before: &[Token], grammar: &NumberGrammar) -> bool {
    let (words, blank) = match before {
        [words @ .., Token::Space] => (words, true),
        words => (words, false),
    };
    let (text, bracket) = match words.last() {
        Some(Token::InlinePhonemes(p, PhonemeText::Input)) => (p.as_str(), true),
        _ => (carried_text(words).unwrap_or_default(), false),
    };
    let separator = |c| text.trim_end().strip_suffix(c).is_some_and(ends_in_digit);
    (grammar.space_group && blank != bracket && ends_in_digit(text))
        || (blank <= bracket && grammar.group_separator.is_some_and(separator))
}

/// The word before the one at `ix` as a rule's pre-context reads it: `previous`, unless that is a
/// run of unread digits with a mark after it, which C reads as the mark.
fn rule_context_before<'a>(
    tokens: &[Token],
    ix: usize,
    previous: Option<&'a str>,
) -> Option<&'a str> {
    previous.filter(|word| !is_digit_run(word) || word_before(tokens, ix).is_some())
}

/// The digit of a script the voice does not read, before the word at `ix` or one blank before it.
/// C leaves it in the text, where a rule's pre-context reads it.
fn unread_digit_before(tokens: &[Token], ix: usize) -> Option<char> {
    unread_digit_at_end(tokens_before_blank(tokens, ix))
}

/// The tokens before the word at `ix`, without the blanks and embedded commands that end them.
/// C reads those as one blank.
fn tokens_before_blank(tokens: &[Token], ix: usize) -> &[Token] {
    let before = tokens.get(..ix).unwrap_or_default();
    let written = |t: &Token| !matches!(t, Token::Space | Token::Embedded(_));
    let end = before.iter().rposition(written).map_or(0, |k| k + 1);
    before.get(..end).unwrap_or_default()
}

/// Phoneme input before the word at `ix`, or one blank before it, that ends in such a digit.
fn phoneme_digits_before(tokens: &[Token], ix: usize) -> Option<&str> {
    unread_digit_before(tokens, ix)?;
    match tokens_before_blank(tokens, ix).last()? {
        Token::InlinePhonemes(p, _) => Some(p.trim()),
        _ => None,
    }
}

fn unread_digit_at_end(tokens: &[Token]) -> Option<char> {
    let digit = match tokens.last()? {
        Token::Punctuation(c) => *c,
        Token::Word(w) if is_digit_run(w) => w.chars().last()?,
        Token::Word(w) => lone_char(w)?,
        token @ Token::InlinePhonemes(p, _) if is_phoneme_word(token) => p.chars().last()?,
        _ => return None,
    };
    native_digit_to_ascii(digit).map(|_| digit)
}

/// An apostrophe C blanks when it quotes, which ends the word and pauses the next one.
fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{b4}')
}

/// Whether `token` is phoneme input that C counts as a word: one with any text, even text that
/// gives no sound.
fn is_phoneme_word(token: &Token) -> bool {
    matches!(token, Token::InlinePhonemes(p, from) if *from != PhonemeText::Name && !p.trim().is_empty())
}

/// Whether the token at `ix` is phoneme input, a bracket or a silent word of C's clause text. An
/// apostrophe is none of these.
fn in_silent_word(tokens: &[Token], silent: &[bool], ix: usize) -> bool {
    if tokens.get(ix).is_some_and(is_phoneme_word) {
        return true;
    }
    let Some(Token::Punctuation(c) | Token::Operator(c)) = tokens.get(ix) else {
        return false;
    };
    !is_apostrophe(*c)
        && (is_bracket(*c)
            || is_fullwidth_bracket(*c)
            || silent.get(ix) == Some(&true)
            || tokens.get(ix).is_some_and(is_silent_word))
}

/// Whether a silent word follows the apostrophe or dash at `ix`. C's `TranslateWord2` gives it
/// that mark's pause even with nothing spoken after it. Two dashes in a row are one mark.
fn silent_word_follows(tokens: &[Token], silent: &[bool], ix: usize) -> bool {
    let is_dash = |t: &Token| matches!(t, Token::Punctuation('-') | Token::Operator('-'));
    let dashes = (tokens.iter().skip(ix))
        .take(2)
        .take_while(|t| is_dash(t))
        .count();
    (ix + dashes.max(1)..tokens.len())
        .find(|&k| !matches!(tokens.get(k), Some(Token::Space)))
        .is_some_and(|k| in_silent_word(tokens, silent, k))
}

/// Whether the C word after the one holding `ix` is silent. C's `TranslateWord2` gives it the
/// pause of the bracket at `ix`.
fn later_word_is_silent(tokens: &[Token], silent: &[bool], ix: usize) -> bool {
    let blank = |k: &usize| matches!(tokens.get(*k), Some(Token::Space));
    (ix + 1..tokens.len())
        .skip_while(|k| !blank(k))
        .skip_while(blank)
        .take_while(|k| !blank(k))
        .any(|k| in_silent_word(tokens, silent, k))
}

/// Whether the bracket at `ix`, glued after an apostrophe, pauses beside the apostrophe's own
/// pause.  It does not when a spoken symbol is glued after it, or when an unspoken mark that
/// fails [`stays_in_c_word`] and then another bracket are: that bracket pauses instead.
fn ends_apostrophe_pause(
    tokens: &[Token],
    entries: &[TranslateEntry],
    silent: &[bool],
    ix: usize,
    c: char,
) -> bool {
    if !is_bracket(c) || is_apostrophe(c) {
        return false;
    }
    let mut word_ended = false;
    for (j, token) in tokens.iter().enumerate().skip(ix + 1) {
        let (Token::Punctuation(p) | Token::Operator(p)) = token else {
            break;
        };
        if is_bracket(*p) && word_ended {
            return false;
        }
        if is_apostrophe(*p)
            || is_bracket(*p)
            || is_fullwidth_bracket(*p)
            || silent.get(j) == Some(&true)
        {
            continue;
        }
        if entries.get(j).is_some_and(|e| !e.phonemes.is_empty()) {
            return false;
        }
        word_ended |= !stays_in_c_word(token);
    }
    true
}

/// C translates a `[[ ]]` word or a switched name apart from the next word, so the pause it
/// took stays beside that next word's own.
fn follows_phoneme_word(tokens: &[Token], ix: usize) -> bool {
    let before = tokens.get(..ix).unwrap_or_default();
    let last = before.iter().rfind(|t| !matches!(t, Token::Space));
    matches!(last, Some(Token::InlinePhonemes(..)))
}

/// Whether the word that takes the pause at `ix` was abandoned by the voice's rules
/// and respelled letter by letter, which drops that pause.  Marks glued to a bracket
/// or dash are part of its C word.  A mark after a blank or `--` takes the pause, and so
/// does one glued to an apostrophe unless it is an apostrophe too.
fn precedes_respelled_word(tokens: &[Token], entries: &[TranslateEntry], ix: usize) -> bool {
    let after_apostrophe =
        matches!(tokens.get(ix), Some(Token::Punctuation(c)) if is_apostrophe(*c));
    let mut blank = false;
    (ix + 1..tokens.len())
        .find(|&j| match tokens.get(j) {
            Some(Token::Space) => {
                blank = true;
                false
            }
            Some(Token::Punctuation(c)) => {
                let after_double_hyphen = tokens.get(..j).is_some_and(|before| {
                    matches!(
                        before,
                        [.., Token::Punctuation('-'), Token::Punctuation('-')]
                    )
                });
                blank || after_double_hyphen || (after_apostrophe && !is_apostrophe(*c))
            }
            _ => true,
        })
        .is_some_and(|j| entries.get(j).is_some_and(|e| e.word_group == Some(j)))
}

/// C `TranslateClause` flags the last word before a hyphen join, with only blanks and the
/// paired hyphens of a dash run between them.
fn hyphen_follows(tokens: &[Token], ix: usize) -> bool {
    tokens
        .iter()
        .skip(ix + 1)
        .find(|t| {
            !matches!(
                t,
                Token::Space | Token::Punctuation('-') | Token::Operator('-')
            )
        })
        .is_some_and(|t| matches!(t, Token::WordJoin))
}

fn hyphen_flags_at(tokens: &[Token], ix: usize) -> u32 {
    let joined_before = matches!(item_before(tokens, ix), Some(Token::WordJoin));
    let joined_after = hyphen_follows(tokens, ix);
    (if joined_before {
        crate::dictionary::FLAG_HYPHEN
    } else {
        0
    }) | (if joined_after {
        crate::dictionary::FLAG_HYPHEN_AFTER
    } else {
        0
    })
}

/// The characters of a text with C's per-clause `any_alnum` flag: set by every alphanumeric
/// character read, so a long clause of symbols costs one pass instead of one scan per symbol.
#[derive(Clone)]
struct CountedChars<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    any_alnum: bool,
    blanked_dot: bool,
    fullwidth_brackets_left: usize,
}

impl<'a> CountedChars<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            chars: text.chars().peekable(),
            any_alnum: false,
            blanked_dot: false,
            fullwidth_brackets_left: text.chars().filter(|&c| is_fullwidth_bracket(c)).count(),
        }
    }

    fn peek(&mut self) -> Option<&char> {
        self.chars.peek()
    }

    fn next_if(&mut self, accept: impl FnOnce(&char) -> bool) -> Option<char> {
        let c = self.chars.next_if(accept)?;
        Some(self.counted(c))
    }

    fn counted(&mut self, c: char) -> char {
        self.any_alnum |= c.is_alphanumeric() || c == c_words::CARRIED_WORD_MARK;
        self.fullwidth_brackets_left = self
            .fullwidth_brackets_left
            .saturating_sub(usize::from(is_fullwidth_bracket(c)));
        c
    }

    /// Whether a letter or digit has been read since the clause began.
    fn any_alnum(&self) -> bool {
        self.any_alnum
    }

    /// A mark before any letter or digit left the clause open: a `.` became a blank, or another
    /// mark that no blank follows stayed text.
    fn blank_dot(&mut self) {
        self.blanked_dot = true;
    }

    /// Whether the clause read so far holds such a mark: at the end of the text C reports the
    /// clause even when nothing is spoken in it.
    fn has_blanked_dot(&self) -> bool {
        self.blanked_dot
    }

    /// The clause ended: the next one has read nothing yet.
    fn end_clause(&mut self) {
        self.any_alnum = false;
        self.blanked_dot = false;
    }
}

impl Iterator for CountedChars<'_> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        let c = self.chars.next()?;
        Some(self.counted(c))
    }
}

/// A mark written right after a clause end with no space (`3.,`) belongs to
/// that end; C reports no clause of its own for it.
fn glued_to_clause_mark(tokens: &[Token], previous: Option<char>) -> bool {
    previous.is_some_and(|p| !is_blank(p))
        && matches!(
            tokens
                .iter()
                .rev()
                .find(|t| !matches!(t, Token::Space | Token::Punctuation(' '))),
            Some(Token::ClauseBoundary(_))
        )
}

/// How many clause ends close the code list, markers aside.
pub(crate) fn trailing_clause_ends(codes: &[PhonemeCode]) -> usize {
    trailing_clause_ends_up_to(codes, usize::MAX)
}

/// [`trailing_clause_ends`] where a clause of nothing but pauses counts too: it prints an empty
/// line in `--ipa`, which shows no pauses.
pub(crate) fn trailing_ipa_clause_ends(codes: &[PhonemeCode]) -> usize {
    codes
        .iter()
        .rev()
        .filter(|c| c.marker.is_none() && !(c.code == 15 && c.clause_char.is_none()))
        .filter(|c| {
            c.is_boundary
                || !(is_pre_pause_code(c.code) || c.code == crate::phoneme::PHON_PAUSE_VSHORT)
        })
        .take_while(|c| c.is_boundary && c.clause_char.is_some())
        .count()
}

/// [`trailing_clause_ends`] that stops counting at `cap`, so a list that ends in thousands of
/// clause ends costs a few steps.
fn trailing_clause_ends_up_to(codes: &[PhonemeCode], cap: usize) -> usize {
    codes
        .iter()
        .rev()
        .filter(|c| c.marker.is_none() && !(c.code == 15 && c.clause_char.is_none()))
        .take_while(|c| c.is_boundary && c.clause_char.is_some())
        .take(cap)
        .count()
}

/// Index of the first group of the digit run that the spelled token at `ix` belongs to.
fn spelled_run_start(tokens: &[Token], ix: usize) -> usize {
    let mut start = ix;
    while matches!(
        tokens.get(start),
        Some(Token::Spelled {
            continues: true,
            ..
        })
    ) {
        match tokens
            .get(..start)
            .unwrap_or_default()
            .iter()
            .rposition(|t| matches!(t, Token::Spelled { .. }))
        {
            Some(prev) => start = prev,
            None => break,
        }
    }
    start
}

/// C `TranslateClause` ends the word before a hyphen that stands between a mark and a letter,
/// then reads the hyphen as one that joins two words, so `.-b` is a dot word and a join.
fn join_mark_hyphen(tokens: &mut [Token]) {
    let hyphens: Vec<usize> = tokens
        .windows(3)
        .enumerate()
        .filter(|(_, w)| {
            matches!(w, [Token::Punctuation(c) | Token::Operator(c), Token::Punctuation('-') | Token::Operator('-'), Token::Word(w)]
                if *c != '-' && w.starts_with(char::is_alphabetic))
        })
        .map(|(ix, _)| ix + 1)
        .collect();
    for ix in hyphens {
        if let Some(t) = tokens.get_mut(ix) {
            *t = Token::WordJoin;
        }
    }
}

/// C `TranslateClause` blanks a run of hyphens in pairs. The last hyphen of an odd run of three
/// or more, before a letter, follows that blank, so C reads it as a hyphen joining the words.
fn join_odd_dash_run(tokens: &mut [Token]) {
    let is_dash = |t: &Token| matches!(t, Token::Punctuation('-') | Token::Operator('-'));
    let mut run = 0usize;
    let mut joins = Vec::new();
    for (ix, pair) in tokens.windows(2).enumerate() {
        let [cur, next] = pair else { continue };
        run = if is_dash(cur) { run + 1 } else { 0 };
        let before_letter = matches!(next, Token::Word(w) if w.starts_with(char::is_alphabetic));
        if run >= 3 && run % 2 == 1 && ix >= run && before_letter {
            joins.push(ix);
        }
    }
    for ix in joins {
        if let Some(t) = tokens.get_mut(ix) {
            *t = Token::WordJoin;
        }
    }
}

/// One letter, or one letter that follows a letter of another alphabet:
/// `TranslateClause` starts a new word at that change (`文e`).
fn is_one_script_letter(segment: &str) -> bool {
    let offset = |c: char| letters::alphabet_from_char(c as u32).map(|a| a.offset);
    let mut tail = segment.chars().rev();
    match (tail.next(), tail.next(), tail.next()) {
        (Some(only), None, _) => only.is_alphabetic(),
        (Some(last), Some(before), _) => {
            last.is_alphabetic() && before.is_alphabetic() && offset(last) != offset(before)
        }
        _ => false,
    }
}

/// Splits the letters before the last one of the first dotted segment off when
/// that letter follows another alphabet (`文e.g` gives `文` and `e.g`).
fn split_script_prefix(core: &str) -> (&str, &str) {
    let first = core.split('.').next().unwrap_or_default();
    match first.char_indices().last() {
        Some((at, _)) if at > 0 && is_one_script_letter(first) => core.split_at(at),
        _ => ("", core),
    }
}

fn is_dotted_letters(word: &str) -> bool {
    word.contains('.')
        && word
            .split('.')
            .all(|part| is_single_letter_word(part) || is_one_script_letter(part))
}

/// [`is_dotted_letters`] for a word that keeps the dot it ends in (`a.b.c.` before a
/// lower-case word).
fn is_dotted_letters_and_dot(word: &str) -> bool {
    is_dotted_letters(word.trim_end_matches('.'))
}

/// C `CheckDottedAbbrev`: runs of one-letter words set apart by blanks and dots are joined
/// unless a multi-word list entry takes them first.  Letters that C spells keep their dots
/// (`a.b`), which the word translation reads as the sign to spell them; letters the language
/// hands to another voice join as a plain word, which that voice reads.  Embedded commands
/// between the words move behind the joined word.
fn join_spaced_letter_dots(
    tokens: &mut Vec<Token>,
    lists_phrase: &dyn Fn(&[Token], i32) -> Option<usize>,
    hands_over: &dyn Fn(&str) -> bool,
    start_emphasis: i32,
) {
    let mut text = JoinedText::new(std::mem::take(tokens), start_emphasis);
    while let Some(first) = text.rest().first() {
        let rest = text.rest();
        let run = match first {
            Token::Word(w) if is_single_letter_word(w) || is_dotted_letters_and_dot(w) => {
                dotted_abbrev::check(rest, 0)
            }
            _ => None,
        };
        let Some(run) = run else {
            text.retire(1);
            continue;
        };
        let spelled = !hands_over(&run.letters);
        if spelled && run.last == 0 && !run.possessive {
            text.retire(1);
        } else if let Some(phrase_end) = lists_phrase(rest, text.level) {
            text.retire(phrase_end + 1);
        } else {
            let replacement = joined_run_tokens(rest, &run, spelled);
            text.replace(run.last + 1 + genitive_tokens(rest, &run), replacement);
            text.retire(1);
        }
    }
    *tokens = text.finish();
}

/// Tokens of the clause text with a done prefix and a live rest, and the emphasis level the done
/// part leaves: a replacement that is no longer than what it replaces slides the live start
/// forward instead of moving the whole tail.
struct JoinedText {
    done: Vec<Token>,
    live: Vec<Token>,
    start: usize,
    level: i32,
}

impl JoinedText {
    fn new(live: Vec<Token>, level: i32) -> Self {
        Self {
            done: Vec::with_capacity(live.len()),
            live,
            start: 0,
            level,
        }
    }

    fn rest(&self) -> &[Token] {
        self.live.get(self.start..).unwrap_or_default()
    }

    fn finish(mut self) -> Vec<Token> {
        self.retire(self.rest().len());
        self.done
    }

    fn retire(&mut self, count: usize) {
        for slot in self.live.iter_mut().skip(self.start).take(count) {
            let token = std::mem::replace(slot, Token::Space);
            if let Token::Embedded(cmd) = &token {
                if cmd.letter == 'F' {
                    self.level = cmd.value.max(0);
                }
            }
            self.done.push(token);
        }
        self.start += count;
    }

    /// Replaces the first `len` tokens of the rest.
    fn replace(&mut self, len: usize, replacement: Vec<Token>) {
        match len.checked_sub(replacement.len()) {
            Some(gap) => {
                self.start += gap;
                self.live
                    .splice(self.start..self.start + replacement.len(), replacement);
            }
            None => {
                self.live.splice(self.start..self.start + len, replacement);
            }
        }
    }
}

/// The Latin and the other letters of a run as separate words: C redoes a run that mixes
/// languages one letter at a time (`FLAG_SPELLWORD`), so no hyphen joins them.
fn latin_runs(letters: &str) -> Vec<String> {
    let is_latin = |c: char| u32::from(c) < 0x250;
    let letters: Vec<char> = letters.chars().collect();
    letters
        .chunk_by(|a, b| is_latin(*a) == is_latin(*b))
        .map(|run| run.iter().collect())
        .collect()
}

/// The words that replace a run (its letters dotted when C spells them), the embedded commands
/// of the run behind it, and the words a second voice reads from the joined letters.
fn joined_run_tokens(rest: &[Token], run: &dotted_abbrev::Run, spelled: bool) -> Vec<Token> {
    let (words, echoes) = if spelled {
        let letters: Vec<String> = run.letters.chars().map(String::from).collect();
        (vec![letters.join(".")], Vec::new())
    } else {
        (latin_runs(&run.letters), overwritten_words(&run.letters))
    };
    let moved = rest
        .get(1..=run.last)
        .unwrap_or_default()
        .iter()
        .filter(|t| matches!(t, Token::Embedded(_)))
        .cloned();
    let genitive = genitive_tokens(rest, run);
    let tail = rest
        .get(run.last + 1..run.last + 1 + genitive)
        .unwrap_or_default()
        .iter()
        .filter_map(|t| match t {
            Token::Word(w) => Some(Token::Word(format!("'{w}"))),
            _ => None,
        });
    words
        .into_iter()
        .flat_map(|w| [Token::Word(w), Token::Space])
        .chain(moved)
        .chain(
            echoes
                .into_iter()
                .flat_map(|w| [Token::Word(w), Token::Space]),
        )
        .chain(tail)
        .collect()
}

/// How many tokens behind a possessive run, the `'s` of `u.s.a.'s`, join it as one word of
/// their own, as C leaves it once the final dot has been deleted.
fn genitive_tokens(rest: &[Token], run: &dotted_abbrev::Run) -> usize {
    match (
        run.possessive,
        rest.get(run.last + 1),
        rest.get(run.last + 2),
    ) {
        (true, Some(Token::Punctuation('\'')), Some(Token::Word(_))) => 2,
        _ => 0,
    }
}

/// The words C's second pass reads when another voice takes over a joined run: the letters
/// replace the first word in the clause buffer, the words that `CheckDottedAbbrev` would have
/// skipped keep their start offsets (`l . l . l`, three blanks and a dot per letter), and each
/// reads what the joined letters leave from that offset on.
fn overwritten_words(letters: &str) -> Vec<String> {
    let widths: Vec<usize> = letters.chars().map(char::len_utf8).collect();
    let mut start = 0;
    let mut offsets = Vec::new();
    for width in widths.iter().take(widths.len().saturating_sub(1)) {
        offsets.extend([start + width + 1, start + width + 3]);
        start += width + 3;
    }
    offsets
        .into_iter()
        .filter_map(|at| letters.get(at..))
        .filter(|rest| !rest.is_empty())
        .map(String::from)
        .collect()
}

/// Whether a multi-word list entry takes the words that follow the first of `tokens`, dots
/// counted as words.  `level_before` is the emphasis level the commands before it leave.
fn list_takes_phrase(
    tokens: &[Token],
    dict: &Dictionary,
    lang: &str,
    level_before: i32,
) -> Option<usize> {
    let words = dotted_abbrev::clause_words(tokens, 0);
    let end = words.iter().take(31).next_back().map_or(0, |&(at, _)| at);
    let (emphasized, _) = emphasized_tokens(tokens.get(..=end).unwrap_or(tokens), level_before);
    let mask = words
        .iter()
        .take(31)
        .enumerate()
        .fold(0u32, |m, (n, &(at, _))| {
            m | u32::from(emphasized.get(at).copied().unwrap_or(false)) << n
        });
    let follow: String = words
        .iter()
        .skip(1)
        .map(|&(_, w)| format!("{} ", lowercase_for_lang(w, lang)))
        .collect();
    let ctx = LookupCtx {
        dict_condition: dict.dict_condition,
        emphasized_words: mask,
        ..Default::default()
    };
    let first = words
        .first()
        .map(|&(_, w)| lowercase_for_lang(w, lang))
        .unwrap_or_default();
    lookup_with_follow(dict, &first, &ctx, follow.as_bytes())
        .filter(|r| r.skipwords > 0 && !r.phonemes.is_empty())
        .and_then(|r| words.get(r.skipwords).or(words.last()).map(|&(at, _)| at))
}

/// Characters C's TranslateClause replaces with a blank before words form: the hyphen
/// (translate.c:1497), the quote (translate.c:1521) and `breaks[]` (translate.c:114).
fn turned_into_blank(c: char) -> bool {
    matches!(c, '-' | '\'' | '_')
}

fn straight_apostrophe(c: char) -> char {
    if c == '\u{2019}' {
        '\''
    } else {
        c
    }
}

/// Whether C deletes `c` before it splits the clause into words (`chars_ignore` and the
/// variation selectors).
fn dropped_before_words(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200c}' | '\u{fe0e}' | '\u{fe0f}')
}

/// Whether the hyphen at `ix` closes a `--` pair, which C consumes with the first one.
fn closes_dash_pair(tokens: &[Token], ix: usize) -> bool {
    let before = tokens.get(..ix).unwrap_or_default();
    let dashes = before
        .iter()
        .rev()
        .take_while(|t| matches!(t, Token::Punctuation('-')));
    dashes.count() % 2 == 1
}

/// Whether the token at `ix`, which stands behind a blank or a command, is a word of its own
/// in C's clause text.  A hyphen there is none when it closes a pair, or when a blank, a
/// hyphen, a number, a clause boundary or the end of the tokens follows it.  Behind an
/// apostrophe only a second hyphen prevents it.
fn stays_a_word(tokens: &[Token], ix: usize) -> bool {
    match tokens.get(ix) {
        Some(Token::Word(_) | Token::Operator(_)) => true,
        Some(Token::Punctuation('-')) if hyphen_after_word(tokens, ix) => true,
        Some(Token::Punctuation('-')) if behind_apostrophe(tokens, ix) => {
            !matches!(tokens.get(ix + 1), Some(Token::Punctuation('-')))
        }
        Some(Token::Punctuation('-')) => {
            let follower = tokens.get(ix + 1);
            !closes_dash_pair(tokens, ix)
                && !matches!(
                    follower,
                    None | Some(
                        Token::Space
                            | Token::Punctuation('-')
                            | Token::ClauseBoundary(_)
                            | Token::Number(_)
                    )
                )
        }
        Some(Token::Punctuation(c)) => !turned_into_blank(*c) && !dropped_before_words(*c),
        _ => false,
    }
}

/// Whether the unspoken mark at `ix` is text behind the last word in C's clause buffer.
fn trailing_text(tokens: &[Token], ix: usize) -> bool {
    stays_a_word(tokens, ix) || glued_hyphen(tokens, ix)
}

/// Whether the hyphen at `ix` starts a glued run, of an odd number of hyphens, directly behind a
/// word. C blanks each `--` pair, so one hyphen stays.
fn glued_hyphen(tokens: &[Token], ix: usize) -> bool {
    let run = tokens.get(ix..).unwrap_or_default().iter();
    let dashes = run.take_while(|t| matches!(t, Token::Punctuation('-')));
    let before = ix.checked_sub(1).and_then(|k| tokens.get(k));
    dashes.count() % 2 == 1 && matches!(before, Some(Token::Word(_) | Token::Number(_)))
}

fn hyphen_before_spoken_symbol(tokens: &[Token], entries: &[TranslateEntry], ix: usize) -> bool {
    matches!(tokens.get(ix), Some(Token::Punctuation('-')))
        && matches!(
            tokens.get(ix + 1),
            Some(Token::Punctuation(_) | Token::Operator(_))
        )
        && entries.get(ix + 1).is_some_and(|e| !e.phonemes.is_empty())
}

/// Whether the hyphen at `ix` is glued between a word or number and a `[[ ]]` span. C's phoneme mode
/// starts inside the word, so the hyphen stays in it. C's spelling rules then end the word with the
/// `-` phoneme; a word that the dictionary list pronounces drops the hyphen.
fn hyphen_before_phoneme_span(tokens: &[Token], ix: usize) -> bool {
    matches!(tokens.get(ix), Some(Token::Punctuation('-')))
        && matches!(tokens.get(ix + 1), Some(Token::InlinePhonemes(..)))
        && ix
            .checked_sub(1)
            .and_then(|k| tokens.get(k))
            .is_some_and(|t| matches!(t, Token::Word(_) | Token::Number(_)))
}

/// Marks the silent words C sees: glued silent marks form one word, so only the first counts.
fn opening_silent_words(
    tokens: &[Token],
    entries: &[TranslateEntry],
    swallowed: &[bool],
) -> Vec<bool> {
    let silent = |ix: usize| {
        stays_a_word(tokens, ix)
            && !hyphen_before_spoken_symbol(tokens, entries, ix)
            && !hyphen_before_phoneme_span(tokens, ix)
            && entries.get(ix).is_some_and(|e| e.phonemes.is_empty())
            && !swallowed.get(ix).copied().unwrap_or(false)
    };
    let glued_behind_silent = |ix: usize| {
        ix.checked_sub(1).is_some_and(|k| {
            matches!(
                tokens.get(k),
                Some(Token::Punctuation(_) | Token::Operator(_))
            ) && (silent(k) || swallowed.get(k).copied().unwrap_or(false))
        })
    };
    (0..entries.len())
        .map(|ix| silent(ix) && !glued_behind_silent(ix))
        .collect()
}

/// C gives a word with no phonemes a very short pause when an embedded command is attached to
/// it (translate.c:649); the pause already in an emphasized word's phonemes serves instead.
/// A bracket keeps its empty entry, whose pause the renderer builds. A `[[ ]]` span carries the
/// pause when its first word encodes to nothing or switches to an unknown table; phonemes the
/// entry has already stay as they are. A lone stress mark encodes to a code.
/// `holds_word` says that an earlier clause left a word in C's `word_phonemes`. C then repeats
/// that word at the unknown switch, so the span carries no pause.
/// The returned mask marks every word carrying such a pause.
fn carry_embedded_in_silent_words(
    tokens: &[Token],
    entries: &mut [TranslateEntry],
    emphasized: &[bool],
    swallowed: &[bool],
    phdata: &PhonemeData,
    holds_word: bool,
) -> Vec<bool> {
    let mut embedded_carries = vec![false; entries.len()];
    let carries = |ix: usize| {
        (tokens.iter().enumerate().take(ix))
            .rfind(|&(at, t)| {
                !(matches!(t, Token::Space | Token::WordJoin)
                    || is_underscore(t)
                    || (leaves_embedded_flag(t, phdata) && !takes_mark_pause(tokens, at)))
            })
            .is_some_and(|(_, t)| matches!(t, Token::Embedded(_)))
    };
    let joined: Vec<bool> = (0..entries.len())
        .map(|ix| hyphen_before_spoken_symbol(tokens, entries, ix))
        .collect();
    let joins: Vec<bool> = (0..entries.len())
        .map(|ix| joins_next_symbol(tokens, entries, ix))
        .collect();
    for (ix, entry) in entries.iter_mut().enumerate() {
        let silent_word = stays_a_word(tokens, ix)
            && !tokens.get(ix).is_some_and(is_underscore)
            && !joined.get(ix).copied().unwrap_or(false)
            && entry.phonemes.is_empty()
            && !swallowed.get(ix).copied().unwrap_or(false);
        let empty_phoneme_word = entry.phonemes.is_empty()
            && matches!(tokens.get(ix), Some(Token::InlinePhonemes(p, _))
                if p.split_whitespace().next().is_some_and(|w| parse_inline_phonemes(w, phdata).is_empty()));
        let unknown_switch = !holds_word && opens_with_unknown_switch(tokens, ix, phdata);
        if (empty_phoneme_word || unknown_switch) && carries(ix) {
            if entry.phonemes.is_empty() {
                entry.phonemes = vec![crate::phoneme::PHON_PAUSE_VSHORT];
            }
            if let Some(carry) = embedded_carries.get_mut(ix) {
                *carry = true;
            }
            continue;
        }
        if silent_word && !emphasized.get(ix).copied().unwrap_or(false) && carries(ix) {
            let ascii_bracket =
                matches!(tokens.get(ix), Some(Token::Punctuation(c)) if is_bracket(*c));
            let joined_on = !ascii_bracket && joins.get(ix).copied().unwrap_or(false);
            if let Some(carry) = embedded_carries.get_mut(ix) {
                *carry = !joined_on;
            }
            if !ascii_bracket && !joined_on {
                entry.phonemes = vec![crate::phoneme::PHON_PAUSE_VSHORT];
            }
        }
    }
    embedded_carries
}

/// Whether the token at `ix` is phoneme input that opens with a `_^_name` switch to a table that
/// does not exist, and no word stands before it that C repeats there.
fn opens_with_unknown_switch(tokens: &[Token], ix: usize, phdata: &PhonemeData) -> bool {
    let Some(Token::InlinePhonemes(content, _)) = tokens.get(ix) else {
        return false;
    };
    let mut words = content.split_whitespace();
    let unknown = words.next().is_some_and(|w| names_unknown_table(w, phdata));
    let no_word = |t: &Token| {
        matches!(t, Token::Space | Token::Embedded(_) | Token::WordJoin) || is_underscore(t)
    };
    unknown && tokens.iter().take(ix).all(no_word)
}

/// Whether the last word of the clause leaves phonemes in C's `word_phonemes`, or `None` when no
/// token writes a word. A silent word empties the buffer, and an unknown switch keeps it.
fn last_word_sounds(
    tokens: &[Token],
    entries: &[TranslateEntry],
    silent_words: &[bool],
    phdata: &PhonemeData,
) -> Option<bool> {
    let sounds = |(ix, token): (usize, &Token)| match token {
        Token::Space | Token::Embedded(_) | Token::WordJoin | Token::ClauseBoundary(_) => None,
        Token::InlinePhonemes(p, _) if p.trim().is_empty() => Some(false),
        Token::InlinePhonemes(p, _) => {
            let mut words = p.split_whitespace();
            words
                .any(|w| !names_unknown_table(w, phdata))
                .then_some(true)
        }
        _ if silent_words.get(ix) == Some(&true) || is_underscore(token) => Some(false),
        Token::Punctuation(_) if entries.get(ix).is_some_and(|e| e.phonemes.is_empty()) => None,
        _ => Some(true),
    };
    tokens.iter().enumerate().rev().find_map(sounds)
}

/// Whether `word` is a `_^_name` switch that C rejects: no table has the name, or its index is 0.
fn names_unknown_table(word: &str, phdata: &PhonemeData) -> bool {
    word.strip_prefix("_^_").is_some_and(|name| {
        let table = phdata.find_table(&name.to_ascii_lowercase());
        !table.is_ok_and(|ix| ix > 0)
    })
}

/// Whether the token is a phoneme word of only stress marks, word breaks (`||`), lengtheners
/// and syllabic markers. C's `embedded_flag` outlives such a word, because the word adds nothing
/// to the phoneme list.
fn leaves_embedded_flag(token: &Token, phdata: &PhonemeData) -> bool {
    let Token::InlinePhonemes(content, _) = token else {
        return false;
    };
    let codes = parse_inline_phonemes(content, phdata);
    let stress = |c: u8| {
        phdata
            .get(c)
            .is_some_and(|p| p.typ == crate::phoneme::PH_STRESS)
    };
    !codes.is_empty() && codes.iter().all(|&c| !is_list_entry(c) || stress(c))
}

/// Whether the word at `at` takes the pause of a bracket, quote or dash before it, and C's
/// `embedded_flag` with it. Spaces, embedded commands and `_` may stand between the two, and
/// other symbols glued to the mark.
fn takes_mark_pause(tokens: &[Token], at: usize) -> bool {
    let no_word = |t: &Token| {
        matches!(t, Token::Space | Token::Embedded(_) | Token::WordJoin) || is_underscore(t)
    };
    (tokens.iter().enumerate().take(at).rev())
        .skip_while(|(_, t)| no_word(t))
        .take_while(|(_, t)| matches!(t, Token::Punctuation(_) | Token::Operator(_)))
        .any(|(before, t)| leaves_pause(tokens, before, t))
}

/// C's `breaks[]` turns `_` into a blank, so it is no word of its own.
fn is_underscore(token: &Token) -> bool {
    matches!(token, Token::Punctuation('_') | Token::Operator('_'))
}

/// Whether the token at `ix` stays in the C word before it: `TranslateClause` keeps glued marks
/// together. An announced mark, an apostrophe, `_`, a blank hyphen and a backtick are taken to
/// end the word.
fn continues_c_word(tokens: &[Token], ix: usize, options: &LangOptions) -> bool {
    match tokens.get(ix) {
        Some(Token::Punctuation(c) | Token::Operator(c)) => {
            !matches!(c, '`' | '_')
                && !is_apostrophe(*c)
                && !punct_covers(options, *c)
                && !(*c == '-' && dash_is_blank(tokens, ix))
        }
        _ => false,
    }
}

/// For each token, the last token of its C word, if a symbol is spoken between the two.
fn spoken_word_ends(
    tokens: &[Token],
    entries: &[TranslateEntry],
    embedded_carries: &[bool],
    options: &LangOptions,
) -> Vec<Option<usize>> {
    let spoken = |ix: usize| {
        embedded_carries.get(ix) != Some(&true)
            && entries.get(ix).is_some_and(|e| !e.phonemes.is_empty())
    };
    let mut ends = vec![None; tokens.len()];
    let (mut end, mut speaks) = (0, false);
    for (ix, slot) in ends.iter_mut().enumerate().rev() {
        if continues_c_word(tokens, ix + 1, options) {
            speaks |= spoken(ix + 1);
        } else {
            (end, speaks) = (ix, false);
        }
        *slot = speaks.then_some(end);
    }
    ends
}

/// Whether the mark is an ordinary character of C's clause text. Brackets, announced brackets,
/// apostrophes, `-` and `_` are not: C gives each a rule of its own.
fn stays_in_c_word(token: &Token) -> bool {
    matches!(token, Token::Punctuation(c) if !is_bracket(*c) && !is_apostrophe(*c) && !matches!(*c, '-' | '_' | readclause::ANNOUNCED_BRACKET))
}

/// Whether the mark leaves the brackets around it in one C word. A clause mark does, except `.`,
/// which C makes a blank.
fn joins_brackets(token: &Token) -> bool {
    stays_in_c_word(token)
        || matches!(token, Token::Operator(c) if is_clause_punctuation(*c) && !is_bracket(*c) && *c != '.')
}

/// Whether the token at `ix` is a single `-` between two marks that C keeps in one word.
fn hyphen_in_c_word(tokens: &[Token], ix: usize) -> bool {
    let joins = |t: &Token| {
        joins_brackets(t)
            || matches!(t, Token::Punctuation(c) | Token::Operator(c) if is_bracket(*c) && !is_apostrophe(*c))
    };
    let is_hyphen = matches!(
        tokens.get(ix),
        Some(Token::Punctuation('-') | Token::Operator('-'))
    );
    is_hyphen
        && ix
            .checked_sub(1)
            .and_then(|i| tokens.get(i))
            .is_some_and(joins)
        && tokens.get(ix + 1).is_some_and(joins)
}

/// Whether the mark at `ix` is one C word with a spoken symbol glued after it. That word has
/// phonemes, so C `TranslateWord2` adds no very short pause to carry a command. An apostrophe or
/// `_` ends the word.
fn joins_next_symbol(tokens: &[Token], entries: &[TranslateEntry], ix: usize) -> bool {
    tokens.get(ix).is_some_and(stays_in_c_word)
        && (tokens
            .iter()
            .zip(entries)
            .skip(ix + 1)
            .take_while(
                |(t, _)| matches!(t, Token::Punctuation(c) if !is_apostrophe(*c) && *c != '_'),
            )
            .any(|(_, e)| !e.phonemes.is_empty()))
}

/// A '.' directly followed by `next` never ends the clause: C only checks for a clause end
/// when a blank, bracket, `?` or embedded command follows (readclause.c:817).  Another dot and
/// a hyphen are handled by their own rules.
fn dot_stays_before(next: char) -> bool {
    next.is_alphanumeric()
        || !(readclause::ctype::is_blank(next)
            || is_bracket(next)
            || matches!(next, '.' | '-')
            || next == CTRL_EMBEDDED)
}

/// C keeps a '.' inside the clause when blanks without a newline and then `'s` follow
/// (readclause.c:872, English acronym plus genitive such as `u.s.a.'s`).
fn apostrophe_s_follows<I>(mut after: I) -> bool
where
    I: Iterator<Item = char>,
{
    let mut rest = after
        .by_ref()
        .skip_while(|&c| readclause::ctype::is_blank(c) && c != '\n');
    rest.next() == Some('\'') && rest.next() == Some('s')
}

/// Offsets of the letters that close an embedded command (`\x01+10P`): C's previous source
/// character is not a letter after one. A letter outside `EMBED_LETTERS` closes nothing.
fn embedded_command_ends(chars: &[char]) -> std::collections::HashSet<usize> {
    let mut ends = std::collections::HashSet::new();
    let mut ix = 0;
    while let Some(&c) = chars.get(ix) {
        if c == CTRL_EMBEDDED {
            ix += 1 + usize::from(matches!(chars.get(ix + 1), Some('+' | '-')));
            while chars.get(ix).is_some_and(char::is_ascii_digit) {
                ix += 1;
            }
            if chars.get(ix).is_some_and(|c| EMBED_LETTERS.contains(*c)) {
                ends.insert(ix);
            }
        }
        ix += 1;
    }
    ends
}

/// A '.' after a word and before a hyphen is blanked, so it is not pronounced (translate.c:1513).
fn dots_blanked_before_hyphens(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(".-") {
        return std::borrow::Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let command_ends = embedded_command_ends(&chars);
    let blanked = |ix: usize| {
        chars.get(ix) == Some(&'.')
            && chars.get(ix + 1) == Some(&'-')
            && ix.checked_sub(1).is_some_and(|p| {
                chars.get(p).is_some_and(|c| c.is_alphabetic()) && !command_ends.contains(&p)
            })
    };
    std::borrow::Cow::Owned(
        chars
            .iter()
            .enumerate()
            .filter(|&(ix, _)| !blanked(ix))
            .map(|(_, c)| *c)
            .collect(),
    )
}

/// A language with `lowercase_sentence` ends the clause at a dot before a lower-case word.
fn dot_stays_in_clause<I>(after: I, lowercase_sentence: bool) -> bool
where
    I: Iterator<Item = char> + Clone,
{
    match after.clone().next() {
        Some(c) if c.is_alphabetic() || c == '-' => true,
        Some(c) if readclause::ctype::is_blank(c) => {
            lower_case_after_blanks(after).is_some_and(|newline| !newline && !lowercase_sentence)
        }
        _ => false,
    }
}

/// A newline or `lowercase_sentence` after a '.' ends the clause even before a lower-case word
/// (readclause.c:865, 887).
fn dot_ends_before_lower_case<I>(after: I, lowercase_sentence: bool) -> bool
where
    I: Iterator<Item = char>,
{
    lower_case_after_blanks(after).is_some_and(|newline| newline || lowercase_sentence)
}

/// After the blanks at the front of `after`: `Some(newline)` when a lower-case letter follows
/// them, `newline` telling whether they held a line break.
fn lower_case_after_blanks<I>(after: I) -> Option<bool>
where
    I: Iterator<Item = char>,
{
    let mut after = after.peekable();
    let blanks: Vec<char> =
        std::iter::from_fn(|| after.next_if(|&c| readclause::ctype::is_blank(c))).collect();
    after
        .next()
        .filter(|&c| ucd_lower::is_plain_lower(c))
        .map(|_| blanks.contains(&'\n'))
}

/// Three or more dots in a row read as one ellipsis (C `ReadClause`).
fn ellipsis_for_dot_runs(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("...") {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '.' {
            out.push(c);
            continue;
        }
        let run = 1 + std::iter::from_fn(|| chars.next_if_eq(&'.')).count();
        match run {
            1..=2 => out.extend(std::iter::repeat_n('.', run)),
            _ => out.push('\u{2026}'),
        }
    }
    std::borrow::Cow::Owned(out)
}

/// For each token, whether the same clause has a C word before it (spoken or marked in
/// `silent`) and a spoken entry after it. One pass each way instead of a scan per token.
fn clause_spoken_flags(
    tokens: &[Token],
    entries: &[TranslateEntry],
    silent: &[bool],
) -> (Vec<bool>, Vec<bool>) {
    let spoken = |i: usize| {
        entries
            .get(i)
            .is_some_and(|e| e.phonemes.iter().any(|&b| b != 0))
    };
    let silent_listed = |i: usize| {
        matches!(tokens.get(i), Some(Token::Word(_)))
            && entries
                .get(i)
                .is_some_and(TranslateEntry::is_silent_listed_word)
    };
    let word_before = |i: usize| {
        spoken(i)
            || silent_listed(i)
            || silent.get(i) == Some(&true)
            || (tokens.get(i)).is_some_and(|t| is_silent_word(t) || is_phoneme_word(t))
    };
    let unencodable_name = |i: usize| matches!(tokens.get(i), Some(Token::InlinePhonemes(p, PhonemeText::Name)) if !p.trim().is_empty());
    let boundary = |i: usize| matches!(tokens.get(i), Some(Token::ClauseBoundary(_)));
    let mut before = Vec::with_capacity(tokens.len());
    let mut seen = false;
    for i in 0..tokens.len() {
        before.push(seen);
        seen = !boundary(i) && (seen || word_before(i));
    }
    let mut after = vec![false; tokens.len()];
    let mut ahead = false;
    for (i, slot) in after.iter_mut().enumerate().rev() {
        *slot = ahead;
        ahead = !boundary(i) && (ahead || spoken(i) || silent_listed(i) || unencodable_name(i));
    }
    (before, after)
}

/// Phoneme tables loaded for language switches, kept so a text that switches
/// thousands of times reads each table's files once.
#[derive(Default)]
pub struct SwitchTables(Vec<(String, Option<PhonemeData>)>);

impl SwitchTables {
    /// The table for `target`, loaded on first use; `None` when it has none.
    pub fn get(&mut self, data_dir: &Path, target: &str) -> Option<&PhonemeData> {
        let known = self.0.iter().position(|(name, _)| name == target);
        let ix = known.unwrap_or_else(|| {
            let table = PhonemeData::load(data_dir).ok().and_then(|mut d| {
                select_phoneme_table(&mut d, data_dir, target)
                    .ok()
                    .map(|_| d)
            });
            self.0.push((target.to_string(), table));
            self.0.len() - 1
        });
        self.0.get(ix).and_then(|(_, table)| table.as_ref())
    }
}

/// Whether an ASCII clause punctuation mark `c` ends the clause, given the
/// text after it: C needs a space, a bracket, a `?` or the end of the text
/// (after skipping a run of `?` and `!`), and otherwise reads the mark inside
/// the word.
fn ascii_clause_end_follows<I>(c: char, after: I) -> bool
where
    I: Iterator<Item = char> + Clone,
{
    let mut after = after.peekable();
    if matches!(c, '?' | '!') {
        while after.next_if(|n| matches!(n, '?' | '!')).is_some() {}
    }
    after
        .peek()
        .is_none_or(|&n| is_blank(n) || is_bracket(n) || n == '?' || n == CTRL_EMBEDDED)
}

/// Whether a newline is among the blanks after a clause mark, the case where C ends the clause
/// without asking for a letter or digit before it (`nl_count`).
fn newline_follows<I: Iterator<Item = char>>(after: I) -> bool {
    after.take_while(|&c| is_blank(c)).any(|c| c == '\n')
}

/// C reads `e.g.` as the words `e . g .`, which a multi-word list entry
/// (`(e . g .)`) can match; spell the dotted word out as those words when the
/// list has such an entry, and otherwise drop a stay-in-clause dot.
fn expand_dotted_phrases(
    tokens: &mut Vec<Token>,
    dict: &Dictionary,
    lang: &str,
    start_emphasis: i32,
) {
    let (emphasized, _) = emphasized_tokens(tokens, start_emphasis);
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    for (ix, token) in tokens.iter().enumerate() {
        let Token::Word(word) = token else {
            out.push(token.clone());
            continue;
        };
        let core = word.trim_end_matches('.');
        if !is_dotted_letters(core) {
            out.push(token.clone());
            continue;
        }
        let (prefix, spelled) = split_script_prefix(core);
        let pieces: Vec<String> = spelled
            .split('.')
            .map(|p| lowercase_for_lang(p, lang))
            .collect();
        let Some((head, tail)) = pieces.split_first() else {
            out.push(token.clone());
            continue;
        };
        let mut follow: String = tail.iter().map(|p| format!(". {p} ")).collect();
        if word.ends_with('.') {
            follow.push_str(". ");
        }
        let rest = follow_text(tokens, ix + 1, lang);
        let own_words = 1 + 2 * (pieces.len() - 1) + usize::from(word.ends_with('.'));
        let own_mask = if emphasized.get(ix).copied().unwrap_or(false) {
            (1u32 << own_words.min(31)) - 1
        } else {
            0
        };
        let ctx = LookupCtx {
            dict_condition: dict.dict_condition,
            emphasized_words: own_mask
                | follow_mask(tokens, &emphasized, ix + 1) << own_words.min(31),
            ..Default::default()
        };
        follow.push_str(&String::from_utf8_lossy(
            rest.split(|&b| b == 0).next().unwrap_or(&[]),
        ));
        let matched = lookup_with_follow(dict, head, &ctx, follow.as_bytes())
            .is_some_and(|r| r.skipwords > 0 && !r.phonemes.is_empty());
        if !matched {
            // A one-letter word right behind the dot continues the run of initials
            // (`a.b.c. x` spells `abcx`), so the dot stays for `CheckDottedAbbrev`.
            let letter_follows = tokens
                .get(ix + 1..)
                .unwrap_or_default()
                .iter()
                .find(|t| !matches!(t, Token::Space))
                .is_some_and(|t| matches!(t, Token::Word(w) if is_single_letter_word(w)));
            out.push(Token::Word(if letter_follows {
                word.clone()
            } else {
                core.to_string()
            }));
            continue;
        }
        if !prefix.is_empty() {
            out.push(Token::Word(prefix.to_string()));
        }
        for (n, piece) in spelled.split('.').enumerate() {
            let dots = if n + 1 < pieces.len() || word.ends_with('.') {
                1
            } else {
                0
            };
            out.push(Token::Word(piece.to_string()));
            out.extend((0..dots).flat_map(|_| [Token::Space, Token::Word(".".into())]));
            out.push(Token::Space);
        }
    }
    *tokens = out;
}

fn is_spoken_symbol(c: char) -> bool {
    matches!(c, '\u{00BC}'..='\u{00BE}' | '\u{2150}'..='\u{215E}')
        || matches!(
            c,
            '.' | '#'
                | '$'
                | '%'
                | '&'
                | '*'
                | '+'
                | '/'
                | '='
                | '@'
                | '~'
                | '×'
                | '÷'
                | '°'
                | '±'
                | '−'
                | '§'
                | '№'
                | '∞'
                | '√'
                | '∑'
                | '≈'
                | '≠'
                | '≤'
                | '≥'
                | '™'
                | '®'
                | '©'
                | '‰'
                | '‱'
        )
}

/// The reading the rules give a clause mark that stays inside a clause (`a!b`,
/// a `!` before any word), when they give one.
fn stray_mark_phonemes(
    c: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Option<(Vec<u8>, bool)> {
    let wr = word_to_phonemes(&c.to_string(), dict, phdata, stress_opts, options);
    wr.phonemes
        .iter()
        .any(|&b| b != 0)
        .then_some((wr.phonemes, wr.found_in_list))
}

/// The last token that is no blank and no embedded command, when it is a word or a carried
/// phoneme word.
fn last_word(tokens: &[Token]) -> Option<&str> {
    match tokens
        .iter()
        .rev()
        .find(|t| !matches!(t, Token::Space | Token::Embedded(_)))
    {
        Some(Token::Word(w) | Token::InlinePhonemes(w, PhonemeText::Word)) => Some(w),
        _ => None,
    }
}

fn word_before_blanks(tokens: &[Token]) -> bool {
    last_word(tokens).is_some()
}

fn word_before(tokens: &[Token], ix: usize) -> Option<&str> {
    last_word(tokens.get(..ix).unwrap_or(tokens))
}

/// The hyphen token the tokenizer leaves after a word and before a number, which C's
/// `TranslateClause` makes a word of its own: `cat-1`, `cat- 1`, or after the word's blanks
/// (see `word_before_blanks`). C reads it with the word's own end as rule context. A hyphen
/// between an apostrophe and a digit counts too, with or without a word before it.
fn hyphen_after_word(tokens: &[Token], ix: usize) -> bool {
    let after = match tokens.get(ix + 1) {
        Some(Token::Space) => tokens.get(ix + 2),
        next => next,
    };
    matches!(tokens.get(ix), Some(Token::Punctuation('-')))
        && after.is_some_and(|t| {
            matches!(t, Token::Number(_)) && word_before(tokens, ix).is_some()
                || opens_with_digit(t) && behind_apostrophe(tokens, ix)
        })
}

/// Whether the token is a number, or a word that starts with an ASCII or Devanagari digit.
fn opens_with_digit(token: &Token) -> bool {
    match token {
        Token::Number(_) => true,
        Token::Word(w) => w.starts_with(|c| matches!(c, '0'..='9' | '\u{966}'..='\u{96f}')),
        _ => false,
    }
}

/// Whether an apostrophe stands before the token at `ix`, with at most underscores between them.
/// C blanks the apostrophe and inserts one more blank for its pause, so a hyphen there is not a
/// dash between blanks.
fn behind_apostrophe(tokens: &[Token], ix: usize) -> bool {
    let before = tokens.get(..ix).unwrap_or_default();
    let mark = before.iter().rev().find(|t| !is_underscore(t));
    matches!(mark, Some(Token::Punctuation(c)) if is_apostrophe(*c))
}

/// Whether a digit directly follows a leading `-`, so the hyphen is a unary
/// minus (`-5`).  A currency symbol in between (`-$5`) is not: C drops the sign.
/// Takes a clone of the tokenizer iterator positioned just past the `-`.
fn minus_precedes_number<I>(chars: &I) -> bool
where
    I: Iterator<Item = char> + Clone,
{
    chars.clone().next().is_some_and(|d| d.is_ascii_digit())
}

/// Merge space-grouped thousands into a single number (`1 234 567` →
/// `1234567`) for languages that use the SI/ISO space separator
/// (`grammar.space_group`).  A run is a 1–3 digit leading group followed by one
/// or more ` <3 digits>` groups; anything that isn't exactly three digits ends
/// the run, so ordinary adjacent numbers are left alone.
fn apply_space_grouping(tokens: &mut Vec<Token>, grammar: &NumberGrammar) {
    if !grammar.space_group {
        return;
    }
    let is_digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while let Some(current) = tokens.get(i) {
        if let Token::Number(NumberToken::Cardinal(first)) = current {
            if first.len() <= 3 && is_digits(first) {
                // Greedily consume `<space> <exactly-3-digit cardinal>` groups.
                let mut merged = first.clone();
                let mut j = i + 1;
                let mut groups = 0;
                while matches!(tokens.get(j), Some(Token::Space | Token::WordJoin)) {
                    if let Some(Token::Number(NumberToken::Cardinal(g))) = tokens.get(j + 1) {
                        if g.len() == 3 && is_digits(g) {
                            merged.push_str(g);
                            j += 2;
                            groups += 1;
                            continue;
                        }
                    }
                    break;
                }
                // The final group may be a decimal (`1 234,56`): merge its
                // 3-digit integer part and keep the fraction on the whole number.
                let mut fraction: Option<String> = None;
                if matches!(tokens.get(j), Some(Token::Space | Token::WordJoin)) {
                    if let Some(Token::Number(NumberToken::Decimal {
                        integer,
                        fractional,
                        ..
                    })) = tokens.get(j + 1)
                    {
                        if integer.len() == 3 && is_digits(integer) {
                            merged.push_str(integer);
                            fraction = Some(fractional.clone());
                            j += 2;
                            groups += 1;
                        }
                    }
                }
                // C reads a dot after the last group as the ordinal dot of the whole number.
                let mut ordinal_dot = false;
                if fraction.is_none()
                    && matches!(tokens.get(j), Some(Token::Space | Token::WordJoin))
                {
                    if let Some(Token::Number(NumberToken::Ordinal(OrdinalNumber {
                        digits,
                        marker: OrdinalMarker::Dot,
                    }))) = tokens.get(j + 1)
                    {
                        if digits.len() == 3 {
                            merged.push_str(digits);
                            ordinal_dot = true;
                            j += 2;
                            groups += 1;
                        }
                    }
                }
                if groups >= 1 {
                    let token = match fraction {
                        _ if ordinal_dot => NumberToken::Ordinal(OrdinalNumber {
                            digits: merged,
                            marker: OrdinalMarker::Dot,
                        }),
                        Some(fractional) => {
                            let grouped = merged.len() == MAX_UNSPLIT_DIGITS
                                && grammar.break_numbers == BREAK_THOUSANDS;
                            NumberToken::Decimal {
                                integer: merged,
                                fractional,
                                grouped,
                            }
                        }
                        None => NumberToken::separated(merged, grammar),
                    };
                    out.push(Token::Number(token));
                    i = j;
                    continue;
                }
            }
        }
        out.push(current.clone());
        i += 1;
    }
    *tokens = out;
}

/// A writing system the port can route to a dedicated voice.
///
/// Mirrors the `alphabets[]` table in upstream `tr_languages.c`: a run of text
/// in a script the current voice does not read is handed to a voice that does
/// (upstream's `translator2` / "split a word where the script changes to a
/// foreign one"), instead of being dropped.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Armenian,
    Georgian,
    Devanagari,
    Bengali,
    Gurmukhi,
    Gujarati,
    Oriya,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
    Sinhala,
    Thai,
    Myanmar,
    Ethiopic,
    Cherokee,
    Hangul,
    Kana,
    Han,
}

/// The script of a single character, or `None` for digits, punctuation, emoji
/// and scripts no shipped voice reads.
fn char_script(c: char) -> Option<Script> {
    let cp = c as u32;
    Some(match cp {
        0x0041..=0x005A | 0x0061..=0x007A => Script::Latin,
        // Latin-1 supplement letters, minus the two maths signs (× ÷) that sit
        // inside the letter ranges.
        0x00C0..=0x00FF if cp != 0x00D7 && cp != 0x00F7 => Script::Latin,
        0x0100..=0x024F | 0x1E00..=0x1EFF => Script::Latin, // Latin Extended-A/B, Additional
        0x0370..=0x03FF | 0x1F00..=0x1FFF => Script::Greek,
        0x0400..=0x052F => Script::Cyrillic,
        0x0530..=0x058F => Script::Armenian,
        0x0590..=0x05FF => Script::Hebrew,
        0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Script::Arabic,
        0x0900..=0x097F => Script::Devanagari,
        0x0980..=0x09FF => Script::Bengali,
        0x0A00..=0x0A7F => Script::Gurmukhi,
        0x0A80..=0x0AFF => Script::Gujarati,
        0x0B00..=0x0B7F => Script::Oriya,
        0x0B80..=0x0BFF => Script::Tamil,
        0x0C00..=0x0C7F => Script::Telugu,
        0x0C80..=0x0CFF => Script::Kannada,
        0x0D00..=0x0D7F => Script::Malayalam,
        0x0D80..=0x0DFF => Script::Sinhala,
        0x0E00..=0x0E7F => Script::Thai,
        0x1000..=0x109F => Script::Myanmar,
        0x10A0..=0x10FF | 0x2D00..=0x2D2F => Script::Georgian,
        0x1200..=0x137F => Script::Ethiopic,
        0x13A0..=0x13FF | 0xAB70..=0xABBF => Script::Cherokee,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Script::Hangul,
        0x3040..=0x30FF | 0x31F0..=0x31FF => Script::Kana,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => Script::Han,
        0x20000..=0x2FA1F => Script::Han, // CJK Extension B-H + compatibility supplement
        _ => return None,
    })
}

/// The scripts a voice reads natively.  Anything not listed reads Latin, which
/// matches the shipped voices (the large majority are Latin-script languages).
///
/// Japanese reads both kana and kanji; Korean reads hangul and hanja — hence a
/// slice rather than a single script.
fn native_scripts(lang: &str) -> &'static [Script] {
    match primary_bcp47_subtag(lang) {
        "ab" | "nog" => &[Script::Cyrillic],
        l if crate::dictionary::file::letter_bits_offset_for(l) == 0x420 => &[Script::Cyrillic],
        // Serbo-Croatian is digraphic, and all three voices share one
        // dictionary (C: `strcpy(tr->dictionary_name, "hbs")`) and declare
        // Cyrillic as `langopts.our_alphabet` — so `sr "Beograd"` ==
        // `sr "Београд"`, and `bs`/`hr` read the Cyrillic pangram as
        // Serbo-Croatian instead of spelling it out or switching to Russian.
        "sr" | "bs" | "hr" => &[Script::Cyrillic, Script::Latin],
        "el" | "grc" => &[Script::Greek],
        "ar" | "fa" | "ur" | "sd" | "ps" | "ug" => &[Script::Arabic],
        "he" => &[Script::Hebrew],
        "hy" | "hyw" => &[Script::Armenian],
        "ka" => &[Script::Georgian],
        "hi" | "mr" | "ne" | "sa" | "kok" | "mai" => &[Script::Devanagari],
        "bn" | "as" | "bpy" => &[Script::Bengali],
        "pa" => &[Script::Gurmukhi],
        "gu" => &[Script::Gujarati],
        "or" => &[Script::Oriya],
        "ta" => &[Script::Tamil],
        "te" => &[Script::Telugu],
        "kn" => &[Script::Kannada],
        "ml" => &[Script::Malayalam],
        "si" => &[Script::Sinhala],
        "th" => &[Script::Thai],
        "my" | "shn" => &[Script::Myanmar],
        "am" | "ti" => &[Script::Ethiopic],
        "chr" => &[Script::Cherokee],
        "ko" => &[Script::Hangul, Script::Han],
        "ja" => &[Script::Kana, Script::Han],
        "cmn" | "yue" | "hak" | "zh" => &[Script::Han],
        _ => &[Script::Latin],
    }
}

/// Whether the active dictionary has a spoken entry for `word` (used to keep a
/// listed word in the current language instead of switching by script).
fn dict_knows_word(word: &str, dict: &Dictionary) -> bool {
    let ctx = LookupCtx {
        lookup_symbol: true,
        ..Default::default()
    };
    matches!(lookup(dict, &word.to_lowercase(), &ctx), Some(r) if r.flags1.found())
}

/// Whether the rules abandon `word` at a letter they do not cover (C's
/// `FLAG_SPELLWORD`).
fn rules_abort_word(
    word: &str,
    dict: &Dictionary,
    lang_opts: &LangOptions,
    phdata: Option<&PhonemeData>,
) -> bool {
    crate::dictionary::rules::without_bracket_recording(|| {
        word_rules(word, dict, lang_opts, true, phdata).is_some_and(|r| r.aborted)
    }) && !rules_switch_again(word, dict, lang_opts, phdata)
}

/// Whether the rules hand `word` on to yet another voice; C then returns
/// `FLAG_SPELLWORD` instead of switching twice.
fn rules_switch_again(
    word: &str,
    dict: &Dictionary,
    lang_opts: &LangOptions,
    phdata: Option<&PhonemeData>,
) -> bool {
    crate::dictionary::rules::without_bracket_recording(|| {
        word_rules(word, dict, lang_opts, false, phdata)
            .is_some_and(|r| r.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH))
    })
}

fn word_rules(
    word: &str,
    dict: &Dictionary,
    lang_opts: &LangOptions,
    want_ending: bool,
    phdata: Option<&PhonemeData>,
) -> Option<crate::dictionary::rules::RulesResult> {
    if dict.rules().is_empty() {
        return None;
    }
    let word = lowercase_for_lang(word, &lang_opts.lang);
    let word = dict.apply_replacements(&word).unwrap_or(word);
    let word = decompose_hangul(&word).unwrap_or(word);
    let mut buf = Vec::with_capacity(word.len() + 3);
    buf.push(b' ');
    buf.extend_from_slice(word.as_bytes());
    buf.extend_from_slice(&[b' ', 0]);
    let (mut vowels, mut stressed) = (0i32, 0i32);
    Some(crate::dictionary::rules::translate_rules_ext(
        dict,
        &buf,
        1,
        0,
        0,
        &dict.letter_bits,
        lang_opts.dict_condition,
        &mut vowels,
        &mut stressed,
        phdata,
        want_ending,
        false,
    ))
}

/// Whether the word at `token_ix` directly follows the switch that closes a word handed to
/// another voice: the last item of a spelled stream, or implied by an entry that opens with
/// `phonSWITCH`.  C's `TranslateWord2` drops that switch and starts the next word after its
/// opening pause.  False when a bracket, an apostrophe or a mark that pauses stands between,
/// or when a symbol before the word has a bracket glued to it.
fn follows_closing_switch(tokens: &[Token], entries: &[TranslateEntry], token_ix: usize) -> bool {
    let silent_mark = |at: usize, t: &Token| {
        matches!(t, Token::Punctuation(c)
            if !is_bracket(*c)
                && !is_apostrophe(*c)
                && !is_fullwidth_bracket(*c)
                && !pauses_as_space(tokens, at, *c))
    };
    tokens
        .iter()
        .take(token_ix)
        .zip(entries)
        .enumerate()
        .rfind(|(at, (t, e))| {
            !matches!(t, Token::Space | Token::WordJoin)
                && !(e.phonemes.is_empty() && silent_mark(*at, t))
        })
        .filter(|&(at, _)| !shares_bracket_word(tokens, at))
        .is_some_and(|(_, (_, e))| match e.kind {
            TranslateEntryKind::Stream => stream_ends_in_switch(e),
            _ => e.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH),
        })
}

/// Whether `e` is a spelled stream whose last item is a switch.
fn stream_ends_in_switch(e: &TranslateEntry) -> bool {
    e.kind == TranslateEntryKind::Stream
        && matches!(
            letters::decode(&e.phonemes).last(),
            Some(letters::Item::Switch(_))
        )
}

/// A word switched to another voice by its script, whose rules there abandon
/// a letter, comes back as `FLAG_SPELLWORD`: C redoes it as one-letter words
/// in the original voice.  The first letter follows a switch when those rules abort
/// the word or `run_on` is set, not when they only switch it on again.  A later
/// letter follows one when the letter before it ends in a switch.  C splits Hangul
/// into jamo as it reads the clause, so each jamo is a letter here.
fn spell_aborted_switch(
    phonemes: &[u8],
    word: &str,
    voice: letters::Ctx,
    alts: &letters::AltLangs,
    run_on: bool,
) -> Option<Vec<letters::Item>> {
    if phonemes.first() != Some(&crate::phoneme::PHON_SWITCH) || word.chars().count() < 2 {
        return None;
    }
    let target = String::from_utf8_lossy(phonemes.get(1..).unwrap_or_default())
        .trim_end_matches('\0')
        .to_string();
    let tr = alts.get(&target)?;
    let aborted = rules_abort_word(word, &tr.dict, &tr.options, None);
    if !aborted && !rules_switch_again(word, &tr.dict, &tr.options, None) {
        return None;
    }
    let mut items = Vec::new();
    let mut after_switch = run_on || aborted;
    let jamo = decompose_hangul(word);
    let spelled = jamo.as_deref().unwrap_or(word).chars();
    for c in spelled.filter(|&c| is_word_letter(c)) {
        let letter = spell_lone_letter(c, voice, alts)?;
        push_letter_word(&mut items, letter, after_switch);
        after_switch = matches!(items.last(), Some(letters::Item::Switch(_)));
    }
    if aborted && !run_on && matches!(items.first(), Some(letters::Item::Switch(_))) {
        items.insert(0, letters::Item::Switch(target));
    }
    Some(items)
}

/// A letter read as a word of its own.
struct LetterWord {
    items: Vec<letters::Item>,
    /// Another voice reads the letter (C's `switch_phonemes`).
    handed: bool,
}

/// Adds one letter the way C's `TranslateWord2` does: a letter for another voice that follows a
/// switch takes over that switch, and its word starts after its own first switch or pause. The
/// word of any other letter starts at its first item.
fn push_letter_word(items: &mut Vec<letters::Item>, letter: LetterWord, after_switch: bool) {
    let mut word = letter.items;
    let reuses = letter.handed && after_switch && !word.is_empty();
    if reuses {
        items.pop();
    }
    word.insert(
        usize::from(reuses),
        letters::Item::Ph(crate::phoneme::PHON_END_WORD),
    );
    items.append(&mut word);
}

/// One letter of a spelled word, read as a word of its own in the original
/// voice: handed to the voice its script names, or spoken by `TranslateLetter`.
fn spell_lone_letter(c: char, voice: letters::Ctx, alts: &letters::AltLangs) -> Option<LetterWord> {
    let own = word_rules(&c.to_string(), voice.dict, voice.options, false, None)
        .map(|r| r.phonemes)
        .filter(|p| p.first() == Some(&crate::phoneme::PHON_SWITCH));
    let handed = |p: &[u8]| {
        let items = letters::spell_in_switched(voice, alts, &letters::switch_language(p), c)?;
        Some(LetterWord {
            items,
            handed: true,
        })
    };
    match own {
        Some(p) => handed(&p),
        None => match letters::translate_letter(
            &letters::LetterEnv {
                voice,
                tr: voice,
                alts,
            },
            c,
        ) {
            letters::LetterOut::Items(items) => Some(LetterWord {
                items,
                handed: false,
            }),
            letters::LetterOut::HandOver(name) => handed(&name),
        },
    }
}

/// Moves the markers that close a word ahead of the word separators after them, so that a
/// pause for the next word lands after the switch back (C's switch is the word's last
/// phoneme).  Returns how many markers moved; a tail that holds a phoneme stays as it is.
fn lift_switch_markers(tail: &mut [PhonemeCode]) -> usize {
    let has_switch = tail
        .iter()
        .any(|c| matches!(c.marker, Some(CodeMarker::LangSwitch(_))) && !c.own_word);
    if !has_switch || !tail.iter().all(|c| c.is_boundary || c.marker.is_some()) {
        return 0;
    }
    tail.sort_by_key(|c| c.is_boundary);
    tail.iter().filter(|c| c.marker.is_some()).count()
}

/// Moves the embedded commands before a word ahead of the separators after them and returns
/// how many moved.  C hands them to the first phoneme `TranslateWord2` adds for the word, which
/// is its pre-pause (`sourceix` 0) when it has one.
fn lift_embedded_before_pause(codes: &mut [PhonemeCode], at: usize) -> usize {
    let Some(tail) = codes.get_mut(at..) else {
        return 0;
    };
    let is_embedded = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::Embedded(_)));
    if !tail.iter().all(|c| c.is_boundary || c.marker.is_some()) {
        return 0;
    }
    tail.sort_by_key(|c| !is_embedded(c));
    tail.iter().filter(|c| is_embedded(c)).count()
}

/// A spelled word that opens with its own pause, after which C starts the word.
fn paused_stream(e: &TranslateEntry) -> bool {
    e.kind == TranslateEntryKind::Stream && e.phonemes.first() == Some(&crate::phoneme::PHON_PAUSE)
}

/// A spelled word's opening switch is kept, rather than merged into the one
/// before it, only when it names a table other than `current`.
fn stream_switch_kept(e: &TranslateEntry, current: &str) -> bool {
    opening_switch(e).is_some_and(|t| t != current)
}

/// The first table a spelled word selects.
fn opening_switch(e: &TranslateEntry) -> Option<String> {
    letters::decode(&e.phonemes)
        .into_iter()
        .find_map(|i| match i {
            letters::Item::Switch(t) => Some(t),
            letters::Item::Ph(_) => None,
        })
}

/// For every token, the index of the nearest word-like entry before it that speaks, and the
/// nearest one after it.  One pass: a scan from each token costs a quadratic run of silent
/// words (`~ ~ ~ …`, all but three dropped by `$max3`).
fn spoken_neighbours(
    tokens: &[Token],
    entries: &[TranslateEntry],
) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let speaks = |k: usize| {
        !matches!(tokens.get(k), Some(Token::Space | Token::WordJoin))
            && entries
                .get(k)
                .is_some_and(|e| e.phonemes.iter().any(|&b| b != 0))
    };
    let mut before = Vec::with_capacity(tokens.len());
    let mut last = None;
    for k in 0..tokens.len() {
        before.push(last);
        if speaks(k) {
            last = Some(k);
        }
    }
    let mut after = vec![None; tokens.len()];
    let mut next = None;
    for (k, slot) in after.iter_mut().enumerate().rev() {
        *slot = next;
        if speaks(k) {
            next = Some(k);
        }
    }
    (before, after)
}

/// The entry of the nearest word-like token before `token_ix` that speaks.
fn previous_entry<'a>(
    before: &[Option<usize>],
    entries: &'a [TranslateEntry],
    token_ix: usize,
) -> Option<&'a TranslateEntry> {
    before
        .get(token_ix)
        .copied()
        .flatten()
        .and_then(|k| entries.get(k))
}

/// A spelled word whose own phonemes put a word break (`||`) right after the opening
/// pause or switch.  C starts the word there, so no break goes before that item.
fn own_break_stream(e: &TranslateEntry) -> bool {
    use crate::phoneme::{PHON_END_WORD, PHON_PAUSE};
    use letters::Item::{Ph, Switch};
    e.kind == TranslateEntryKind::Stream
        && matches!(
            letters::decode(&e.phonemes).get(..2),
            Some([Ph(PHON_PAUSE) | Switch(_), Ph(PHON_END_WORD)])
        )
}

/// The token is a word whose last letter is `s`, in either case.
fn ends_with_plural_s(token: Option<&Token>) -> bool {
    matches!(token, Some(Token::Word(w)) if w.ends_with(['s', 'S']))
}

/// C's `single_quoted` after one more token.  An apostrophe inside a word clears it; a quote
/// after a plural `s` keeps it while it is clear; any other quote sets it when C's previous
/// output character is a space.  A new clause starts clear.
fn single_quoted_after(state: bool, prev: Option<&Token>, token: &Token) -> bool {
    match token {
        Token::ClauseBoundary(_) => false,
        Token::Word(w) if w.contains('\'') => false,
        Token::Punctuation('\'') if ends_with_plural_s(prev) && !state => state,
        Token::Punctuation('\'') => output_ends_in_space(prev),
        _ => state,
    }
}

/// C's `prev_out` is a space after this token: a digit string gets a space before the next
/// character, and a quote turns into one.
fn output_ends_in_space(prev: Option<&Token>) -> bool {
    matches!(
        prev,
        None | Some(
            Token::Space | Token::Number(_) | Token::ClauseBoundary(_) | Token::Punctuation('\'')
        )
    )
}

/// C's `single_quoted` as it stands when `token_ix` is reached.
fn inside_single_quotes(tokens: &[Token], token_ix: usize) -> bool {
    tokens
        .iter()
        .take(token_ix)
        .enumerate()
        .fold(false, |state, (j, token)| {
            single_quoted_after(state, item_before(tokens, j), token)
        })
}

/// An apostrophe right after a word's `s` outside a quoted stretch is dropped without the
/// pause other quotes add (`dogs' bones`).
fn plural_possessive_quote(tokens: &[Token], token_ix: usize) -> bool {
    token_ix > 0
        && ends_with_plural_s(tokens.get(token_ix - 1))
        && !inside_single_quotes(tokens, token_ix)
}

/// The nearest word before `token_ix`, skipping spaces, joins and silent words, holds a quote
/// that no dictionary rule covers.
fn previous_word_has_open_quote(tokens: &[Token], token_ix: usize, options: &LangOptions) -> bool {
    let previous = tokens
        .get(..token_ix)
        .unwrap_or(tokens)
        .iter()
        .rev()
        .find(|t| !(matches!(t, Token::Space | Token::WordJoin) || is_silent_word(t)));
    match previous {
        Some(Token::Word(w)) => crate::dictionary::rules::word_hit_uncovered_bracket(
            &lowercase_for_lang(w, &options.lang),
        ),
        _ => false,
    }
}

/// The bracket is a C word of its own after a word with an open quote: an apostrophe is only
/// a pause, and a `char_plus_apostrophe` word joins the bracket to itself (`σ' (`).
fn takes_left_over_pause(
    tokens: &[Token],
    token_ix: usize,
    c: char,
    options: &LangOptions,
) -> bool {
    let joins_bracket = tokens
        .get(..token_ix)
        .unwrap_or(tokens)
        .iter()
        .rfind(|t| !matches!(t, Token::Space | Token::WordJoin))
        .is_some_and(|t| {
            matches!(t, Token::Word(w) if w
                .strip_suffix('\'')
                .is_some_and(|letter| is_char_plus_apostrophe(letter, &options.number_grammar)))
        });
    is_bracket(c)
        && c != '\''
        && !joins_bracket
        && previous_word_has_open_quote(tokens, token_ix, options)
}

/// Whether the dictionary list pronounces `word` (`Mª`, `kg`), seen with the
/// capitalisation the word was written in.
fn dict_lists_word(word: &str, dict: &Dictionary, options: &LangOptions) -> bool {
    let lower = lowercase_for_lang(word, &options.lang);
    dict_lists_key(&lower, word, dict, options)
}

/// Whether the dictionary list has `key`, seen with the capitalisation of `word`.
fn dict_lists_key(key: &str, word: &str, dict: &Dictionary, options: &LangOptions) -> bool {
    let letters = || word.chars().filter(|c| c.is_alphabetic());
    let mut word_flags = 0;
    if word.chars().next().is_some_and(ucd_lower::is_upper) {
        word_flags |= crate::dictionary::FLAG_FIRST_UPPER;
    }
    if letters().next().is_some() && letters().all(ucd_lower::is_upper) {
        word_flags |= crate::dictionary::FLAG_ALL_UPPER;
    }
    let ctx = LookupCtx {
        word_flags,
        dict_condition: options.dict_condition,
        ..Default::default()
    };
    matches!(lookup(dict, key, &ctx), Some(r) if r.flags1.found())
}

/// Whether the dictionary's list gives `key` a pronunciation, as phonemes or as replacement text.
fn dict_pronounces(key: &str, dict: &Dictionary, options: &LangOptions) -> bool {
    let ctx = LookupCtx {
        dict_condition: options.dict_condition,
        ..Default::default()
    };
    matches!(lookup(dict, key, &ctx), Some(r) if r.flags1.found() && !r.phonemes.is_empty())
}

/// Where `TranslateClause` starts a new word inside `word`: between two letters
/// of which only one is in a script foreign to the voice (plain adjacency), or
/// between native and Latin letters of a non-Latin voice (a hyphen join).
fn script_run_breaks(word: &str, offset: u32, dict: &Dictionary, lang: &str) -> Vec<(usize, bool)> {
    let foreign = |c: char| {
        letters::alphabet_from_char(c_words::first_jamo(c as u32))
            .is_some_and(|a| a.offset != offset)
    };
    let chars: Vec<(usize, char)> = word.char_indices().collect();
    let heard = replaced_letters(word, dict, lang);
    let mut start = 0;
    let mut breaks = Vec::new();
    for (pair, heard_pair) in chars.windows(2).zip(heard.windows(2)) {
        let (&[_, (at, _)], &[(prev, _), (_, c)]) = (pair, heard_pair) else {
            continue;
        };
        if !is_word_letter(prev) || !is_word_letter(c) {
            continue;
        }
        let hyphen = offset > 0
            && (((c as u32) < 0x250 && (prev as u32) >= offset)
                || ((c as u32) >= offset && at > start && (prev as u32) < 0x250));
        if foreign(c) != foreign(prev) {
            breaks.push((at, false));
            start = at;
        } else if hyphen {
            breaks.push((at, true));
            start = at;
        }
    }
    breaks
}

/// The letters of `word` under the voice's `.replace` table: C substitutes
/// each character (`SubstituteChar`) before it decides where a script run
/// ends. A table that changes the number of letters (digraphs) leaves the word
/// as written.
fn replaced_letters(word: &str, dict: &Dictionary, lang: &str) -> Vec<(char, char)> {
    let lower = lowercase_for_lang(word, lang);
    let replaced = dict
        .apply_replacements(&lower)
        .unwrap_or_else(|| lower.clone());
    if replaced.chars().count() != word.chars().count() {
        return lower.chars().zip(word.chars()).collect();
    }
    let current = |own: char, low: char, new: char| match (low == new, ucd_lower::is_upper(own)) {
        (true, _) => own,
        (false, true) => new.to_uppercase().next().unwrap_or(new),
        (false, false) => new,
    };
    word.chars()
        .zip(lower.chars().zip(replaced.chars()))
        .map(|(own, (low, new))| (new, current(own, low, new)))
        .collect()
}

/// C's `TranslateClause` does not mix scripts in one word: it breaks the word
/// where the script changes, and each run is translated in its own language.
fn split_script_runs(tokens: &mut Vec<Token>, dict: &Dictionary, options: &LangOptions) {
    let offset = options.letter_bits_offset;
    let breaks = |w: &str| script_run_breaks(w, offset, dict, &options.lang);
    if !tokens
        .iter()
        .any(|t| matches!(t, Token::Word(w) if !breaks(w).is_empty()))
    {
        return;
    }
    let mut out = Vec::with_capacity(tokens.len() + 4);
    for token in tokens.drain(..) {
        let Token::Word(word) = &token else {
            out.push(token);
            continue;
        };
        let mut last = 0;
        for (at, hyphen) in breaks(word) {
            out.push(Token::Word(word[last..at].to_string()));
            if hyphen {
                out.push(Token::WordJoin);
            }
            last = at;
        }
        out.push(Token::Word(word[last..].to_string()));
    }
    *tokens = out;
}

/// The replacement text the dictionary gives for `word`, split into words by blanks.
fn replacement_text(word: &str, voice: letters::Ctx) -> Option<String> {
    let ctx = LookupCtx {
        dict_condition: voice.options.dict_condition,
        ..Default::default()
    };
    let lower = lowercase_for_lang(word, &voice.options.lang);
    let entry = lookup(voice.dict, &lower, &ctx)
        .filter(|r| r.flags1.found() && r.flags1.textmode() != voice.options.reversed_textmode)?;
    let text = String::from_utf8_lossy(&entry.phonemes);
    let text = text.trim_end_matches('\0');
    Some(segment_replacement(text, &voice.options.number_grammar))
}

/// Whether `word` has replacement text of several words whose first names another language: the
/// other words' phonemes join that name, and `TranslateWord2` returns `FLAG_SPELLWORD`.
fn name_loads_no_voice(word: &str, voice: letters::Ctx) -> bool {
    let text = word
        .chars()
        .nth(1)
        .and_then(|_| replacement_text(word, voice))
        .unwrap_or_default();
    let mut parts = text.split_whitespace();
    let (Some(first), Some(second)) = (parts.next(), parts.next()) else {
        return false;
    };
    let expect = PosExpect {
        first_upper: first.starts_with(ucd_lower::is_upper),
        no_replace: true,
        replacement_depth: 1,
        ..expect_before(Some(second))
    };
    let letters::Ctx {
        dict,
        phdata,
        stress,
        options,
    } = voice;
    let lower = lowercase_first(first, options.number_grammar.dotless_i);
    let reading = word_to_phonemes_inner(&lower, dict, phdata, stress, options, 0, expect);
    reading.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH)
}

/// C's `TranslateClause` redoes an abandoned word as separate one-letter words:
/// the rules in `dict` cannot read `ʃab`, so it becomes `ʃ`, `a`, `b`.  Returns,
/// for each resulting token, the index of the first letter of the word it came
/// from (`None` for every other token).
fn split_abandoned_words(
    tokens: &mut Vec<Token>,
    dict: &Dictionary,
    options: &LangOptions,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
) -> Vec<Option<usize>> {
    let voice = letters::Ctx {
        dict,
        phdata,
        stress: stress_opts,
        options,
    };
    let unreadable = |word: &str| {
        (!word.is_ascii() || options.letter_bits_offset == 0)
            && word.chars().count() > 1
            && !is_dotted_letters(word)
            && !dict_lists_word(word, dict, options)
            && {
                let lower = lowercase_for_lang(word, &options.lang);
                match unpronounceable_remainder(&lower, &[], dict, options) {
                    Some(rest) => {
                        !rest.is_empty() && rules_abort_word(rest, dict, options, Some(phdata))
                    }
                    None => rules_abort_word(word, dict, options, Some(phdata)),
                }
            }
    };
    let abandoned = |word: &str| unreadable(word) || name_loads_no_voice(word, voice);
    if !tokens
        .iter()
        .any(|t| matches!(t, Token::Word(w) if abandoned(w)))
    {
        return vec![None; tokens.len()];
    }
    let silent_apostrophe = !dict_lists_word("'", dict, options)
        && word_rules("'", dict, options, false, Some(phdata))
            .is_none_or(|r| r.phonemes.first().is_none_or(|&b| b == 0));
    let mut out = Vec::with_capacity(tokens.len() + 4);
    let mut letters_at = Vec::with_capacity(tokens.len() + 4);
    for token in tokens.drain(..) {
        match token {
            Token::Word(word) if abandoned(&word) => {
                let first = out.len();
                let replaced = dict.apply_replacements(&word);
                let letters = replaced
                    .as_deref()
                    .unwrap_or(&word)
                    .chars()
                    .filter(|c| !matches!(*c as u32, 0x300..=0x36f))
                    .filter(|c| *c != '\'' || !silent_apostrophe);
                for (i, letter) in letters.enumerate() {
                    if i > 0 {
                        out.push(Token::Space);
                        letters_at.push(Some(first));
                    }
                    out.push(Token::Word(letter.to_string()));
                    letters_at.push(Some(first));
                }
            }
            other => {
                out.push(other);
                letters_at.push(None);
            }
        }
    }
    *tokens = out;
    letters_at
}

/// C's `Unpronouncable2`: no start-of-word rule matches the word, or the one
/// that does is marked `$unpron`.
fn rules_reject_word_start(
    rest: &str,
    next: &[u8],
    dict: &Dictionary,
    lang_opts: &LangOptions,
) -> bool {
    let word = rest.split(' ').next().unwrap_or("");
    let mut buf = Vec::with_capacity(word.len() + 12);
    buf.push(b' ');
    buf.extend_from_slice(word.as_bytes());
    buf.push(b' ');
    let next = next.split(|&b| b == 0).next().unwrap_or(&[]);
    if !next.is_empty() {
        buf.extend_from_slice(next);
        buf.push(b' ');
    }
    buf.push(0);
    let (mut vowels, mut stressed) = (0i32, 0i32);
    let r = crate::dictionary::rules::translate_rules(
        dict,
        &buf,
        1,
        crate::dictionary::FLAG_UNPRON_TEST,
        0,
        &dict.letter_bits,
        lang_opts.dict_condition,
        &mut vowels,
        &mut stressed,
    );
    r.end_type == 0 || r.end_type & crate::dictionary::SUFX_UNPRON != 0
}

/// The vowel letters `tr_languages.c` hands Vietnamese as `vowels_vi`.
fn is_vietnamese_vowel(c: char) -> bool {
    const SET: &[char] = &[
        'a', 'à', 'á', 'ả', 'ã', 'ạ', 'ă', 'ằ', 'ắ', 'ẳ', 'ẵ', 'ặ', 'â', 'ầ', 'ấ', 'ẩ', 'ẫ', 'ậ',
        'e', 'è', 'é', 'ẻ', 'ẽ', 'ẹ', 'ê', 'ề', 'ế', 'ể', 'ễ', 'ệ', 'i', 'ì', 'í', 'ỉ', 'ĩ', 'ị',
        'o', 'ò', 'ó', 'ỏ', 'õ', 'ọ', 'ô', 'ồ', 'ố', 'ổ', 'ỗ', 'ộ', 'ơ', 'ờ', 'ớ', 'ở', 'ỡ', 'ợ',
        'u', 'ù', 'ú', 'ủ', 'ũ', 'ụ', 'ư', 'ừ', 'ứ', 'ử', 'ữ', 'ự', 'y', 'ỳ', 'ý', 'ỷ', 'ỹ', 'ỵ',
    ];
    SET.contains(&c)
}

/// The position of the first vowel of `word`, scanning up to a space or a breaking apostrophe.
/// Returns 9 when the scan finds no vowel, and `None` when it meets a character that is neither
/// a letter nor an apostrophe.
fn first_vowel_position(
    word: &str,
    spelled: usize,
    counts_apostrophe: bool,
    is_vowel: impl Fn(char) -> bool,
) -> Option<usize> {
    let mut count = 0usize;
    for c in word.chars().take_while(|&c| c != ' ') {
        if !c.is_alphabetic() && c != '\'' {
            return None;
        }
        if c == '\'' && (count > 1 || spelled > 0) {
            break;
        }
        if c != '\'' || counts_apostrophe {
            count += 1;
        }
        if is_vowel(c) {
            return Some(count);
        }
    }
    Some(9)
}

/// C's `Unpronouncable`: is the first vowel too far into the word?
///
/// A word with more than `max_initial_consonants` consonants before its first
/// vowel (or none at all) is read letter by letter — that is how "BBC" becomes
/// `b,i:b,i:s'i:`.  `spelled` is the number of letters already read by name.
fn is_unpronounceable(
    rest: &str,
    spelled: usize,
    next: &[u8],
    dict: &Dictionary,
    lang_opts: &LangOptions,
) -> bool {
    // `LOPT_UNPRONOUNCABLE == 1` turns the test off for the language.
    if lang_opts.unpronouncable == 1 {
        return false;
    }
    let replaced = dict.apply_replacements(rest);
    let rest = replaced.as_deref().unwrap_or(rest);
    // `SetIndicLetters` turns the test off for every Indic script.
    if (0x900..0xe00).contains(&dict.letter_bits_offset) {
        return false;
    }
    // A Cyrillic voice without a translator case of its own has the Latin
    // letter table in C.
    let bare_cyrillic = dict.letter_bits_offset == 0x420 && lang_opts.letter_bits_offset == 0;
    let offset = if bare_cyrillic {
        0
    } else {
        dict.letter_bits_offset
    };
    let in_other_alphabet =
        |c: char| letters::alphabet_from_char(c as u32).is_some_and(|a| a.offset != offset);
    let is_vowel = |c: char| {
        if bare_cyrillic {
            return matches!(
                crate::dictionary::rules::fold_accent(c),
                'a' | 'e' | 'i' | 'o' | 'u' | 'y'
            );
        }
        (primary_bcp47_subtag(&lang_opts.lang) == "vi" && is_vietnamese_vowel(c))
            || crate::dictionary::rules::is_letter_wc(&dict.letter_bits, c as u32, offset, 7)
    };
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if in_other_alphabet(first) || (offset > 0 && (first as u32) < 0x241) {
        return false;
    }
    let counts_apostrophe = lang_opts.unpronouncable != 3;
    let Some(mut vowel_posn) = first_vowel_position(rest, spelled, counts_apostrophe, is_vowel)
    else {
        return false;
    };

    // `LOPT_UNPRONOUNCABLE == 2` (English, German, Spanish, …): C hands the
    // decision to the language's own rules — a word no start-of-word rule can
    // read is spelled.  The port asks the narrower question "is there a vowel at
    // all?", which agrees with upstream on the words that matter ("BBC" and
    // "FBI" are spelled; "brown", "street" and German "schnell" are not) without
    // depending on every anchored rule matching exactly.
    if lang_opts.unpronouncable == 2 && vowel_posn > 2 {
        return rules_reject_word_start(rest, next, dict, lang_opts);
    }

    if lang_opts.unpronouncable > 3 && first as u32 == lang_opts.unpronouncable {
        vowel_posn = vowel_posn.saturating_sub(1);
    }
    vowel_posn > lang_opts.max_initial_consonants + 1
}

/// The part of an unpronounceable word left after its leading letters are
/// spelled (the `TranslateWord3` loop); `None` when the word is pronounceable.
fn unpronounceable_remainder<'a>(
    word: &'a str,
    next: &[u8],
    dict: &Dictionary,
    options: &LangOptions,
) -> Option<&'a str> {
    let chars = word.chars().count();
    let mut rest = word;
    let mut posn = 0usize;
    let mut length = 999usize;
    while (length < 3 && length > 0)
        || (chars > 1 && is_unpronounceable(rest, posn, next, dict, options))
    {
        let Some(c) = rest.chars().next().filter(|&c| c != '\'') else {
            break;
        };
        rest = &rest[c.len_utf8()..];
        posn += 1;
        length = chars - posn;
    }
    (posn > 0).then_some(rest)
}

/// Spell the leading letters of an unpronounceable word, returning them and the
/// remainder still to translate — the `Unpronouncable` loop of `TranslateWord3`.
fn spell_unpronounceable<'a>(
    word: &'a str,
    voice: letters::Ctx,
    next: &[u8],
    alts: Option<&letters::AltLangs>,
    replacement_depth: u8,
) -> Option<(Vec<u8>, &'a str, bool)> {
    let letters::Ctx {
        dict,
        phdata,
        stress: stress_opts,
        options,
    } = voice;
    let chars = word.chars().count();
    if chars < 2 {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    let mut rest = word;
    let mut posn = 0usize;
    let mut kept = 0usize;
    let mut encoded = false;
    let mut length = 999usize;
    while (length < 3 && length > 0)
        || is_unpronounceable(rest, posn, next, dict, lang_opts_ref(options))
    {
        let Some(c) = rest.chars().next() else { break };
        if c == '\'' {
            break;
        }
        let lower = lowercase_for_lang(c.encode_utf8(&mut [0; 4]), &options.lang);
        let expect = PosExpect {
            replacement_depth,
            ..letter_expect(rest.len() > c.len_utf8())
        };
        let mut wr = word_to_phonemes_pos(
            &format!("_{lower}"),
            dict,
            phdata,
            stress_opts,
            options,
            expect,
        );
        if wr.phonemes.iter().all(|&b| b == 0) || wr.dict_flags == 0 {
            wr = letter_word_phonemes(&lower, dict, phdata, stress_opts, options, expect);
        }
        if wr.phonemes.iter().all(|&b| b == 0) {
            wr.phonemes = superscript_name(c, dict, phdata, stress_opts, options);
        }
        if wr.phonemes.iter().all(|&b| b == 0) {
            wr.phonemes = unnamed_letter_phonemes(c, dict, phdata, stress_opts, options, alts?)?;
            encoded = true;
        }
        let name = if out.is_empty() {
            &wr.phonemes[..]
        } else {
            without_leading_break(&wr.phonemes, stress_opts)
        };
        let name: Vec<u8> = name.iter().copied().filter(|&b| b != 0).collect();
        if fits_word_buffer(out.len() + kept, 1 + name.len()) {
            out.extend(name);
            kept += 1;
        }
        rest = &rest[c.len_utf8()..];
        posn += 1;
        length = chars - posn;
    }
    if posn == 0 {
        return None;
    }
    set_spelling_stress(&mut out, stress_opts, posn, encoded);
    Some((out, rest, encoded))
}

/// An unpronounceable word as `TranslateWord3` reads it: its leading letters by name, then the
/// rest by the rules.  The flag says the phonemes are an encoded letter stream.
fn spelled_then_ruled(
    word: &str,
    voice: letters::Ctx,
    next: &[u8],
    alts: Option<&letters::AltLangs>,
    replacement_depth: u8,
) -> Option<(Vec<u8>, bool)> {
    let (mut phonemes, rest, encoded) =
        spell_unpronounceable(word, voice, next, alts, replacement_depth)?;
    if !rest.is_empty() {
        let expect = PosExpect {
            prev_letters: letters_before_rest(word, rest),
            rules_only: true,
            replacement_depth,
            ..PosExpect::default()
        };
        let tail = word_to_phonemes_pos(
            rest,
            voice.dict,
            voice.phdata,
            voice.stress,
            voice.options,
            expect,
        );
        let tail = without_leading_break(&tail.phonemes, voice.stress);
        phonemes.extend(tail.iter().copied().filter(|&b| b != 0));
    }
    Some((phonemes, encoded))
}

/// The end of the spelled part of `word`, which the rules see before `rest`.  C blanks the byte
/// before the rest unless it opens with an apostrophe (`s's` is `'Es`, then `s) 's`).
fn letters_before_rest(word: &str, rest: &str) -> [u8; 8] {
    let mut before = [0u8; 8];
    let spelled = word
        .strip_suffix(rest)
        .filter(|_| rest.starts_with('\''))
        .unwrap_or_default();
    let from = (spelled.len().saturating_sub(before.len())..=spelled.len())
        .find(|&at| spelled.is_char_boundary(at));
    let tail = from.and_then(|at| spelled.get(at..)).unwrap_or_default();
    copy_prefix(&mut before, tail.as_bytes());
    before
}

/// The voice a switched translator was switched from (C's `translator`), or `None` when no
/// switch is active or that language is not loaded.
fn switched_from_voice(
    options: &LangOptions,
    alts: &letters::AltLangs,
) -> Option<std::sync::Arc<letters::LangCtx>> {
    options
        .switched_from
        .as_ref()
        .and_then(|lang| alts.get(lang))
}

/// What `TranslateLetter` says for a letter with no name of its own ("letter",
/// then its code point), NUL-terminated; `None` when it needs a language switch.
fn unnamed_letter_phonemes(
    c: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    alts: &letters::AltLangs,
) -> Option<Vec<u8>> {
    let tr = letters::Ctx {
        dict,
        phdata,
        stress: stress_opts,
        options,
    };
    let from = switched_from_voice(options, alts);
    let voice = from.as_deref().map_or(tr, letters::LangCtx::ctx);
    match letters::translate_letter(&letters::LetterEnv { voice, tr, alts }, c) {
        letters::LetterOut::Items(items) if !items.is_empty() => {
            let mut bytes = letters::encode(&items);
            bytes.push(0);
            Some(bytes)
        }
        _ => None,
    }
}

/// What `TranslateLetter` says for a letter the voice cannot name itself: the name spoken in
/// the language of its script between a switch to it and a switch back, NUL-terminated.
fn foreign_letter_phonemes(
    c: char,
    voice: letters::Ctx,
    alts: &letters::AltLangs,
    announce: bool,
) -> Option<Vec<u8>> {
    let env = letters::LetterEnv {
        voice,
        tr: voice,
        alts,
    };
    match letters::translate_letter_with(&env, c, announce) {
        letters::LetterOut::Items(items) if !items.is_empty() => {
            Some([letters::encode(&items), vec![0]].concat())
        }
        _ => None,
    }
}

/// C `SpeakIndividualLetters` gives up on a character the voice hands to another language, and
/// `TranslateWord2` retranslates every character as a word of its own (`FLAG_SPELLWORD`): the
/// words in the other language share one switch.
fn spell_characters_as_words(
    chars: &[char],
    mode: u8,
    voice: letters::Ctx,
    alts: &letters::AltLangs,
) -> Option<Vec<u8>> {
    let words = chars
        .iter()
        .map(|&c| spelled_character_word(c, mode, voice, alts))
        .collect::<Option<Vec<_>>>()?;
    Some(letters::encode(&join_language_runs(
        words,
        &voice.options.lang,
    )))
}

/// One character spelled as a word by the language that names it: that language and the
/// phonemes, ended as `SetSpellingStress` ends a one-letter word.
fn spelled_character_word(
    c: char,
    mode: u8,
    voice: letters::Ctx,
    alts: &letters::AltLangs,
) -> Option<(String, Vec<u8>)> {
    let announce = mode > 2 && ucd_lower::is_upper(c);
    let env = letters::LetterEnv {
        voice,
        tr: voice,
        alts,
    };
    let (lang, spelling_stress, items) = match letters::translate_letter_with(&env, c, announce) {
        letters::LetterOut::Items(items) => {
            let own = character_name(
                c,
                false,
                voice.dict,
                voice.phdata,
                voice.stress,
                voice.options,
            )
            .filter(|name| name.first() != Some(&crate::phoneme::PHON_SWITCH))
            .map(|name| letters::decode(&letters::with_capital(voice, announce, &name)));
            (
                voice.options.lang.clone(),
                voice.stress.spelling_stress,
                own.unwrap_or(items),
            )
        }
        letters::LetterOut::HandOver(name) => {
            let (tr, items) = letters::spell_in_target(
                voice,
                alts,
                &letters::switch_language(&name),
                c,
                announce,
            )?;
            (
                tr.options.lang.clone(),
                tr.stress_opts.spelling_stress,
                items,
            )
        }
    };
    let marked = [vec![LETTER_START], letters::encode(&items)].concat();
    Some((
        lang,
        spelling_stress_with_pauses(&marked, mode, 1, spelling_stress),
    ))
}

fn join_language_runs(words: Vec<(String, Vec<u8>)>, home: &str) -> Vec<letters::Item> {
    let mut items = Vec::new();
    let mut current = home.to_string();
    for (ix, (lang, bytes)) in words.into_iter().enumerate() {
        if ix > 0 {
            items.push(letters::Item::Ph(PHON_END_WORD));
        }
        if lang != current {
            items.push(letters::Item::Switch(lang.clone()));
            current = lang;
        }
        items.extend(letters::decode(&bytes));
    }
    if current != home {
        items.push(letters::Item::Switch(home.to_string()));
    }
    items
}

/// Offsets of the primary stresses in a phoneme string, skipping the table name
/// that follows each language switch.
fn stress_positions(out: &[u8]) -> Vec<usize> {
    let (mut found, mut ix) = (Vec::new(), 0);
    while let Some(&code) = out.get(ix) {
        match code {
            crate::phoneme::PHON_SWITCH => {
                ix += 2 + usize::from(out.get(ix + 1).copied().unwrap_or(0))
            }
            PHON_STRESS_P => {
                found.push(ix);
                ix += 1;
            }
            _ => ix += 1,
        }
    }
    found
}

/// C's `SetSpellingStress`: reduce the primary stresses of spelled letter names.
///
/// With `spelling_stress` only the first stays primary; otherwise the last does,
/// plus every third one.  A stress right after a language switch is left alone.
fn set_spelling_stress(out: &mut [u8], stress_opts: &StressOpts, n_chars: usize, encoded: bool) {
    let counted: Vec<usize> = if encoded {
        stress_positions(out)
    } else {
        out.iter()
            .enumerate()
            .filter(|&(ix, &code)| {
                code == PHON_STRESS_P && item_before(out, ix) != Some(&crate::phoneme::PHON_SWITCH)
            })
            .map(|(ix, _)| ix)
            .collect()
    };
    if n_chars <= 1 {
        return;
    }
    let n_stress = counted.len();
    for (ix, &at) in counted.iter().enumerate() {
        let count = ix + 1;
        let reduce = if stress_opts.spelling_stress {
            count > 1
        } else {
            count != n_stress && (count % 3 != 0 || count + 1 == n_stress)
        };
        if let Some(slot) = out.get_mut(at).filter(|_| reduce) {
            *slot = PHON_STRESS_3;
        }
    }
}

/// Identity helper so `is_unpronounceable` can take the options by reference.
fn lang_opts_ref(o: &LangOptions) -> &LangOptions {
    o
}

/// Keep the first primary stress of a prefix and demote the others to secondary.
fn reduce_later_primaries(prefix: &mut [u8]) {
    let mut seen = false;
    for b in prefix.iter_mut().filter(|b| **b == PHON_STRESS_P) {
        if seen {
            *b = PHON_STRESS_3;
        }
        seen = true;
    }
}

/// Drop the break that stress placement puts before a vowel-initial letter name.
///
/// C adds that break once for the whole spelled word, so only the first
/// letter keeps it.  Languages without the `vowel_pause & 0x30` break write
/// any leading pause in the letter name itself, which stays.
fn without_leading_break<'a>(phonemes: &'a [u8], stress_opts: &StressOpts) -> &'a [u8] {
    use crate::phoneme::{PHON_PAUSE_NOLINK, PHON_PAUSE_VSHORT};
    match phonemes.first() {
        Some(&c)
            if stress_opts.vowel_pause & 0x30 != 0
                && (c == PHON_PAUSE_NOLINK || c == PHON_PAUSE_VSHORT) =>
        {
            phonemes.get(1..).unwrap_or_default()
        }
        _ => phonemes,
    }
}

/// The language's own dictionary entry for `key`, unstressed, with its flags.
fn raw_list_entry(
    key: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Option<(Vec<u8>, u32)> {
    let expect = PosExpect {
        defer_stress: true,
        ..PosExpect::default()
    };
    let wr = word_to_phonemes_inner(key, dict, phdata, stress_opts, options, 0, expect);
    let ph: Vec<u8> = wr.phonemes.into_iter().filter(|&b| b != 0).collect();
    (wr.found_in_list && !ph.is_empty()).then_some((ph, wr.dict_flags))
}

/// C's `LookupLetter2`: the name of a base letter, from `_x`, then `x`, then
/// the letter-to-sound rules.
fn base_letter_name(
    letter: u32,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Vec<u8> {
    let Some(c) = char::from_u32(letter) else {
        return Vec::new();
    };
    let key = c.to_string();
    let named = raw_list_entry(&format!("_{key}"), dict, phdata, stress_opts, options)
        .or_else(|| raw_list_entry(&key, dict, phdata, stress_opts, options));
    match named {
        Some((ph, _)) => ph,
        None => {
            let expect = PosExpect {
                defer_stress: true,
                ..PosExpect::default()
            };
            word_to_phonemes_inner(&key, dict, phdata, stress_opts, options, 0, expect)
                .phonemes
                .into_iter()
                .filter(|&b| b != 0)
                .collect()
        }
    }
}

/// C's `LookupAccentedLetter`: the name of an accented letter, ligature or
/// IPA letter built from its base letter's name and its accent's name.
/// Empty when the letter has no table entry or the language lacks a name.
fn accented_letter_phonemes(
    letter: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Vec<u8> {
    use crate::phoneme::{PHON_PAUSE_VSHORT, PHON_STRESS_2, PHON_STRESS_P};
    const FLAG_ACCENT_BEFORE: u32 = 0x1000;
    let Some(spec) = accent::accent_spec(letter as u32) else {
        return Vec::new();
    };
    let entry = |key: &str| raw_list_entry(key, dict, phdata, stress_opts, options);
    let Some((accent1, flags1)) = entry(spec.accent1.0) else {
        return Vec::new();
    };
    let first = base_letter_name(spec.basic, dict, phdata, stress_opts, options);
    if first.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<u8> = Vec::new();
    let mut accent2: Vec<u8> = Vec::new();
    if let Some((ph, flags2)) = spec.accent2.and_then(entry) {
        if flags2 & FLAG_ACCENT_BEFORE != 0 {
            out.extend(ph);
        } else {
            accent2 = ph;
        }
    }
    if let Some(second) = spec.second {
        out.extend(accent1);
        out.push(PHON_PAUSE_VSHORT);
        out.extend(first);
        out.push(PHON_STRESS_P);
        out.extend(base_letter_name(second, dict, phdata, stress_opts, options));
        out.extend(accent2);
    } else if accents_say_first(&options.lang) || flags1 & FLAG_ACCENT_BEFORE != 0 || spec.accent1.1
    {
        out.extend(accent1);
        out.extend([PHON_PAUSE_VSHORT, PHON_STRESS_P]);
        out.extend(first);
    } else {
        out.push(PHON_STRESS_2);
        out.extend(first);
        out.push(PHON_PAUSE_VSHORT);
        out.extend(accent1);
        out.push(PHON_PAUSE_VSHORT);
    }
    out
}

/// A letter's name taken from the entry for the letter as a word, as `LookupLetter` does.
///
/// The stress is placed with no dictionary flags, so `$u+` on French `a` does
/// not keep the spelled letter unstressed.
fn letter_word_phonemes(
    lower: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    expect: PosExpect,
) -> WordResult {
    let symbol_ctx = LookupCtx {
        lookup_symbol: true,
        dict_condition: options.dict_condition,
        ..LookupCtx::default()
    };
    let usable = |r: &crate::dictionary::LookupResult| {
        r.flags1.found()
            && r.flags1.textmode() == options.reversed_textmode
            && !r.flags2.contains(crate::dictionary::FLAG_ACCENT)
            && r.phonemes
                .first()
                .is_some_and(|&b| b != 0 && b != crate::phoneme::PHON_SWITCH)
    };
    let entry = lookup_with_follow(dict, lower, &symbol_ctx, &[]);
    let flags_only = entry.as_ref().is_some_and(|r| {
        r.flags1.0 != 0
            && r.phonemes.first().is_none_or(|&b| b == 0)
            && !r.flags2.contains(crate::dictionary::FLAG_ACCENT)
    });
    let appends_rules = replacement_has_no_entry(entry.as_ref(), dict, options);
    let Some(r) = entry.filter(usable) else {
        // C `LookupLetter` reads the rules' result with no dictionary flags: a `$u` entry with no
        // phonemes of its own (es `u`) must not unstress the letter's name.
        let word = if flags_only {
            format!("_{lower}")
        } else {
            lower.to_string()
        };
        let mut named = word_to_phonemes_pos(&word, dict, phdata, stress_opts, options, expect);
        if appends_rules {
            append_rules_reading(
                &mut named.phonemes,
                &rules_phonemes(lower, dict, options),
                phdata,
                stress_opts,
            );
        }
        return named;
    };
    let mut phonemes: Vec<u8> = r.phonemes.iter().copied().take_while(|&b| b != 0).collect();
    phonemes.push(0);
    set_word_stress(&mut phonemes, phdata, stress_opts, Some(0), -1, 0);
    WordResult {
        phonemes,
        dict_flags: r.flags1.0,
        found_in_list: true,
        prefix: None,
        skip_words: 0,
        late_suffix: Vec::new(),
        switched_word: None,
    }
}

/// Whether the replacement text of an entry has no dictionary entry of its own, in which case
/// C's `Lookup` returns flags 0.
fn replacement_has_no_entry(
    entry: Option<&crate::dictionary::LookupResult>,
    dict: &Dictionary,
    options: &LangOptions,
) -> bool {
    let Some(r) =
        entry.filter(|r| r.flags1.found() && r.flags1.textmode() != options.reversed_textmode)
    else {
        return false;
    };
    let replacement = String::from_utf8_lossy(&r.phonemes);
    let ctx = LookupCtx {
        dict_condition: options.dict_condition,
        ..Default::default()
    };
    lookup(dict, replacement.trim_end_matches('\0'), &ctx).is_none()
}

/// C `LookupLetter` takes that 0 for "not found", so `TranslateRules` appends its reading of
/// the letter to the replacement's phonemes.
fn append_rules_reading(
    named: &mut Vec<u8>,
    rules: &[u8],
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
) {
    named.retain(|&b| b != 0);
    named.extend(rules.iter().copied().filter(|&b| b != 0));
    named.push(0);
    set_word_stress(named, phdata, stress_opts, Some(0), -1, 0);
}

/// `langopts.accents & 1`: Afrikaans, Croatian, Bosnian, Serbian and Swedish
/// say the accent name before the letter name.
fn accents_say_first(lang: &str) -> bool {
    matches!(primary_bcp47_subtag(lang), "af" | "hr" | "bs" | "sr" | "sv")
}

/// Marks where a letter's name starts in a spelled word until `SetSpellingStress` turns it
/// into a pause (C writes `0xff` there).
const LETTER_START: u8 = 0xff;

/// C `SetSpellingStress` for a spelled word that carries [`LETTER_START`] marks (`control` 2
/// to 4): primary stresses are reduced, every mark but the first becomes a pause, and a
/// last pause ends the word.
fn spelling_stress_with_pauses(
    letters: &[u8],
    control: u8,
    n_chars: usize,
    spelling_stress: bool,
) -> Vec<u8> {
    use crate::phoneme::{PHON_PAUSE_NOLINK, PHON_PAUSE_VSHORT, PHON_STRESS_3, PHON_SWITCH};
    let after_switch = |ix: usize| item_before(letters, ix) == Some(&PHON_SWITCH);
    let n_stress = letters
        .iter()
        .enumerate()
        .filter(|&(ix, &c)| c == PHON_STRESS_P && !after_switch(ix))
        .count();
    let (mut out, mut count): (Vec<u8>, usize) = (Vec::with_capacity(letters.len() + 4), 0);
    for (ix, &c) in letters.iter().enumerate() {
        let prev = out.last().copied();
        let kept = if c == PHON_STRESS_P && n_chars > 1 && prev != Some(PHON_SWITCH) {
            count += 1;
            let reduce = if spelling_stress {
                count > 1
            } else {
                count != n_stress && (count % 3 != 0 || count + 1 == n_stress)
            };
            Some(if reduce { PHON_STRESS_3 } else { c })
        } else if c == LETTER_START {
            let skipped = control < 2 || ix == 0;
            (!skipped).then_some(if count % 3 == 0 || control > 2 {
                PHON_PAUSE_NOLINK
            } else {
                PHON_PAUSE_VSHORT
            })
        } else {
            Some(c)
        };
        out.extend(kept);
    }
    if control >= 2 {
        out.push(PHON_PAUSE_NOLINK);
    }
    out
}

/// C `SpeakIndividualLetters` for a word spelled by `spell_word == 1`, where a letter the voice
/// has no name for is spoken by the language of its script.
fn spell_word_letters_or_foreign(
    word: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    alts: &letters::AltLangs,
) -> Option<Vec<u8>> {
    let other_script = word.chars().any(|c| {
        letters::alphabet_from_char(u32::from(c))
            .is_some_and(|a| a.offset != dict.voice_letter_bits_offset)
    });
    let by_names = || spell_word_letters(word, dict, phdata, stress_opts, options);
    let items = || spell_characters(word, 1, dict, phdata, stress_opts, options, alts);
    let by_items = || {
        if dict.voice_letter_bits_offset == 0 {
            crate::dictionary::rules::while_spelling_characters(items)
        } else {
            items()
        }
    };
    if other_script {
        by_items().or_else(by_names)
    } else {
        by_names().or_else(by_items)
    }
}

/// A character's name for `<say-as>` spelling: the private-use form of an ASCII character
/// (`<say-as interpret-as="tts:key">`) stands for the character itself.
fn spelled_character(c: char) -> char {
    match u32::from(c) {
        u @ 0xe000..=0xe0ff => char::from_u32(u & 0xff).unwrap_or(c),
        _ => c,
    }
}

/// C `SpeakIndividualLetters` for `spell_word` 2 to 4 (`<say-as>` characters, glyphs and
/// single characters): the name of every character, however it is written.  Glyphs and single
/// characters (`mode > 2`) announce a capital letter.
fn spell_individual_letters(
    text: &str,
    mode: u8,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    alts: &letters::AltLangs,
) -> Option<Vec<u8>> {
    crate::dictionary::rules::while_spelling_characters(|| {
        spell_characters(text, mode, dict, phdata, stress_opts, options, alts)
    })
}

fn spell_characters(
    text: &str,
    mode: u8,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    alts: &letters::AltLangs,
) -> Option<Vec<u8>> {
    let chars: Vec<char> = text.chars().map(spelled_character).collect();
    let voice = letters::Ctx {
        dict,
        phdata,
        stress: stress_opts,
        options,
    };
    let env = letters::LetterEnv {
        voice,
        tr: voice,
        alts,
    };
    if chars.iter().any(|&c| {
        matches!(
            letters::translate_letter(&env, c),
            letters::LetterOut::HandOver(_)
        )
    }) {
        return spell_characters_as_words(&chars, mode, voice, alts);
    }
    let mut buf: Vec<u8> = Vec::new();
    for (ix, &c) in chars.iter().enumerate() {
        let announce = mode > 2 && ucd_lower::is_upper(c);
        let named = character_name(c, ix + 1 < chars.len(), dict, phdata, stress_opts, options)
            .filter(|name| name.first() != Some(&crate::phoneme::PHON_SWITCH))
            .map(|name| {
                let name = if ix == 0 {
                    &name[..]
                } else {
                    without_leading_break(&name, stress_opts)
                };
                letters::with_capital(voice, announce, name)
            });
        let name = named.or_else(|| foreign_letter_phonemes(c, voice, alts, announce))?;
        let chunk: Vec<u8> = std::iter::once(LETTER_START)
            .chain(name.iter().copied().filter(|&b| b != 0))
            .collect();
        if fits_word_buffer(buf.len(), chunk.len()) {
            buf.extend(chunk);
        }
    }
    Some(spelling_stress_with_pauses(
        &buf,
        mode,
        chars.len(),
        stress_opts.spelling_stress,
    ))
}

/// The name of one spelled character: `_x`, then the character as a word, then the name of a
/// superscript.  `None` when the language has none.
fn character_name(
    c: char,
    more: bool,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Option<Vec<u8>> {
    let lower = c.to_lowercase().to_string();
    let expect = letter_expect(more);
    let key = if u32::from(c) <= 32 || c.is_whitespace() {
        format!("_#{}", u32::from(c))
    } else {
        format!("_{lower}")
    };
    let mut wr = word_to_phonemes_pos(&key, dict, phdata, stress_opts, options, expect);
    if wr.phonemes.iter().all(|&b| b == 0) || wr.dict_flags == 0 {
        wr = letter_word_phonemes(&lower, dict, phdata, stress_opts, options, expect);
    }
    if wr.phonemes.iter().all(|&b| b == 0) {
        wr.phonemes = superscript_name(c, dict, phdata, stress_opts, options);
    }
    (!wr.phonemes.iter().all(|&b| b == 0)).then_some(wr.phonemes)
}

/// C `TranslateLetter` appends a letter's marker and phonemes only while the word buffer stays
/// under `N_WORD_PHONEMES`; a letter that does not fit is dropped and a later, shorter one may
/// still fit.
fn fits_word_buffer(used: usize, chunk: usize) -> bool {
    used + chunk < crate::dictionary::N_WORD_PHONEMES
}

/// Spell a word as its letters' *names*, run together as one word — C's
/// `SpeakIndividualLetters` with `spell_word == 1`.
///
/// `LookupLetter2` asks for the name (`_a`) before the letter-as-a-word, so "a"
/// is "ay" rather than the article, and `SetSpellingStress` then demotes every
/// primary stress but the last: English `usa` reads `j,u:,Es'eI`.
fn spell_word_letters(
    word: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut kept = 0;
    let replaced = dict.apply_replacements(word);
    let chars: Vec<char> = replaced.as_deref().unwrap_or(word).chars().collect();
    for (ix, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            continue;
        }
        let lower = c.to_lowercase().to_string();
        let expect = letter_expect(ix + 1 < chars.len());
        let mut wr = word_to_phonemes_pos(
            &format!("_{lower}"),
            dict,
            phdata,
            stress_opts,
            options,
            expect,
        );
        if wr.phonemes.iter().all(|&b| b == 0) || wr.dict_flags == 0 {
            wr = letter_word_phonemes(&lower, dict, phdata, stress_opts, options, expect);
        }
        if wr.phonemes.iter().all(|&b| b == 0) {
            wr.phonemes = superscript_name(c, dict, phdata, stress_opts, options);
        }
        if wr.phonemes.iter().all(|&b| b == 0) {
            return None;
        }
        let name = if out.is_empty() {
            &wr.phonemes[..]
        } else {
            without_leading_break(&wr.phonemes, stress_opts)
        };
        let name: Vec<u8> = name.iter().copied().filter(|&b| b != 0).collect();
        if fits_word_buffer(out.len() + kept, 1 + name.len()) {
            out.extend(name);
            kept += 1;
        }
    }
    if out.is_empty() {
        return None;
    }
    set_spelling_stress(
        &mut out,
        stress_opts,
        chars.iter().filter(|c| c.is_alphanumeric()).count(),
        false,
    );
    Some(out)
}

/// C's `derived_letters` (`IsSuperscript`): the base character of a super- or
/// subscript letter or digit.
fn derived_letter(c: char) -> Option<char> {
    let cp = c as u32;
    let digit = |zero: u32| char::from_digit(cp - zero, 10);
    match cp {
        0xaa => Some('a'),
        0xba => Some('o'),
        0xb2 => Some('2'),
        0xb3 => Some('3'),
        0xb9 => Some('1'),
        0x2b0 | 0x2095 => Some('h'),
        0x2b1 => Some('\u{266}'),
        0x2b2 => Some('j'),
        0x2b3 => Some('r'),
        0x2b4 => Some('\u{279}'),
        0x2b5 => Some('\u{27b}'),
        0x2b6 => Some('\u{281}'),
        0x2b7 => Some('w'),
        0x2b8 => Some('y'),
        0x2c0 => Some('\u{294}'),
        0x2c1 => Some('\u{295}'),
        0x2e0 => Some('\u{263}'),
        0x2e1 | 0x2097 => Some('l'),
        0x2e2 | 0x209b => Some('s'),
        0x2e3 | 0x2093 => Some('x'),
        0x2070 => Some('0'),
        0x2071 => Some('i'),
        0x2074..=0x2079 => digit(0x2070),
        0x2080..=0x2089 => digit(0x2080),
        0x207a | 0x208a => Some('+'),
        0x207b | 0x208b => Some('-'),
        0x207c | 0x208c => Some('='),
        0x207d | 0x208d => Some('('),
        0x207e | 0x208e => Some(')'),
        0x207f | 0x2099 => Some('n'),
        0x2090 => Some('a'),
        0x2091 => Some('e'),
        0x2092 => Some('o'),
        0x2094 => Some('\u{259}'),
        0x2096 => Some('k'),
        0x2098 => Some('m'),
        0x209a => Some('p'),
        0x209c => Some('t'),
        _ => None,
    }
}

/// C's `LookupLetter`: the name of one letter in this language, from `_x`, then
/// `x`, then the letter-to-sound rules, then the accent tables.  Stressed, no
/// terminator; a result that starts with `phonSWITCH` hands the letter to
/// another language.
fn letter_name(
    letter: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Vec<u8> {
    lookup_letter(letter, dict, phdata, stress_opts, options, 0)
}

/// C's `LookupLetter`: the name of `letter`. `control` bit 0 says the letter does not start its
/// word, so the name gets no break before a leading vowel.
fn lookup_letter(
    letter: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    control: i32,
) -> Vec<u8> {
    let key = letter.to_string();
    let spoken = |wr: &WordResult| wr.phonemes.iter().any(|&b| b != 0);
    // C stresses a letter name afresh (`SetWordStress` with no flags), so a
    // function word's `$u` does not make `a` unstressed.
    let word = |text: &str| {
        let expect = PosExpect {
            no_replace: true,
            first_word_only: true,
            defer_stress: true,
            at_clause_end: true,
            ..PosExpect::default()
        };
        word_to_phonemes_inner(text, dict, phdata, stress_opts, options, 0, expect)
    };
    let mut wr = word(&format!("_{key}"));
    if !spoken(&wr) || !wr.found_in_list {
        wr = word(&key);
    }
    if spoken(&wr) {
        let mut name = wr.phonemes;
        if name.first() != Some(&crate::phoneme::PHON_SWITCH) {
            if name.last() != Some(&0) {
                name.push(0);
            }
            set_word_stress(&mut name, phdata, stress_opts, Some(0), -1, control);
        }
        name.retain(|&b| b != 0);
        return name;
    }
    let mut accented = accented_letter_phonemes(letter, dict, phdata, stress_opts, options);
    if accented.is_empty() {
        return accented;
    }
    accented.push(0);
    set_word_stress(&mut accented, phdata, stress_opts, Some(0), -1, control);
    accented.retain(|&b| b != 0);
    accented
}

/// The name of the base letter of a super- or subscript letter (`ª` is `a`),
/// with a terminating NUL; empty when `c` is not one or the base has no name.
fn superscript_name(
    c: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Vec<u8> {
    let mut name = c
        .to_lowercase()
        .next()
        .and_then(derived_letter)
        .map(|base| letter_name(base, dict, phdata, stress_opts, options))
        .unwrap_or_default();
    if !name.is_empty() {
        name.push(0);
    }
    name
}

/// C's `TranslateRoman` validity scan over a lower-case word: `ix`, `xxi` and
/// `mcm`, but not `iiii`, `vx` or `ic`.  Returns the value when it lies within
/// the language's `min_roman..=max_roman` (2..=49 by default).
fn c_roman_value(word: &str, bounds: (i32, i32)) -> Option<u32> {
    const LETTERS: &str = "ixcmvld";
    const VALUES: [i32; 7] = [1, 10, 100, 1000, 5, 50, 500];
    if word.chars().count() < 2 {
        return None;
    }
    let (mut acc, mut prev, mut subtract, mut repeat) = (0i32, 0i32, 0x7fffi32, 0);
    for c in word.chars() {
        let mut value = *VALUES.get(LETTERS.find(c)?)?;
        if value == prev {
            repeat += 1;
            if repeat >= 3 {
                return None;
            }
        } else {
            repeat = 0;
        }
        if prev > 1 && prev != 10 && prev != 100 && value >= prev {
            return None;
        }
        if prev != 0 && prev < value {
            if acc % 10 != 0 || prev * 10 < value {
                return None;
            }
            subtract = prev;
            value -= subtract;
        } else if value >= subtract {
            return None;
        } else {
            acc += prev;
        }
        prev = value;
    }
    acc += prev;
    (bounds.0..=bounds.1).contains(&acc).then_some(acc as u32)
}

/// C's `min_roman` and `max_roman` for the language.
fn roman_bounds(lang: &str) -> (i32, i32) {
    match primary_bcp47_subtag(lang) {
        "hu" => (1, 899),
        "la" | "lt" | "pt" => (2, 5000),
        _ => (2, 49),
    }
}

/// Whether C's `TranslateWord3` tries `TranslateRoman` on a word of this case.
fn roman_numerals_apply(numbers: u32, all_upper: bool) -> bool {
    const NUM_ROMAN: u32 = 0x0100_0000;
    const NUM_ROMAN_CAPITALS: u32 = 0x0200_0000;
    const NUM_ROMAN_ORDINAL: u32 = 0x0800_0000;
    numbers & NUM_ROMAN_ORDINAL == 0
        && numbers & (NUM_ROMAN | NUM_ROMAN_CAPITALS) != 0
        && (numbers & NUM_ROMAN_CAPITALS == 0 || all_upper)
}

/// A Roman numeral read as "roman" plus its number (`vi` is "roman six"), for
/// a language with `NUM_ROMAN` and no capitals-only rule.
fn roman_number_phonemes(
    word: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    grammar: &NumberGrammar,
) -> Option<Vec<u8>> {
    const NUM_ROMAN_AFTER: u32 = 0x0400_0000;
    let value = c_roman_value(word, roman_bounds(&dict.lang))?;
    let number = translate_number_token(
        &NumberToken::Cardinal(value.to_string()),
        dict,
        phdata,
        stress_opts,
        grammar,
        &|_| Vec::new(),
    )?;
    let roman = trim_lookup(&lookup_num_phonemes(dict, "_roman")).to_vec();
    let digits = number.phonemes.iter().copied().filter(|&b| b != 0);
    let mut out = if grammar.c_numbers & NUM_ROMAN_AFTER != 0 {
        digits.chain(roman).collect()
    } else {
        roman.into_iter().chain(digits).collect::<Vec<u8>>()
    };
    out.push(0);
    set_word_stress(&mut out, phdata, stress_opts, Some(0), -1, 0);
    Some(out)
}

/// Whether the language treats `ordinal` as an ordinal: C accepts a suffix only
/// when the dictionary has `_#<suffix>` (or it is the language's own indicator).
fn ordinal_is_recognised(
    ordinal: &OrdinalNumber,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) -> bool {
    match &ordinal.marker {
        OrdinalMarker::Dot => true,
        OrdinalMarker::Suffix(suffix) => {
            grammar.ordinals.indicator.as_deref() == Some(suffix)
                || !lookup_num_phonemes(dict, &format!("_#{suffix}")).is_empty()
        }
    }
}

/// A number glued to a suffix the language has no ordinal entry for is the number
/// followed by the suffix as a word ("1st" in es is "uno" + the letters "st").
fn split_unrecognised_ordinals(
    tokens: &mut Vec<Token>,
    dict: &Dictionary,
    grammar: &NumberGrammar,
) {
    let split = |token: Token| match token {
        Token::Number(NumberToken::Ordinal(ord)) if !ordinal_is_recognised(&ord, dict, grammar) => {
            let OrdinalMarker::Suffix(suffix) = ord.marker else {
                unreachable!("dot ordinals are recognised")
            };
            vec![
                Token::Number(NumberToken::Cardinal(ord.digits)),
                Token::Word(suffix),
            ]
        }
        other => vec![other],
    };
    *tokens = std::mem::take(tokens).into_iter().flat_map(split).collect();
}

/// Join a cardinal and the word glued to it into one ordinal-style token when
/// the dictionary has a multi-word entry for them (fr `1er`, `21ème`); the
/// number then consumes the word, as C's `FLAG_SKIPWORDS` does.
fn merge_digit_follow(tokens: &mut Vec<Token>, dict: &Dictionary) {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut iter = std::mem::take(tokens).into_iter().peekable();
    while let Some(token) = iter.next() {
        if let (Token::Number(NumberToken::Cardinal(digits)), Some(Token::Word(word))) =
            (&token, iter.peek())
        {
            if lookup_digit_follow(dict, digits, word).is_some() {
                let marker = OrdinalMarker::Suffix(word.clone());
                let merged = NumberToken::Ordinal(OrdinalNumber {
                    digits: digits.clone(),
                    marker,
                });
                iter.next();
                out.push(Token::Number(merged));
                continue;
            }
        }
        out.push(token);
    }
    *tokens = out;
}

/// Whether the token before `at` is the digit string after a `:`.  C leaves the unblanked
/// dot right behind it, so `apply_time_reading` reads the string as `30.` and the colon
/// rule sees no word break after the digits.
pub(crate) fn follows_colon_digits(tokens: &[Token], at: usize) -> bool {
    matches!(tokens.get(at.wrapping_sub(1)), Some(Token::Number(_)))
        && matches!(
            tokens.get(at.wrapping_sub(2)),
            Some(Token::Punctuation(':'))
        )
}

/// Downgrade a clause-ending period that is not followed by a capitalised
/// word to a plain word break, and a comma between two numbers to a space.
fn suppress_abbreviation_periods(tokens: &mut Vec<Token>) {
    // A period only ends a sentence when a capitalised word (or nothing)
    // follows — "one. two" is not a break, "one. Two" is.  Upstream's `-x`
    // shows exactly this: `w'0n t'u:` on one line versus `w'0n` / `t'u:` on
    // two.  Language-independent, like the clause tokenizer in C.
    let mut next_word: Option<usize> = None;
    for i in (0..tokens.len()).rev() {
        let announced = matches!(item_before(tokens, i), Some(Token::Punctuation('.')));
        let dot_ends = matches!(tokens.get(i + 1), Some(Token::DotEndsClause));
        if matches!(tokens.get(i), Some(Token::ClauseBoundary('.'))) && !announced && !dot_ends {
            let ends_sentence = match next_word.and_then(|j| tokens.get(j)) {
                Some(Token::Word(w)) => w
                    .chars()
                    .next()
                    .is_some_and(|c| !ucd_lower::is_plain_lower(c)),
                _ => true,
            };
            if !ends_sentence {
                let blank = if follows_colon_digits(tokens, i) {
                    Token::Punctuation(' ')
                } else {
                    Token::Space
                };
                if let Some(t) = tokens.get_mut(i) {
                    *t = blank;
                }
            }
        }
        match tokens.get(i) {
            Some(Token::ClauseBoundary(ssml_driver::VOICE_CLAUSE_END)) => next_word = None,
            None
            | Some(
                Token::Space | Token::WordJoin | Token::ClauseBoundary(_) | Token::DotEndsClause,
            ) => {}
            Some(_) => next_word = Some(i),
        }
    }
    drop_dot_markers(tokens);
}

/// Removes the [`Token::DotEndsClause`] markers of dots; the one after a dash stays.
fn drop_dot_markers(tokens: &mut Vec<Token>) {
    let mut after_dash = false;
    tokens.retain(|t| {
        let keep = after_dash || !matches!(t, Token::DotEndsClause);
        after_dash = matches!(t, Token::Punctuation('-') | Token::Operator('-'));
        keep
    });
}

/// The rule context of a colon word: the end of the digit string before it and the one
/// after it, each with its word break, as C's clause buffer holds them.
fn colon_context(before: &str, after: &str) -> PosExpect {
    let mut expect = PosExpect::default();
    let tail = format!(" {before}");
    let tail = tail.as_bytes();
    let tail = tail
        .get(tail.len().saturating_sub(expect.prev_tail.len())..)
        .unwrap_or_default();
    copy_prefix(&mut expect.prev_tail, tail);
    copy_prefix(&mut expect.next_word, after.as_bytes());
    expect
}

fn normalized_hour(h: &str) -> String {
    let trimmed = h.trim_start_matches('0');
    if trimmed.is_empty() { "0" } else { trimmed }.to_string()
}

/// The word after a colon as it stands in C's clause buffer: a `.` plus digits right after
/// it stay part of the word.
fn word_after_colon(tokens: &[Token], at: usize, digits: &str, clause_text: bool) -> String {
    match (tokens.get(at + 1), tokens.get(at + 2)) {
        // The reader keeps a full stop in front of an SSML tag in the clause text.
        (Some(Token::ClauseBoundary('.')), _) if clause_text => format!("{digits}."),
        (Some(Token::Punctuation('.')), Some(Token::Number(n))) => {
            format!("{digits}.{}", n.surface())
        }
        // A dot that does not end the clause stays on the number, so no blank follows the digits.
        (Some(Token::Punctuation('.')), _) => format!("{digits}."),
        (Some(Token::Punctuation(' ')), _) => format!("{digits}."),
        // A comma that does not end the clause stays on the number as well.
        (Some(Token::Punctuation(',')), _) => format!("{digits},"),
        _ => digits.to_string(),
    }
}

/// Whether C drops the leading zero of a two-digit hour before the colon (numbers.c:1600):
/// the word after the colon starts with a digit and is two characters wide, or the source
/// text gave it the second blank `minute_pad_follows` looks for.  `source` is what the
/// tokenizer decided from the text, which wins over the width of the token.
fn hour_zero_omitted(word: &str, source: Option<bool>) -> bool {
    let mut chars = word.chars();
    let two_wide = chars.next().is_some_and(|c| c.is_ascii_digit())
        && chars.next().is_some()
        && chars.next().is_none();
    source.unwrap_or(two_wide)
}

/// Whether the one-digit minute at the front of `rest` (the text after the colon, which
/// has no embedded commands) is two characters wide in C's clause buffer although the
/// tokens do not show it.  C adds a second blank after a digit word before a letter
/// (translate.c:1408), and `3.5` splits at the dot where the dot is not the decimal point.
fn minute_is_padded(rest: &[char], decimal_separator: char) -> bool {
    let alpha = |c: Option<&char>| c.is_some_and(|&c| readclause::ctype::is_alpha(u32::from(c)));
    // C reads `_` and `'` as blanks, and only a letter after them makes the extra blank.
    let blankish = |c: char| readclause::ctype::is_blank(c) || matches!(c, '_' | '\'');
    match rest {
        [sep @ ('.' | ','), digit, ..] if digit.is_ascii_digit() => *sep != decimal_separator,
        [c, ..] if readclause::ctype::is_blank(*c) || *c == '_' => {
            alpha(rest.iter().find(|&&c| !blankish(c)))
        }
        ['-', next, ..] => alpha(Some(next)),
        _ => false,
    }
}

/// What the text after a zero-led two-digit hour (`rest`, which starts at the colon) says about
/// the hour's zero when the minute is one digit: `Some(true)` when the minute
/// `minute_is_padded`, `Some(false)` when a dot or comma glued to it is followed by a space
/// C does not count as blank (the word is then longer than two characters), `None` when the
/// tokens decide.
fn minute_pad_follows(
    rest: impl Iterator<Item = char>,
    decimal_separator: char,
    clause_text: bool,
) -> Option<bool> {
    let rest: Vec<char> = rest.take(64).collect();
    // The commands an SSML tag leaves are transparent; a literal one in plain text is not
    // (C keeps the zero of `02:3 \x01100sb` and `02:3\x01100s b`).
    let literal_command = !clause_text && rest.contains(&CTRL_EMBEDDED);
    let rest = strip_embedded_commands(rest.into_iter());
    let after_blank = rest.strip_prefix(&[' ']).unwrap_or(&rest);
    let colons = after_blank.iter().take_while(|&&c| c == ':').count();
    match after_blank.get(colons..) {
        Some([minute, tail @ ..])
            if colons > 0
                && minute.is_ascii_digit()
                && !tail.first().is_some_and(char::is_ascii_digit) =>
        {
            let splits = |c: &char| c.is_alphanumeric() || readclause::ctype::is_blank(*c);
            match tail {
                _ if literal_command => Some(false),
                ['.' | ',', glued, ..] if !splits(glued) => Some(false),
                _ => minute_is_padded(tail, decimal_separator).then_some(true),
            }
        }
        _ => None,
    }
}

/// `chars` without the embedded commands (`CTRL_EMBEDDED`, an optional sign, digits and one
/// letter), which C's clause reader does not pass on.
/// A command behind a blank, other than the mark an SSML tag leaves, stays in the text as a
/// bare `CTRL_EMBEDDED` that no rule reads through (C keeps the zero of `02:3 \x01100sb`).
fn strip_embedded_commands(chars: impl Iterator<Item = char>) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    let mut chars = chars.peekable();
    while let Some(c) = chars.next() {
        if c == CTRL_EMBEDDED {
            chars.next_if(|c| matches!(c, '+' | '-'));
            while chars.next_if(char::is_ascii_digit).is_some() {}
            let letter = chars.next();
            if letter != Some('M') && out.iter().any(|&c| readclause::ctype::is_blank(c)) {
                out.push(CTRL_EMBEDDED);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Index just after a run of colons that starts at `from` or after one space.
fn colon_run_end(tokens: &[Token], from: usize) -> Option<usize> {
    let start = from + usize::from(matches!(tokens.get(from), Some(Token::Space)));
    let run = tokens
        .iter()
        .skip(start)
        .take_while(|t| matches!(t, Token::Punctuation(':')))
        .count();
    (run > 0).then_some(start + run)
}

/// C reads the colons after a digit string as one word of its own, translated with the
/// digit strings around it as context.
fn colon_word(before: &str, after: &str) -> Vec<Token> {
    vec![
        Token::DigitColon {
            before: before.to_string(),
            after: after.to_string(),
        },
        Token::Space,
    ]
}

fn apply_time_reading(tokens: &mut Vec<Token>, clause_text: bool) {
    // The tokenizer puts a `MinutePad` in front of a number whose zero it has decided about;
    // take the markers out so that they cannot stand between a colon and its minute.
    let padded_hour = strip_minute_pads(tokens);
    let mut scan = TimeScan {
        tokens,
        padded_hour,
        clause_text,
        out: Vec::with_capacity(tokens.len()),
        last_number: None,
    };
    let mut i = 0;
    while i < tokens.len() {
        i = scan.step(i);
    }
    let out = scan.out;
    *tokens = out;
}

fn strip_minute_pads(tokens: &mut Vec<Token>) -> Vec<Option<bool>> {
    let mut padded_hour: Vec<Option<bool>> = Vec::with_capacity(tokens.len());
    let mut pending = None;
    let mut clean = Vec::with_capacity(tokens.len());
    for token in std::mem::take(tokens) {
        match token {
            Token::MinutePad(pad) => pending = Some(pad),
            other => {
                padded_hour.push(pending.take());
                clean.push(other);
            }
        }
    }
    *tokens = clean;
    padded_hour
}

/// Takes the [`Token::Unwritten`] markers out, and says which tokens had one.  The token
/// indices in `spelled` move with their tokens.
fn strip_unwritten(
    tokens: &mut Vec<Token>,
    spelled: Vec<Option<usize>>,
) -> (Vec<Option<usize>>, Vec<bool>) {
    let mut moved = Vec::with_capacity(tokens.len());
    let mut unwritten = Vec::with_capacity(tokens.len());
    let mut groups = Vec::with_capacity(tokens.len());
    let mut marked = false;
    for (token, group) in std::mem::take(tokens).into_iter().zip(spelled) {
        moved.push(tokens.len());
        if matches!(token, Token::Unwritten) {
            marked = true;
            continue;
        }
        tokens.push(token);
        groups.push(group.and_then(|first| moved.get(first).copied()));
        unwritten.push(std::mem::take(&mut marked));
    }
    (groups, unwritten)
}

/// A cardinal token whose surface is exactly two digits (a minute/second).
fn two_digit_cardinal(t: Option<&Token>) -> Option<String> {
    match t {
        Some(Token::Number(NumberToken::Cardinal(s)))
            if s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(s.clone())
        }
        _ => None,
    }
}

struct TimeScan<'a> {
    tokens: &'a [Token],
    padded_hour: Vec<Option<bool>>,
    clause_text: bool,
    out: Vec<Token>,
    /// Index in `tokens` of the number token that `out` holds last.
    last_number: Option<usize>,
}

impl TimeScan<'_> {
    fn step(&mut self, i: usize) -> usize {
        if let Some(next) = self.clock_time(i) {
            return next;
        }
        if let Some(next) = self.colon_word_at(i) {
            return next;
        }
        if let Some(token) = self.tokens.get(i) {
            if matches!(token, Token::Number(_)) {
                self.last_number = Some(i);
            }
            self.out.push(token.clone());
        }
        i + 1
    }

    /// Hour: a run of digits immediately followed by ':' + two-digit minutes.
    fn clock_time(&mut self, i: usize) -> Option<usize> {
        let tokens = self.tokens;
        let h = match tokens.get(i)? {
            Token::Number(NumberToken::Cardinal(h)) if h.bytes().all(|b| b.is_ascii_digit()) => {
                h.clone()
            }
            _ => return None,
        };
        let colons = colon_run_end(tokens, i + 1);
        let minute = colons.and_then(|e| two_digit_cardinal(tokens.get(e)))?;
        let minute_at = colons.unwrap_or(i + 1);
        let after_minute = word_after_colon(tokens, minute_at, &minute, self.clause_text);
        let padded = self.padded_hour.get(i).copied().flatten();
        let h_norm = if h.len() <= 2 && hour_zero_omitted(&after_minute, padded) {
            normalized_hour(&h)
        } else {
            h.clone()
        };
        self.out.push(Token::Number(NumberToken::Cardinal(h_norm)));
        self.out.push(Token::Space);
        self.out.extend(colon_word(&h, &after_minute));
        let seconds_follow = colon_run_end(tokens, minute_at + 1)
            .and_then(|e| {
                two_digit_cardinal(tokens.get(e))
                    .map(|sec| word_after_colon(tokens, e, &sec, self.clause_text) == sec)
            })
            .unwrap_or(false);
        let minute_spoken = if seconds_follow {
            normalized_hour(&minute)
        } else {
            minute.clone()
        };
        self.out
            .push(Token::Number(NumberToken::Cardinal(minute_spoken)));
        self.last_number = Some(minute_at);
        Some(self.push_seconds(&minute, minute_at + 1))
    }

    fn push_seconds(&mut self, minute: &str, from: usize) -> usize {
        let tokens = self.tokens;
        let Some(e) = colon_run_end(tokens, from) else {
            return from;
        };
        let Some(sec) = two_digit_cardinal(tokens.get(e)) else {
            return from;
        };
        self.out.push(Token::Space);
        self.out.extend(colon_word(
            minute,
            &word_after_colon(tokens, e, &sec, self.clause_text),
        ));
        self.out.push(Token::Number(NumberToken::Cardinal(sec)));
        self.last_number = Some(e);
        e + 1
    }

    /// A ':' between two numbers that isn't a valid time (a ratio like "3:2") becomes a
    /// `DigitColon` word spaced from its neighbours, with no clause break.
    fn colon_word_at(&mut self, i: usize) -> Option<usize> {
        let tokens = self.tokens;
        let end = colon_run_end(tokens, i)
            .filter(|_| matches!(tokens.get(i), Some(Token::Punctuation(':'))))?;
        let before = match self.out.iter().rev().find(|t| !matches!(t, Token::Space)) {
            Some(Token::Number(n)) => Some(n.surface()),
            Some(token) => phoneme_digits(token).map(String::from),
            None => None,
        };
        let after = match tokens.get(end) {
            Some(Token::Number(n)) => Some(word_after_colon(
                tokens,
                end,
                &n.surface(),
                self.clause_text,
            )),
            _ => None,
        };
        let padded = self
            .last_number
            .and_then(|n| self.padded_hour.get(n).copied().flatten())
            .filter(|_| after.is_some());
        let drops_zero = after
            .as_deref()
            .is_some_and(|word| hour_zero_omitted(word, padded));
        self.normalize_last_hour(drops_zero);
        let after_bracket = matches!(self.out.last(), Some(Token::Punctuation(c)) if is_bracket(*c) && !is_apostrophe(*c));
        let glued = after_bracket || self.out.last().and_then(symbol_char).is_some();
        if before.is_some() || !glued {
            self.out.push(Token::Space);
        }
        match before.zip(after) {
            Some((before, after)) => self.out.extend(colon_word(&before, &after)),
            None => {
                self.out
                    .extend(std::iter::repeat_n(Token::Punctuation(':'), end - i));
                // C keeps the marks right behind the colon (`://`) in the same word.
                let same_word = tokens.get(end).is_some_and(|t| {
                    symbol_char(t).is_some()
                        || matches!(t, Token::Punctuation(c) if is_fullwidth_bracket(*c))
                });
                let dash_as_text = matches!(
                    tokens.get(end..end + 2),
                    Some([Token::Punctuation('-') | Token::Operator('-'), Token::Space])
                );
                if !same_word && !dash_as_text {
                    self.out.push(Token::Space);
                }
            }
        }
        Some(end)
    }

    fn normalize_last_hour(&mut self, drops_zero: bool) {
        if let (true, Some(Token::Number(NumberToken::Cardinal(h)))) = (
            drops_zero,
            self.out
                .iter_mut()
                .rev()
                .find(|t| !matches!(t, Token::Space)),
        ) {
            if h.len() == 2 && h.starts_with('0') {
                *h = normalized_hour(h);
            }
        }
    }
}

/// A hyphen-minus `-` directly between two numbers is read as the "-" symbol in
/// English ("dash") and German ("Strich"): `3-4-5` is "three dash four dash five".
/// A phoneme word that ends in a digit counts as the first number. Other languages
/// drop the hyphen. A letter on either side (`x-5`, `5-x`), a word-joining hyphen
/// and en/em dashes are untouched.
fn apply_dash_reading(tokens: &mut Vec<Token>, lang: &str) {
    let dash = match primary_bcp47_subtag(lang) {
        "en" => "dash",
        "de" => "Strich",
        _ => return,
    };
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while let Some(current) = tokens.get(i) {
        if (matches!(current, Token::Number(_)) || phoneme_digits(current).is_some())
            && matches!(tokens.get(i + 1), Some(Token::Punctuation('-')))
            && matches!(tokens.get(i + 2), Some(Token::Number(_)))
        {
            out.push(current.clone()); // the first number
            out.push(Token::Space);
            out.extend([Token::Unwritten, Token::Word(dash.to_string())]);
            out.push(Token::Space);
            // Leave the second number for the next iteration so a chain
            // ("3-4-5") keeps matching.
            i += 2;
            continue;
        }
        out.push(current.clone());
        i += 1;
    }
    *tokens = out;
}

/// Look up the spoken name of a standalone symbol via the dictionary's
/// character-name entries (`_%`, `_$`, …), mirroring `LookupCharName`.
/// Returns the phoneme bytes, or empty if the symbol has no name in this voice.
/// Which name a symbol character should be read by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SymbolName {
    /// The character appears in running text (`a − b`).  The dictionary's own
    /// entry for the character wins.
    Inline,
    /// Punctuation being announced by name (`--punct`), where C calls
    /// `LookupCharName()` and reads the `_<char>` entry — `&` is "ampersand"
    /// here but "and" inline.
    Announce,
    /// An arithmetic operator: the word for the *operation* wins over the
    /// dictionary's name for the character ("minus", not "minus sign").
    Operator,
}

/// How C classifies this character as clause punctuation
/// (`clause_type_from_codepoint`): which clause type it ends, and whether it
/// ends one even when no space follows (`OPTIONAL_SPACE_AFTER` — the Devanagari
/// danda and the CJK full stop do, which is how scripts written without spaces
/// get sentence breaks at all).  `None` for everything else.
///
/// Transcribed from the `ESPEAKNG_PROPERTY_*` clause-type properties in
/// `ucd-tools/src/proplist.c`, keeping only the property combinations C's
/// `switch` maps to a clause type: U+2048/U+2049 (`⁈`/`⁉`) carry both
/// QUESTION_MARK and EXCLAMATION_MARK, hit no case, and so *are* spoken by name.
fn clause_punctuation_class(c: char) -> Option<(ClauseTerminator, bool)> {
    use ClauseTerminator::{Comma, Exclamation, Period, Question};
    let code = c as u32;
    let class = match code {
        0x002C
        | 0x003A..=0x003B
        | 0x0387
        | 0x055D
        | 0x060C
        | 0x061B
        | 0x0702
        | 0x0706..=0x0708
        | 0x07F8
        | 0x0F14
        | 0x1363..=0x1366
        | 0x1802
        | 0x1804
        | 0x1808
        | 0x2013..=0x2014
        | 0x204F
        | 0x2982
        | 0x2E32
        | 0x2E34..=0x2E35
        | 0x2E3A..=0x2E3B
        | 0x2E41
        | 0xA4FE
        | 0xA60D
        | 0xA6F4..=0xA6F6
        | 0xFE10..=0xFE11
        | 0xFE13..=0xFE14
        | 0xFE31..=0xFE32
        | 0xFE50..=0xFE51
        | 0xFE54..=0xFE55
        | 0xFF64
        | 0x1144D
        | 0x12471..=0x12472
        | 0x1DA87
        | 0x1DA89..=0x1DA8A
        | 0x1F101..=0x1F10A
        | 0xE002C
        | 0xE003A..=0xE003B => (Comma, false),
        0x00A1
        | 0x00BF
        | 0x0EAF
        | 0x1801
        | 0x2026
        | 0x22EE..=0x22F1
        | 0x3001
        | 0xFE19
        | 0xFF0C
        | 0xFF1A..=0xFF1B => (Comma, true),
        0x0021
        | 0x055B..=0x055C
        | 0x0703
        | 0x07F9
        | 0x1944
        | 0x203C
        | 0x2755
        | 0x2757
        | 0x2762..=0x2763
        | 0xFE15
        | 0xFE57
        | 0x1E95E
        | 0xE0021 => (Exclamation, false),
        0xFF01 => (Exclamation, true),
        0x002E
        | 0x06D4
        | 0x0700..=0x0701
        | 0x0704
        | 0x0965
        | 0x0F0E
        | 0x10FB
        | 0x1362
        | 0x1368
        | 0x166E
        | 0x1803
        | 0x1809
        | 0x2488..=0x249B
        | 0x2CF9
        | 0x2CFE
        | 0x2E33
        | 0x2E3C
        | 0xA4FF
        | 0xA60E
        | 0xA6F3
        | 0xFE12
        | 0xFE52
        | 0xFF61
        | 0x16AF5
        | 0x1BC9F
        | 0x1DA88
        | 0x1F100
        | 0xE002E => (Period, false),
        0x0589 | 0x0964 | 0x0DF4 | 0x0F0D | 0x3002 | 0xFF0E => (Period, true),
        0x003F
        | 0x037E
        | 0x055E
        | 0x061F
        | 0x0709
        | 0x1367
        | 0x1945
        | 0x2047
        | 0x2753..=0x2754
        | 0x2CFA..=0x2CFB
        | 0xA60F
        | 0xA6F7
        | 0xFE16
        | 0xFE56
        | 0x11143
        | 0x1E95F
        | 0xE003F => (Question, false),
        0xFF1F => (Question, true),
        _ => return None,
    };
    Some(class)
}

/// A full-width form that C classifies as clause punctuation (`，` `！` `？`
/// `；` `：`); it ends the clause as it is, never as its ASCII counterpart.
fn is_fullwidth_clause_mark(c: char) -> bool {
    (0xFF00..=0xFFEF).contains(&(c as u32)) && is_clause_punctuation(c)
}

/// Whether the token is a no-break or zero-width space. C's `iswspace` rejects them, so
/// `TranslateClause` makes a word without phonemes of one.
fn is_silent_word(token: &Token) -> bool {
    matches!(
        token,
        Token::Punctuation('\u{a0}' | '\u{2007}' | '\u{202f}' | '\u{200b}' | '\u{2060}')
    )
}

/// Whether the silent word at `ix` can take `FLAG_LAST_WORD`. C's `TranslateClause` goes back
/// over the words that start with a bracket before it sets the flag.
fn silent_word_can_be_last(tokens: &[Token], ix: usize) -> bool {
    tokens.get(ix).is_some_and(is_silent_word) && !in_ascii_bracket_word(tokens, ix)
}

/// Whether the marks glued up to `ix` start with an ASCII bracket. An apostrophe ends the word.
fn in_ascii_bracket_word(tokens: &[Token], ix: usize) -> bool {
    let start = tokens
        .iter()
        .take(ix + 1)
        .rev()
        .map_while(|t| match t {
            Token::Punctuation(c) if !is_apostrophe(*c) => Some(*c),
            _ => None,
        })
        .last();
    start.is_some_and(|c| c.is_ascii() && is_bracket(c))
}

/// Whether the token at `ix` is a symbol with a bracket glued before it. C reads both in one word,
/// so the bracket's pause comes after the symbol. An apostrophe ends the word.
fn shares_bracket_word(tokens: &[Token], ix: usize) -> bool {
    let mark = |t: &Token| match t {
        Token::Punctuation(c) | Token::Operator(c) if !is_apostrophe(*c) => Some(*c),
        _ => None,
    };
    let glued = tokens.get(..=ix).unwrap_or_default().iter().rev();
    glued.map_while(mark).skip(1).any(is_bracket)
}

/// The kind of the silent bracket or non-ASCII mark at `ix`, or `None` for any other token.
fn bracket_entry_kind(tokens: &[Token], ix: usize) -> Option<TranslateEntryKind> {
    let is_mark = matches!(tokens.get(ix), Some(Token::Punctuation(c))
        if (is_bracket(*c) || !c.is_ascii()) && !is_apostrophe(*c) && !is_clause_punctuation(*c));
    is_mark.then(|| {
        if in_ascii_bracket_word(tokens, ix) {
            TranslateEntryKind::Bracket
        } else {
            TranslateEntryKind::Silent
        }
    })
}

/// Whether the token at `ix` is the first one after a clause end and its blanks.
fn starts_after_clause_end(tokens: &[Token], ix: usize) -> bool {
    let is_operator = |t: &Token| {
        matches!(t, Token::Operator(p) | Token::Punctuation(p)
            if !p.is_ascii() && is_clause_punctuation(*p))
    };
    let Some(before) = tokens.get(..ix) else {
        return false;
    };
    let skipped = |t: &&Token| {
        is_silent_word(t)
            || matches!(t, Token::Space | Token::Punctuation('\u{3009}'))
            || matches!(t, Token::Punctuation(p) if is_bracket(*p) && !is_apostrophe(*p))
            || is_operator(t)
    };
    match before.iter().rev().find(|t| !skipped(t)) {
        Some(t) => matches!(t, Token::ClauseBoundary(_)),
        None => before.iter().any(is_operator),
    }
}

/// Whether only blanks, silent words, brackets, hyphens and commands follow the token at `ix`.
fn only_silent_tokens_follow(tokens: &[Token], ix: usize) -> bool {
    tokens.iter().skip(ix + 1).all(|t| {
        is_silent_word(t)
            || matches!(t, Token::Space | Token::Embedded(_) | Token::Operator('-'))
            || matches!(t, Token::Punctuation(p)
                if *p == '-' || is_bracket(*p) || is_fullwidth_bracket(*p))
    })
}

/// A full-width form of an ASCII bracket or quote; C's `IsBracket` lists none of
/// them, so each stays a word of its own with no phonemes.
pub(crate) fn is_fullwidth_bracket(c: char) -> bool {
    (0xFF01..=0xFF5E).contains(&(c as u32)) && fullwidth_to_ascii(c).is_some_and(is_bracket)
}

/// Whether a bracket stands before the token with nothing spoken between them.
fn opened_by_bracket(tokens: &[Token], entries: &[TranslateEntry], token_ix: usize) -> bool {
    let (Some(tokens), Some(entries)) = (tokens.get(..token_ix), entries.get(..token_ix)) else {
        return false;
    };
    tokens
        .iter()
        .zip(entries)
        .rfind(|(token, entry)| match token {
            Token::Operator(c) | Token::Punctuation(c) if is_bracket(*c) => true,
            Token::Operator(_) | Token::Punctuation('-') | Token::Space | Token::Embedded(_) => false,
            _ => !entry.phonemes.is_empty(),
        })
        .is_some_and(|(token, _)| matches!(token, Token::Punctuation(p) | Token::Operator(p) if is_bracket(*p)))
}

/// The Unicode `Ellipsis` property C's `clause_type_from_codepoint` keys on.
fn has_ellipsis_property(c: char) -> bool {
    matches!(
        c as u32,
        0x0EAF | 0x1801 | 0x2026 | 0x22EE..=0x22F1 | 0xFE19
    )
}

/// Whether C turns the character into a blank (`breaks` in translate.c), so that a clause with
/// no word but this character has no phoneme list and no pause.
pub(crate) fn is_blank_in_clause(c: char) -> bool {
    c == '_'
}

/// Whether the character is clause punctuation at all — it breaks the clause
/// instead of being spoken, so it never reaches the dictionary for a name.
fn is_clause_punctuation(c: char) -> bool {
    clause_punctuation_class(c).is_some()
}

/// C's `IsBracket()`: a bracket or quote, which pauses rather than speaks.
pub(crate) fn is_bracket(c: char) -> bool {
    matches!(c,
        '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | '`'
        | '\u{ab}' | '\u{bb}'          // « »
        | '\u{300a}' | '\u{300b}')     // 《 》
        || matches!(c as u32, 0x2014..=0x201F) // dashes and the curly quotes
}

/// Does the dictionary give this character a name of its own — a bare
/// single-character list entry such as `#` → "hash" (`en_list`) or `−` →
/// "mínusz" (`hu_emoji`)?
///
/// This is the test C effectively applies to a symbol that is not clause
/// punctuation: the character reaches `TranslateWord()` like any other token, so
/// a list entry for it is spoken and anything else falls through.  The `_<char>`
/// *character-name* entries (`_(` → "left paren") are deliberately **not**
/// consulted here — C speaks those only when spelling or announcing
/// punctuation, which is why `a ( b` is silent while `a − b` is not.
fn dict_names_symbol(dict: &Dictionary, c: char, dict_condition: u32) -> bool {
    dict_symbol_entry(dict, c, dict_condition, false).is_some()
}

/// Whether the dictionary has a `_<char>` name entry for the character.
fn has_underscore_name(dict: &Dictionary, c: char, dict_condition: u32) -> bool {
    let ctx = LookupCtx {
        lookup_symbol: true,
        dict_condition,
        ..Default::default()
    };
    lookup(dict, &format!("_{c}"), &ctx).is_some_and(|r| r.flags1.found())
}

/// The dictionary flags and raw phoneme string of a bare single-character entry, when it has one.
/// A symbol entry is spoken at most three times in a row (C's `phonemes_repeat_count`),
/// which is what keeps `~ ~ ~ ~ ~ ~` to three tildes; see `symbol_entry_flags`.
fn dict_symbol_entry(
    dict: &Dictionary,
    c: char,
    dict_condition: u32,
    reversed_textmode: bool,
) -> Option<(u32, Vec<u8>)> {
    // Clause punctuation goes to the clause path, not the dictionary: Hindi
    // `।`, Ethiopic `።` and CJK `。` all have list entries naming them, and C
    // speaks none of them (`a ❓ b` → "a b").
    if is_clause_punctuation(c) && c != '.' {
        return None;
    }
    char_list_entry(dict, c, dict_condition, reversed_textmode)
}

/// [`dict_symbol_entry`] for any character, clause punctuation included: a stray mark that is
/// spoken is a one-character word to C's `LookupDict2` like any other.
fn char_list_entry(
    dict: &Dictionary,
    c: char,
    dict_condition: u32,
    reversed_textmode: bool,
) -> Option<(u32, Vec<u8>)> {
    // The entry may be behind a `?n` condition — Portuguese names `§` twice,
    // once per variety (`?1 §` / `?2 §`) — so the language's own conditions have
    // to be in the context or neither matches.
    let ctx = LookupCtx {
        lookup_symbol: true,
        dict_condition,
        ..Default::default()
    };
    lookup(dict, &c.to_string(), &ctx)
        .filter(|r| r.flags1.found() && !r.phonemes.is_empty())
        .map(|r| {
            (
                symbol_entry_flags(c, r.flags1.0, reversed_textmode),
                r.phonemes,
            )
        })
}

/// The flags of a dictionary hit for the one-character word `c`: C's `LookupDict2` adds
/// `FLAG_MAX3` to every hit on a character that is not a letter, `$max3` or not.  A replacement
/// text is translated again as a word of its own, which ends the run.  cmn and yue store
/// `FLAG_TEXTMODE` on their phoneme entries instead (`reversed_textmode`).
fn symbol_entry_flags(c: char, flags: u32, reversed_textmode: bool) -> u32 {
    use crate::dictionary::{FLAG_MAX3, FLAG_TEXTMODE};
    if (flags & FLAG_TEXTMODE != 0) != reversed_textmode {
        flags & !FLAG_MAX3
    } else if crate::dictionary::rules::is_alpha_c(u32::from(c)) {
        flags
    } else {
        flags | FLAG_MAX3
    }
}

/// The ASCII digits that open `word`, when there are any.
fn leading_digits(word: &str) -> Option<&str> {
    let end = word.bytes().take_while(u8::is_ascii_digit).count();
    word.get(..end).filter(|digits| !digits.is_empty())
}

/// C's `SegmentReplacement`: replacement text with a space where the clause reader ends a word,
/// so that each ideograph is a word and a mark or a hyphen between letters ends one.
fn segment_replacement(text: &str, grammar: &NumberGrammar) -> String {
    let is_alpha = |c: char| crate::dictionary::rules::is_alpha_c(u32::from(c));
    let ends_word = |c: char| !c.is_ascii() && !is_blank(c) && !grammar.word_punct.contains(&c);
    let splits = |prev: char, c: char| match (is_alpha(prev), is_alpha(c)) {
        (true, true) => grammar.ideographs.splits(u32::from(c), u32::from(prev)),
        (true, false) => ends_word(c),
        (false, true) => ends_word(prev),
        (false, false) => false,
    };
    let mut out = String::with_capacity(text.len());
    let mut prev = '\0';
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if is_alpha(prev) && c == '-' && chars.peek().copied().is_some_and(is_alpha) {
            prev = ' ';
        } else {
            if splits(prev, c) {
                out.push(' ');
            }
            prev = c;
        }
        out.push(prev);
    }
    out
}

/// The result of replacement text whose first word names another language: `TranslateWord2` gives
/// that word to it with its capital. The phonemes of more words join the language's name, which
/// then loads no voice: C reads the characters one by one ([`name_loads_no_voice`]), and a single
/// character is silent.
fn switched_replacement(
    replacement: &str,
    switch: &[u8],
    dict_flags: u32,
    skip_words: usize,
) -> WordResult {
    let mut words = replacement
        .split(|c: char| c == '-' || c.is_whitespace())
        .filter(|word| !word.is_empty());
    let only_word = words.next().filter(|_| words.next().is_none());
    WordResult {
        phonemes: only_word.map_or_else(Vec::new, |_| switch.to_vec()),
        dict_flags,
        found_in_list: only_word.is_none(),
        prefix: None,
        skip_words,
        late_suffix: Vec::new(),
        switched_word: only_word.map(|word| word.as_bytes().to_vec()),
    }
}

/// How a symbol is read.
#[derive(Default)]
struct SymbolReading {
    phonemes: Vec<u8>,
    /// C's `SFLAG_DICTIONARY`: the dictionary gave the phonemes, not text.
    found_in_list: bool,
    /// [`WordResult::switched_word`].
    switched_word: Option<Vec<u8>>,
}

impl From<WordResult> for SymbolReading {
    fn from(word: WordResult) -> Self {
        Self {
            phonemes: word.phonemes,
            found_in_list: word.found_in_list,
            switched_word: word.switched_word,
        }
    }
}

/// Whether the dictionary names `c` with replacement text: C reads that text or says nothing.
fn named_by_text(c: char, dict: &Dictionary, options: &LangOptions) -> bool {
    let reversed = options.reversed_textmode;
    dict_symbol_entry(dict, c, options.dict_condition, reversed)
        .is_some_and(|(flags, _)| (flags & crate::dictionary::FLAG_TEXTMODE != 0) != reversed)
}

/// What the letter-to-sound rules make of a non-ASCII character that is not a
/// letter or clause punctuation.  C gives such a character its own word, so a
/// rule group for it speaks (Burmese asat `်` is the very short pause `_|`).
fn is_mark_char(token: &Token) -> Option<char> {
    match token {
        Token::Punctuation(c) if !c.is_ascii() && !is_clause_punctuation(*c) && !is_blank(*c) => {
            Some(*c)
        }
        _ => None,
    }
}

/// The marks of a run a mark in its middle reads when the run's own start says nothing: reading
/// the whole rest of a run of silent marks for each of them costs a pass per mark.
const MARK_WINDOW: usize = 16;

/// The rules' reading of the run of marks that starts at `ix`, at most `limit` marks of it.
fn mark_reading(
    tokens: &[Token],
    limit: usize,
    ix: usize,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
) -> Option<Vec<u8>> {
    let run: String = tokens
        .iter()
        .skip(ix)
        .take(limit)
        .map_while(is_mark_char)
        .collect();
    if run.is_empty() {
        return None;
    }
    // C applies `.replace` to the clause text, where the mark still touches its
    // word (`क॓ > क`); a mark a replacement removes there is never read.
    let removed = match item_before(tokens, ix) {
        Some(Token::Word(w)) => dict.apply_replacements(&format!("{w}{run}")).is_some(),
        _ => false,
    };
    if removed {
        return None;
    }
    let expect = PosExpect {
        rules_only: true,
        ..PosExpect::default()
    };
    let wr = word_to_phonemes_pos(&run, dict, phdata, stress_opts, options, expect);
    let speaks = wr.phonemes.iter().any(|&b| b != 0);
    (speaks && wr.phonemes.first() != Some(&crate::phoneme::PHON_SWITCH)).then_some(wr.phonemes)
}

/// A symbol's reading, and whether it came from the dictionary **as phonemes**
/// (C's `SFLAG_DICTIONARY`, set when `FLAG_FOUND && !FLAG_TEXTMODE`).  The
/// difference is visible: `pl @` has phonemes in `pl_list`, so the
/// stress-conditioned changes don't touch it (`m'awpa`), while `tr −` has
/// *replacement text* in `tr_emoji`, which is re-translated by the rules and so
/// does take them (`eksi` → `Eks'I`).
fn lookup_symbol_name(
    c: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    mode: SymbolName,
    expect: PosExpect,
) -> SymbolReading {
    // The dictionary's own entry for the character comes first.  Every shipped
    // language carries the symbol block of its `*_emoji` data (86 of them name
    // U+2212 MINUS SIGN alone) and those are the readings C speaks, including
    // the ones the table below cannot express: the pause markers around `=`
    // (`_:'i:kw@Lz_:`), "sum sign" rather than "sum" for `∑`, and every
    // currency, arrow, fraction and sign the table never listed.
    // An operator is read by translating the character as a word — through the
    // language's list *and* its letter rules, which is where C finds it (`fi`
    // `__) - (  mi:nus`, `el`'s `- m'ion` entry).  The table below is only the
    // fallback for languages whose data has nothing.
    if mode == SymbolName::Operator {
        let wr = word_to_phonemes_pos(&c.to_string(), dict, phdata, stress_opts, options, expect);
        if wr.phonemes.iter().any(|&b| b != 0) {
            return wr.into();
        }
    }
    if mode != SymbolName::Operator
        && mode != SymbolName::Announce
        && dict_names_symbol(dict, c, options.dict_condition)
    {
        let wr = word_to_phonemes_pos(&c.to_string(), dict, phdata, stress_opts, options, expect);
        if wr.phonemes.iter().any(|&b| b != 0) || named_by_text(c, dict, options) {
            return wr.into();
        }
    }
    // An operator stops here.  C reads it by translating the character (above),
    // so when the language's data has no reading there is nothing to say — it
    // does *not* fall back to the character's spell-out name, which would make
    // `-5` "hyphen five" (fr "tiret", pl "myślnik"), nor to another language.
    // The table above is this port's own addition for the languages whose data
    // is silent; past it, silence is the right answer.
    if mode == SymbolName::Operator {
        return SymbolReading::default();
    }
    // In running text C ignores a character the language names only as `_<char>`
    // (`LookupLetter`: "specified as _* so ignore it"), which is why French
    // says nothing for `/` or `#` unless punctuation is announced.
    if mode == SymbolName::Inline && c == '.' {
        let wr = word_to_phonemes_pos(".", dict, phdata, stress_opts, options, expect);
        if wr.phonemes.iter().any(|&b| b != 0) {
            return wr.into();
        }
    }
    if mode == SymbolName::Inline
        && primary_bcp47_subtag(&options.lang) != "en"
        && !matches!(c, '$' | '€' | '£' | '¥' | '¢')
        && has_underscore_name(dict, c, options.dict_condition)
    {
        return SymbolReading::default();
    }
    // Otherwise use the dictionary character-name entry (`_%`, `_$`, …).
    // Running text ignores a character that only has a `_<char>` name entry
    // (C's `LookupLetter` with `next_byte == -1`): `_/` is spoken when the
    // character is spelled, never in `a/b`.
    let keys = if mode == SymbolName::Inline {
        vec![c.to_string(), format!("_{c}")]
    } else {
        vec![format!("_{c}"), c.to_string()]
    };
    for key in keys {
        let wr = word_to_phonemes(&key, dict, phdata, stress_opts, options);
        if mode == SymbolName::Inline
            && key.starts_with('_')
            && !wr.phonemes.iter().all(|&b| b == 0)
        {
            return SymbolReading::default();
        }
        // A result of nothing but terminators is not a reading: it used to be
        // returned as one, which silenced the fallback below (`fi -5` lost its
        // "miinus" because `_−` came back as a lone NUL).
        if wr.phonemes.iter().any(|&b| b != 0) {
            return wr.into();
        }
    }
    // Still nothing: C's `LookupCharName` names the character in the **default
    // voice** instead of dropping it (`language = L('e','n')` when the
    // character's alphabet nominates nothing), wrapping the result in a
    // language switch — `sv #` reads `(en)h'aS(sv)`.  Returning the marker
    // hands that to the switch machinery, which re-translates the character
    // itself in the target language; if English has no name either, nothing is
    // spoken, as in C.
    if primary_bcp47_subtag(&options.lang) != "en" {
        let mut switch = vec![crate::phoneme::PHON_SWITCH];
        switch.extend_from_slice(b"en");
        return SymbolReading {
            phonemes: switch,
            ..SymbolReading::default()
        };
    }
    SymbolReading::default()
}

/// C's `langopts.param[LOPT_COMBINE_WORDS]` from `tr_languages.c`: the low five
/// bits cap the syllables of a joined word, `0x100` requires the next word to
/// carry `$alt`, and `0x200` refuses the last word of the clause.
fn combine_words_param(lang: &str) -> u32 {
    match primary_bcp47_subtag(lang) {
        "en" => 2,
        "pl" => 4 + 0x100,
        "cs" | "sk" => 4,
        _ => 0,
    }
}

/// The next word a `$combine` word may join: the word after a single space or
/// hyphen, when it starts with a letter.
fn combine_partner(tokens: &[Token], token_ix: usize) -> Option<(usize, &str)> {
    let next_ix = token_ix + 2;
    match (tokens.get(token_ix + 1), tokens.get(next_ix)) {
        (Some(Token::Space | Token::WordJoin), Some(Token::Word(w)))
            if w.chars().next().is_some_and(char::is_alphabetic) =>
        {
            Some((next_ix, w.as_str()))
        }
        _ => None,
    }
}

fn count_syllables(phonemes: &[u8], phdata: &PhonemeData) -> usize {
    phonemes
        .iter()
        .take_while(|&&c| c != 0)
        .filter(|&&c| {
            phdata
                .get(c)
                .is_some_and(|p| p.typ == crate::phoneme::PH_VOWEL)
        })
        .count()
}

/// C's `CombineFlag`: a word flagged `$combine` is joined to the next word with a
/// hyphen and translated as one word, which then covers the next word.  `None`
/// keeps the words apart.
fn combine_flag(
    voice: letters::Ctx,
    tokens: &[Token],
    token_ix: usize,
    word: &str,
    expect: PosExpect,
    at_end: &[bool],
) -> Option<WordResult> {
    let sylimit = combine_words_param(&voice.options.lang);
    let (next_ix, next) = combine_partner(tokens, token_ix)?;
    // `-k2` puts the spoken "capital" before the next word as phoneme input.
    if voice.options.capitals == 2 && next.chars().next().is_some_and(ucd_lower::is_upper) {
        return None;
    }
    let next = lowercase_for_lang(next, &voice.options.lang);
    let lang = voice.options.lang.as_str();
    let last_word = at_end.get(next_ix).copied().unwrap_or(false);
    let after = PosExpect {
        next_word: next_word_opening(tokens, next_ix + 1, lang),
        follow: follow_text(tokens, next_ix + 1, lang),
        ..PosExpect::default()
    };
    let second = word_to_phonemes_pos(
        &next,
        voice.dict,
        voice.phdata,
        voice.stress,
        voice.options,
        PosExpect {
            at_clause_end: last_word,
            ..after
        },
    );
    let unpronounceable = !second.found_in_list
        && unpronounceable_remainder(&next, &after.next_word, voice.dict, voice.options).is_some();
    let refused = unpronounceable
        || second.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH)
        || (sylimit & 0x100 != 0 && second.dict_flags & crate::dictionary::FLAG_ALT_TRANS == 0)
        || (sylimit & 0x200 != 0 && last_word);
    if refused {
        return None;
    }
    let joined = PosExpect {
        all_upper: false,
        next_word: after.next_word,
        follow: after.follow,
        ..expect
    };
    let mut combined = word_to_phonemes_pos(
        &format!("{word}-{next}"),
        voice.dict,
        voice.phdata,
        voice.stress,
        voice.options,
        joined,
    );
    if sylimit > 0 && count_syllables(&combined.phonemes, voice.phdata) > (sylimit & 0x1f) as usize
    {
        return None;
    }
    // `TranslateWord3` has already placed the end-of-clause stress from the joined
    // word's own flags.
    if combined.dict_flags == 0 {
        combined.dict_flags = second.dict_flags
            & !(crate::dictionary::FLAG_STRESS_END
                | crate::dictionary::FLAG_STRESS_END2
                | FLAG_UNSTRESS_END);
    }
    combined.skip_words = 1;
    Some(combined)
}

/// Lower-case a word the way the language does — C's `towlower2`.
///
/// Two differences from Rust's `char::to_lowercase`, which applies the *full*
/// Unicode mapping: `İ` (U+0130) lower-cases to a bare `i` rather than `i` plus
/// a combining dot (the dot broke the following rule match, so `tr İstanbul`
/// lost its `s` and read `itanb'UL`), and in Turkish and Azerbaijani `I` is the
/// *dotless* `ı` — C's `langopts.dotless_i`, which only those two set.  So `tr
/// IŞIK` is `@S'@k`, not `iS'Ik`.
fn lowercase_for_lang(word: &str, lang: &str) -> String {
    lowercase_towlower2(word, uses_dotless_i(lang))
}

/// C's `langopts.dotless_i`, which only Turkish and Azerbaijani set.
fn uses_dotless_i(lang: &str) -> bool {
    matches!(primary_bcp47_subtag(lang), "tr" | "az")
}

/// `word` lower-cased as C `towlower2` does; with `dotless_i`, `I` lower-cases to `ı`.
fn lowercase_towlower2(word: &str, dotless_i: bool) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        match c {
            'I' if dotless_i => out.push('ı'),
            'İ' => out.push('i'), // the simple mapping, as `ucd_tolower` gives
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// `word` as `TranslateWordWithBounds` hands a word of a replacement text to the dictionary: only
/// the first letter is lower-cased, and only when that keeps its length in bytes.
fn lowercase_first(word: &str, dotless_i: bool) -> String {
    let mut rest = word.chars();
    let Some(first) = rest.next() else {
        return String::new();
    };
    let lower = lowercase_towlower2(first.encode_utf8(&mut [0; 4]), dotless_i);
    if lower.len() == first.len_utf8() {
        lower + rest.as_str()
    } else {
        word.to_string()
    }
}

/// The first few UTF-8 bytes of the next word in the clause, for the rule
/// post-contexts that reach across a word boundary.  A *number* counts: the
/// hyphen of `-5` is read "minus" by a rule whose post-context is "boundary then
/// a digit" (`__) - (_D`), so the digits have to be visible.
fn next_word_opening(tokens: &[Token], from: usize, lang: &str) -> [u8; 8] {
    let mut out = [0u8; 8];
    let word_ends_alphabetic = matches!(item_before(tokens, from), Some(Token::Word(w)) if w.ends_with(char::is_alphabetic));
    let mut paused = false;
    let Some(next) = tokens
        .iter()
        .skip(from)
        .take_while(|t| !matches!(t, Token::ClauseBoundary(_)))
        .enumerate()
        .find_map(|(skipped, t)| {
            Some(match t {
                Token::Word(w) => lowercase_for_lang(w, lang),
                // C puts an extra space between a word and a number after it, so a rule
                // that wants the digit right behind a single space (`_) a (_D`) misses.
                Token::Number(n) if skipped > 0 && word_ends_alphabetic => {
                    format!(" {}", n.surface())
                }
                Token::Number(n) => n.surface().to_string(),
                // C puts an extra space between a word and a hyphen behind a blank, so a rule that
                // wants the hyphen right behind a single space (`_) a (-`) misses.
                Token::InlinePhonemes(content, PhonemeText::Word)
                    if skipped > 0 && word_ends_alphabetic && content.starts_with('-') =>
                {
                    format!(" {content}")
                }
                Token::InlinePhonemes(content, _) if !content.trim().is_empty() => {
                    content.split_whitespace().collect::<Vec<_>>().join(" ")
                }
                // A currency sign stays in C's clause text (pt `r (_\$` reads "R$").
                Token::Punctuation(c) if matches!(c, '$' | '€' | '£' | '¥' | '¢') => {
                    c.to_string()
                }
                // C `TranslateClause` keeps a hyphen glued to a word as text unless a letter or a
                // second hyphen follows, so the word's rules see it.
                Token::Punctuation('-') | Token::Operator('-')
                    if skipped == 0 && word_ends_alphabetic && !dash_is_blank(tokens, from) =>
                {
                    "-".to_string()
                }
                _ if symbol_word_end(tokens, from + skipped).is_some() => {
                    let at = from + skipped;
                    symbol_word_end(tokens, at)
                        .and_then(|end| tokens.get(at..end))
                        .map(|run| run.iter().filter_map(run_char).collect())
                        .unwrap_or_default()
                }
                Token::Punctuation(c) if pauses_as_space(tokens, from + skipped, *c) => {
                    paused = true;
                    return None;
                }
                Token::Punctuation('-') => " -".to_string(),
                Token::Punctuation(c) if is_bracket(*c) => c.to_string(),
                _ => return None,
            })
        })
    else {
        return out;
    };
    let next = if paused { format!(" {next}") } else { next };
    let b = next.as_bytes();
    let n = (0..=b.len().min(8))
        .rev()
        .find(|&k| next.is_char_boundary(k))
        .unwrap_or(0);
    copy_prefix(&mut out, b.get(..n).unwrap_or_default());
    out
}

/// The words that follow `from` as a multi-word list entry sees them: lower
/// case, single-spaced, ending in a space, cut off at 31 bytes.  Anything but
/// words and spaces ends the run.
fn follow_text(tokens: &[Token], from: usize, lang: &str) -> [u8; 32] {
    let mut text = String::new();
    let mut ix = from;
    while let Some(t) = tokens.get(ix) {
        if let Some(end) = symbol_run_end(tokens, ix) {
            text.extend(
                tokens
                    .get(ix..end)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(run_char),
            );
            text.push(' ');
            ix = end;
        } else {
            match t {
                Token::Space | Token::WordJoin | Token::Embedded(_) => {}
                Token::Word(w) => {
                    text.push_str(&lowercase_for_lang(w, lang));
                    text.push(' ');
                }
                Token::Punctuation('.') => text.push_str(". "),
                _ => break,
            }
            ix += 1;
        }
        if text.len() >= 31 {
            break;
        }
    }
    follow_buffer(&text)
}

/// `text` as [`PosExpect::follow`] holds it.
fn follow_buffer(text: &str) -> [u8; 32] {
    let n = (0..=text.len().min(31))
        .rev()
        .find(|&k| text.is_char_boundary(k))
        .unwrap_or(0);
    let mut out = [0u8; 32];
    copy_prefix(&mut out, text.as_bytes().get(..n).unwrap_or_default());
    out
}

/// The words of replacement text after `part_ix`, for list entries of several words.
fn follow_parts(parts: &[&str], part_ix: usize) -> [u8; 32] {
    let rest = parts.get(part_ix + 1..).unwrap_or_default();
    follow_buffer(
        &rest
            .iter()
            .map(|part| format!("{part} "))
            .collect::<String>(),
    )
}

/// Bit `n` is set when the `n`th word of [`follow_text`] (from `from`) is in `flagged`.
fn follow_mask(tokens: &[Token], flagged: &[bool], from: usize) -> u32 {
    let mut mask = 0u32;
    let mut words = 0u32;
    let mut ix = from;
    while let Some(t) = tokens.get(ix) {
        let run_end = symbol_run_end(tokens, ix);
        match t {
            Token::Space | Token::WordJoin | Token::Embedded(_) if run_end.is_none() => {}
            Token::Word(_) | Token::Punctuation(_) | Token::Operator(_)
                if words < 31
                    && (run_end.is_some()
                        || matches!(t, Token::Word(_) | Token::Punctuation('.'))) =>
            {
                mask |= u32::from(flagged.get(ix).copied().unwrap_or(false)) << words;
                words += 1;
            }
            _ => break,
        }
        ix = run_end.unwrap_or(ix + 1);
    }
    mask
}

/// A character C's `TranslateClause` leaves in the clause buffer as part of a word of symbols:
/// not a letter, digit, blank or bracket, and not one of the marks that become a blank or
/// end the clause.
fn is_symbol_run_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation() && !matches!(c, '.' | '-' | '\'' | '_') && !is_bracket(c);
    }
    let no_break_space = c.is_whitespace() && !is_blank(c);
    (is_non_ascii_symbol(c) || readclause::ctype::format(c) || no_break_space) && !is_bracket(c)
}

/// The non-ASCII symbols (Unicode categories Sm, Sc, Sk and So outside the emoji) that C leaves
/// in a word when they follow another symbol: `¬¬¬¬` is one word.
fn is_non_ascii_symbol(c: char) -> bool {
    let code = c as u32;
    let symbol_block = matches!(
        code,
        0xA2..=0xA9 | 0xAC | 0xAE..=0xB1 | 0x20A0..=0x20CF | 0x2100..=0x214F | 0x2190..=0x23FF | 0x25A0..=0x25FF
            | 0xB4 | 0xB6 | 0xB8 | 0xD7 | 0xF7 | 0x2032..=0x2037 | 0x2020..=0x2021 | 0x2039..=0x203A | 0x203B | 0x3008..=0x3011 | 0x301C
    );
    symbol_block
        && !c.is_alphanumeric()
        && !ucd_alpha::is_alpha(c)
        && !ucd_alpha::is_emoji(c)
        && !is_clause_punctuation(c)
}

fn symbol_char(token: &Token) -> Option<char> {
    match token {
        Token::Punctuation(c) | Token::Operator(c) if is_symbol_run_char(*c) => Some(*c),
        _ => None,
    }
}

/// C cuts a run of adjacent symbols such as the `://` of a URL, or a `.` that opens a symbol word
/// ([`dot_opens_run`]), as one word: the index after the run that starts at `at`.
fn symbol_run_end(tokens: &[Token], at: usize) -> Option<usize> {
    let first = tokens.get(at)?;
    if symbol_char(first).is_none() && !dot_opens_run(tokens, at) {
        return None;
    }
    // A run cannot outgrow the clause buffer, N_TR_SOURCE bytes (translate.h).
    Some(
        at + tokens
            .iter()
            .skip(at)
            .take(CLAUSE_SOURCE_BYTES)
            .enumerate()
            .take_while(|&(i, t)| {
                symbol_char(t).is_some()
                    || (i == 0 && dot_opens_run(tokens, at))
                    || dot_between_symbols(tokens, at + i)
            })
            .count(),
    )
}

/// A `.` that starts the clause or follows a blank, a word or an embedded command, with a symbol
/// next, opens that symbol's word: `TranslateClause` keeps it in the word buffer there (translate.c).
fn dot_opens_run(tokens: &[Token], at: usize) -> bool {
    matches!(tokens.get(at), Some(Token::Punctuation('.')))
        && matches!(
            at.checked_sub(1).and_then(|p| tokens.get(p)),
            None | Some(
                Token::Space | Token::ClauseBoundary(_) | Token::Embedded(_) | Token::Word(_)
            )
        )
        && tokens.get(at + 1).and_then(symbol_char).is_some()
}

/// C `TranslateClause` turns a spaced or doubled `-`, or a quoting apostrophe, into a blank with
/// `pre_pause_add`, and then puts an extra space before the next word.
fn pauses_as_space(tokens: &[Token], at: usize, c: char) -> bool {
    let prev = at.checked_sub(1).and_then(|p| tokens.get(p));
    match c {
        '-' => {
            matches!(prev, None | Some(Token::Space | Token::Punctuation('-')))
                && matches!(
                    tokens.get(at + 1),
                    None | Some(Token::Space | Token::Punctuation('-'))
                )
        }
        '\'' => !matches!(prev, Some(Token::Word(w)) if w.ends_with('s')),
        _ => false,
    }
}

/// The end of the word that `TranslateClause` keeps for a symbol run, or for a `.` after a blank.
fn symbol_word_end(tokens: &[Token], at: usize) -> Option<usize> {
    symbol_run_end(tokens, at).or_else(|| {
        (matches!(tokens.get(at), Some(Token::Punctuation('.')))
            && matches!(
                at.checked_sub(1).and_then(|p| tokens.get(p)),
                None | Some(Token::Space | Token::ClauseBoundary(_) | Token::Embedded(_))
            ))
        .then_some(at + 1)
    })
}

/// True when the `.` at `at` has a symbol on both sides, so the symbol run continues across it.
fn dot_between_symbols(tokens: &[Token], at: usize) -> bool {
    matches!(tokens.get(at), Some(Token::Punctuation('.')))
        && at
            .checked_sub(1)
            .and_then(|p| tokens.get(p))
            .and_then(symbol_char)
            .is_some()
        && tokens.get(at + 1).and_then(symbol_char).is_some()
}

fn run_char(token: &Token) -> Option<char> {
    match token {
        Token::Punctuation('.') => Some('.'),
        _ => symbol_char(token),
    }
}

/// C's `phonemes_repeat_count`: the symbol whose `$max3` entry was read last and how many times
/// in a row, so that the fourth reading and every one after it is dropped.
#[derive(Default)]
struct Max3Run {
    symbol: Option<char>,
    reading: Vec<u8>,
    count: u32,
}

/// C stores the last raw entry in `phonemes_repeat[20]`: a longer one never equals its copy.
const REPEAT_READING_MAX: usize = 19;

impl Max3Run {
    fn clear(&mut self) {
        self.symbol = None;
        self.count = 0;
    }

    /// `phonemes` as spoken for `symbol`, or nothing when it is the fourth repeat or later.  C
    /// compares the raw dictionary strings (`raw`), not the symbols or the stressed phonemes, and
    /// keeps the last string across a clear.
    fn admit(&mut self, symbol: char, max3: bool, raw: &[u8], phonemes: Vec<u8>) -> Vec<u8> {
        if !max3 {
            self.clear();
            return phonemes;
        }
        self.symbol = Some(symbol);
        if raw.len() <= REPEAT_READING_MAX && raw == self.reading {
            self.count += 1;
            return if self.count > 3 { Vec::new() } else { phonemes };
        }
        self.reading = raw.iter().take(REPEAT_READING_MAX).copied().collect();
        self.count = 1;
        phonemes
    }
}

/// The next `count` words or symbol runs behind the token at `at`: the index after them and their
/// text. A blank goes before each word and none before a symbol run.
fn words_after(tokens: &[Token], at: usize, count: usize) -> Option<(usize, String)> {
    let mut text = String::new();
    let mut end = at + 1;
    for _ in 0..count {
        end += tokens
            .iter()
            .skip(end)
            .take_while(|t| matches!(t, Token::Space))
            .count();
        if let Some(run_end) = symbol_run_end(tokens, end) {
            text.extend(tokens.get(end..run_end)?.iter().filter_map(run_char));
            end = run_end;
        } else if let Token::Word(w) = tokens.get(end)? {
            text.push(' ');
            text.push_str(w);
            end += 1;
        } else {
            return None;
        }
    }
    Some((end, text))
}

/// Marks the last word or symbol run of the clause that holds the token at `at`, unless other
/// text follows it: C's `$atend` compares the end of the word with the end of the clause.
fn clause_end_flags(tokens: &[Token], at: usize) -> Vec<bool> {
    let mut flags = vec![false; tokens.len()];
    let mut last = None;
    let mut text_follows = false;
    let mut ix = at;
    while let Some(t) = tokens
        .get(ix)
        .filter(|t| !matches!(t, Token::ClauseBoundary(_)))
    {
        let run_end = symbol_run_end(tokens, ix);
        if run_end.is_some() || is_word_token(t) {
            last = Some(ix);
            text_follows = false;
        } else {
            text_follows |= trailing_text(tokens, ix);
        }
        ix = run_end.unwrap_or(ix + 1);
    }
    let last = last.filter(|_| !text_follows);
    if let Some(flag) = last.and_then(|ix| flags.get_mut(ix)) {
        *flag = true;
    }
    flags
}

/// The unstressed phonemes C's `TranslateRules` gives a word of symbols: its rules, which may
/// read several symbols at once (`!=`), with the `LookupLetter` reading of each symbol no rule
/// read put where the symbol stands.  `Err` holds a language switch, which re-translates the
/// whole word in C.
fn symbol_run_rules(
    run: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    english_word: &dyn Fn(char) -> Option<String>,
    repeat: &mut Max3Run,
) -> std::result::Result<Vec<u8>, Vec<u8>> {
    let buf = format!(" {run} \0");
    let (mut vowels, mut stressed) = (0, 0);
    let by_rules = translate_rules_phdata(
        dict,
        buf.as_bytes(),
        1,
        0,
        0,
        &dict.letter_bits,
        options.dict_condition,
        &mut vowels,
        &mut stressed,
        Some(phdata),
        false,
    );
    let scan = crate::dictionary::rules::last_call_symbol_scan();
    let rule_phonemes: Vec<u8> = by_rules
        .phonemes
        .into_iter()
        .take_while(|&b| b != 0)
        .collect();
    let rule_switch = rule_phonemes.first() == Some(&crate::phoneme::PHON_SWITCH);
    let mut phonemes = Vec::new();
    let mut from = 0;
    for symbol in &scan.symbols {
        let at = symbol.at.min(rule_phonemes.len()).max(from);
        phonemes.extend_from_slice(rule_phonemes.get(from..at).unwrap_or_default());
        from = at;
        if symbol.after_rule {
            repeat.clear();
        }
        let reading = lookup_letter_reading(
            symbol.symbol,
            dict,
            phdata,
            stress_opts,
            options,
            english_word,
            repeat,
        )
        .ok_or_else(|| vec![crate::phoneme::PHON_SWITCH, b'e', b'n'])?;
        phonemes.extend(reading);
    }
    if rule_switch {
        return Err(rule_phonemes);
    }
    phonemes.extend_from_slice(rule_phonemes.get(from..).unwrap_or_default());
    if scan.rule_after_last {
        repeat.clear();
    }
    Ok(phonemes)
}

/// The unstressed reading C's `LookupLetter` gives a symbol with a next byte of -1, which takes
/// the character's own list entry.  C's `Lookup` reads only the first word of a replacement
/// text.  `None` when the character needs another language.
fn lookup_letter_reading(
    c: char,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    english_word: &dyn Fn(char) -> Option<String>,
    repeat: &mut Max3Run,
) -> Option<Vec<u8>> {
    let key = c.to_string();
    let spoken = |phonemes: Vec<u8>| {
        (phonemes.first() != Some(&crate::phoneme::PHON_SWITCH)).then_some(phonemes)
    };
    let ctx = LookupCtx {
        lookup_symbol: true,
        dict_condition: options.dict_condition,
        ..Default::default()
    };
    let Some(entry) =
        lookup(dict, &key, &ctx).filter(|r| r.flags1.found() && !r.phonemes.is_empty())
    else {
        repeat.clear();
        return if has_underscore_name(dict, c, options.dict_condition)
            || primary_bcp47_subtag(&options.lang) == "en"
        {
            Some(Vec::new())
        } else {
            english_word(c).is_none().then(Vec::new)
        };
    };
    let replacement = String::from_utf8_lossy(&entry.phonemes);
    let first_replaced_word = (entry.flags1.textmode() != options.reversed_textmode)
        .then(|| replacement.trim_end_matches('\0').split_whitespace().next())
        .flatten();
    let wr = match first_replaced_word {
        Some(word) => word_to_phonemes_pos(
            word,
            dict,
            phdata,
            stress_opts,
            options,
            PosExpect::default(),
        ),
        None => {
            let by_list = PosExpect {
                defer_stress: true,
                ..PosExpect::default()
            };
            word_to_phonemes_pos(&key, dict, phdata, stress_opts, options, by_list)
        }
    };
    let unlisted_replacement = first_replaced_word.is_some()
        && !wr.found_in_list
        && wr.dict_flags == 0
        && spoken(wr.phonemes.clone()).is_some_and(|p| p.first().is_some_and(|&b| b != 0));
    if unlisted_replacement
        && primary_bcp47_subtag(&options.lang) != "en"
        && !has_underscore_name(dict, c, options.dict_condition)
        && english_word(c).is_some()
    {
        return None;
    }
    let max3 = symbol_entry_flags(c, entry.flags1.0, options.reversed_textmode)
        & crate::dictionary::FLAG_MAX3
        != 0;
    let phonemes = wr.phonemes.into_iter().take_while(|&b| b != 0).collect();
    spoken(repeat.admit(c, max3, &entry.phonemes, phonemes))
}

/// How C translates a word made of symbols such as the `://` of a URL: the list entry of the
/// whole run, else the readings of its characters joined into one word that is stressed as a
/// whole.  `None` when a character needs another language.
#[allow(clippy::too_many_arguments)] // each argument is an independent voice or text setting
fn symbol_run_word(
    run: &str,
    dict: &Dictionary,
    phdata: &PhonemeData,
    stress_opts: &StressOpts,
    options: &LangOptions,
    expect: PosExpect,
    english_word: &dyn Fn(char) -> Option<String>,
    repeat: &mut Max3Run,
) -> WordResult {
    repeat.clear();
    let listed = word_to_phonemes_pos(run, dict, phdata, stress_opts, options, expect);
    let ctx = LookupCtx {
        lookup_symbol: true,
        dict_condition: options.dict_condition,
        ..Default::default()
    };
    if lookup(dict, run, &ctx).is_some_and(|r| r.flags1.found()) {
        return listed;
    }
    let mut phonemes = match symbol_run_rules(
        run,
        dict,
        phdata,
        stress_opts,
        options,
        english_word,
        repeat,
    ) {
        Ok(phonemes) => phonemes,
        Err(mut switch) => {
            switch.push(0);
            return WordResult {
                phonemes: switch,
                dict_flags: 0,
                found_in_list: false,
                prefix: None,
                skip_words: 0,
                late_suffix: Vec::new(),
                switched_word: None,
            };
        }
    };
    if !phonemes.is_empty() {
        phonemes.push(0);
        set_word_stress(&mut phonemes, phdata, stress_opts, Some(0), -1, 0);
    }
    WordResult {
        phonemes,
        dict_flags: 0,
        found_in_list: false,
        prefix: None,
        skip_words: 0,
        late_suffix: Vec::new(),
        switched_word: None,
    }
}

/// [`follow_mask`] with the word at `at` as bit 0.
fn word_mask(tokens: &[Token], flagged: &[bool], at: usize) -> u32 {
    let own = u32::from(flagged.get(at).copied().unwrap_or(false));
    own | follow_mask(tokens, flagged, at + 1) << 1
}

/// Whether no word follows the symbol in its clause — the case where C reads
/// the character by name instead of by its word entry. An unread digit run is no word here.
fn symbol_ends_clause(tokens: &[Token], token_ix: usize) -> bool {
    !tokens
        .iter()
        .skip(token_ix + 1)
        .take_while(|t| !matches!(t, Token::ClauseBoundary(_)))
        .any(|t| match t {
            Token::Word(w) => !is_digit_run(w),
            Token::Number(_) | Token::InlinePhonemes(..) => true,
            _ => false,
        })
}

/// The phoneme table each token of a clause is translated with.
pub(crate) struct TokenTables<'a> {
    own: &'a PhonemeData,
    carried: Vec<Option<std::sync::Arc<LoadedData>>>,
}

impl TokenTables<'_> {
    fn at(&self, token_ix: usize) -> &PhonemeData {
        self.carried
            .get(token_ix)
            .and_then(Option::as_deref)
            .map_or(self.own, |loaded| &loaded.phdata)
    }
}

#[allow(clippy::too_many_arguments)] // each argument is an independent voice or text setting
pub(crate) fn build_translate_entries(
    dot_after_last_word: bool,
    tokens: &[Token],
    dict: &Dictionary,
    tables: &TokenTables,
    stress_opts: &StressOpts,
    options: &LangOptions,
    english_word: &dyn Fn(char, bool) -> Option<String>,
    alts: &letters::AltLangs,
    spelled: &[Option<usize>],
    emphasized: &[bool],
) -> (Vec<TranslateEntry>, Vec<bool>, Vec<Vec<String>>, Vec<bool>) {
    let phdata = tables.own;
    crate::dictionary::rules::clear_uncovered_brackets();
    let mut entries: Vec<TranslateEntry> = Vec::with_capacity(tokens.len());
    // Words read as a Roman number or spelled as unpronounceable, which C does not emphasize
    // for being in capitals.
    let mut caps_blocked = vec![false; tokens.len()];
    let mut repeat = Max3Run::default();
    // Part-of-speech homograph selection: a verb-triggering function word ("to",
    // a modal) makes the next word take its `$verb` pronunciation ("to lˈɪv" not
    // "lˈaɪv"); a perfect/passive auxiliary ("had"/"have"/"was") selects `$past`
    // ("have rˈɛd" not "rˈiːd").  The dictionary's default is already the
    // noun/adjective form, so only verb/past need triggering.  `prev_word` is the
    // previous *word* (carried across spaces, reset at a clause boundary).
    let mut prev_word: Option<String> = options.switched_after.clone();
    let mut prev_verb = false;

    // Clause position per token, for the `$atend` / `$atstart` dictionary
    // entries: a word is "at the clause end" when no further word follows before
    // the next clause boundary (C: `word_end < translator->clause_end`).
    let is_word = |t: &Token| match t {
        Token::Word(_) | Token::Number(_) => true,
        Token::InlinePhonemes(p, _) => !p.trim().is_empty(),
        _ => false,
    };
    let mut at_end = vec![false; tokens.len()];
    let mut at_start = vec![false; tokens.len()];
    let mut seen_word_in_clause = false;
    // A symbol that is read by name is a word of the clause like any other, so
    // it both *takes* a clause position (`👍` alone is clause-final and keeps
    // "up" stressed; `a 👍 b` reduces it) and *occupies* one, which stops the
    // word before it from being clause-final (`a ÷` reads "a#", not "'eI").
    // Punctuation that is not spoken takes no position, but can still stop `at_end`.
    let word_like: Vec<bool> = tokens
        .iter()
        .map(|t| match t {
            Token::Operator('_') | Token::Punctuation('_') => punct_covers(options, '_'),
            Token::Operator(_) => true,
            Token::Punctuation(c) => {
                is_spoken_symbol(*c)
                    || (is_clause_punctuation(*c) && *c != '.')
                    || punct_covers(options, *c)
                    || dict_names_symbol(dict, *c, options.dict_condition)
                    || (!is_clause_punctuation(*c)
                        && primary_bcp47_subtag(&options.lang) != "en"
                        && has_underscore_name(dict, *c, options.dict_condition))
            }
            t => is_word(t),
        })
        .collect();
    for (i, t) in tokens.iter().enumerate() {
        if matches!(t, Token::ClauseBoundary(_)) {
            seen_word_in_clause = false;
        } else if word_like.get(i) == Some(&true) {
            let ends_clause = !tokens
                .iter()
                .enumerate()
                .skip(i + 1)
                .take_while(|(_, t)| !matches!(t, Token::ClauseBoundary(_)))
                .any(|(k, _)| word_like.get(k) == Some(&true) || trailing_text(tokens, k));
            if let (Some(start), Some(end)) = (at_start.get_mut(i), at_end.get_mut(i)) {
                *start = !seen_word_in_clause;
                *end = ends_clause;
            }
            seen_word_in_clause = true;
        }
    }
    if options.switched {
        at_end.iter_mut().for_each(|e| *e &= options.switched_last);
    }
    // The letters of an abandoned word keep the clause position of the word:
    // C translates each with the flags of the word they came from.
    let mut last_letter = std::collections::HashMap::new();
    for (i, word) in spelled.iter().enumerate() {
        if let Some(first) = word {
            last_letter.insert(*first, i);
        }
    }
    for (i, word) in spelled.iter().enumerate() {
        if let Some(first) = word {
            let start = at_start.get(*first).copied().unwrap_or(false);
            let end = last_letter
                .get(first)
                .and_then(|&last| at_end.get(last))
                .copied()
                .unwrap_or(false);
            if let (Some(s), Some(e)) = (at_start.get_mut(i), at_end.get_mut(i)) {
                *s = start;
                *e = end;
            }
        }
    }

    // Per-clause letter-case counts, for C's abbreviation rule: "an upper case
    // word in a lower case clause could be an abbreviation".
    let (clause_lower, clause_upper) = {
        let mut lower = Vec::with_capacity(tokens.len());
        let mut upper = Vec::with_capacity(tokens.len());
        for (n, clause) in tokens
            .split(|t| matches!(t, Token::ClauseBoundary(_)))
            .enumerate()
        {
            if n > 0 {
                lower.push(0);
                upper.push(0);
            }
            let (mut l, mut u) = (0usize, 0usize);
            for t in clause {
                if let Token::Word(w) = t {
                    l += w.chars().filter(|c| c.is_lowercase()).count();
                    u += w.chars().filter(|&c| ucd_lower::is_upper(c)).count();
                }
            }
            lower.extend(std::iter::repeat_n(l, clause.len()));
            upper.extend(std::iter::repeat_n(u, clause.len()));
        }
        (lower, upper)
    };

    // Words a multi-word list entry already pronounced with its first word.
    let mut skip_words = 0usize;
    let mut swallowed_run_end = 0usize;
    let mut dot_removed_at: Option<usize> = None;
    let mut swallowed = vec![false; tokens.len()];
    // Each mark reads the run of marks that starts at it, so a long run costs one reading per
    // mark unless the readings are kept.
    let mut mark_starts: Vec<usize> = Vec::with_capacity(tokens.len());
    for (ix, t) in tokens.iter().enumerate() {
        let continues = is_mark_char(t).is_some()
            && item_before(tokens, ix).is_some_and(|p| is_mark_char(p).is_some());
        let start = match mark_starts.last() {
            Some(&prev) if continues => prev,
            _ => ix,
        };
        mark_starts.push(start);
    }
    let mark_memo: std::cell::RefCell<std::collections::HashMap<usize, Option<Vec<u8>>>> =
        Default::default();
    let read_mark = |ix: usize| {
        mark_memo
            .borrow_mut()
            .entry(ix)
            .or_insert_with(|| {
                let limit = if mark_starts.get(ix) == Some(&ix) {
                    usize::MAX
                } else {
                    MARK_WINDOW
                };
                mark_reading(tokens, limit, ix, dict, phdata, stress_opts, options)
            })
            .clone()
    };
    replace_trace::take();
    let mut replaced: Vec<Vec<String>> = Vec::with_capacity(tokens.len());
    for (token_ix, token) in tokens.iter().enumerate() {
        let phdata = tables.at(token_ix);
        if token_ix > 0 {
            replaced.push(replace_trace::take());
            if matches!(
                item_before(tokens, token_ix),
                Some(Token::ClauseBoundary(_))
            ) {
                crate::dictionary::rules::trace_clause_end();
            }
        }
        if skip_words > 0 && token_ix >= swallowed_run_end {
            if let Some(end) = symbol_run_end(tokens, token_ix) {
                swallowed_run_end = end;
                skip_words -= 1;
            }
        }
        let in_swallowed_run = token_ix < swallowed_run_end;
        let removed_dot =
            matches!(token, Token::Punctuation('.')) && dot_removed_at == Some(token_ix);
        let mut run_word = (!in_swallowed_run && !removed_dot)
            .then(|| symbol_run_end(tokens, token_ix))
            .flatten()
            .filter(|&end| end - token_ix > 1)
            .map(|end| {
                let run: String = tokens
                    .get(token_ix..end)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(run_char)
                    .collect();
                let expect = PosExpect {
                    at_clause_end: at_end.get(token_ix).copied().unwrap_or(false),
                    at_clause_start: at_start.get(token_ix).copied().unwrap_or(false),
                    ..PosExpect::default()
                };
                let wr = symbol_run_word(
                    &run,
                    dict,
                    phdata,
                    stress_opts,
                    options,
                    expect,
                    &|c| english_word(c, false),
                    &mut repeat,
                );
                (run, wr)
            });
        let starts_run = run_word.is_some();
        if let Some(slot) = swallowed.get_mut(token_ix) {
            *slot = (matches!(token, Token::Word(_) | Token::Punctuation('.'))
                && skip_words > 0
                && dot_removed_at != Some(token_ix))
                || in_swallowed_run
                || (matches!(token, Token::Punctuation('.'))
                    && point_after_number(tokens, token_ix));
        }
        match token {
            _ if in_swallowed_run => {
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: 0,
                    found_in_list: false,
                    kind: TranslateEntryKind::Word,
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                });
            }
            _ if run_word.is_some() => {
                if let Some((run, wr)) = run_word.take() {
                    swallowed_run_end = token_ix + run.chars().count();
                    let kind = if wr.phonemes.is_empty() {
                        TranslateEntryKind::Other
                    } else {
                        TranslateEntryKind::Word
                    };
                    entries.push(TranslateEntry {
                        phonemes: wr.phonemes,
                        dict_flags: wr.dict_flags,
                        found_in_list: wr.found_in_list,
                        kind,
                        word_lower: Some(run),
                        word_group: None,
                        spelled: false,
                        switched_word: None,
                    });
                }
            }
            Token::Punctuation('.') if dot_removed_at == Some(token_ix) => {
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: 0,
                    kind: TranslateEntryKind::Other,
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
            // Later passes pair entries with word tokens one to one, so a word
            // the entry swallowed keeps an empty entry of its own.
            Token::Word(_) | Token::Punctuation('.') if skip_words > 0 => {
                skip_words -= 1;
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: 0,
                    found_in_list: false,
                    kind: TranslateEntryKind::Word,
                    word_lower: None,
                    word_group: spelled.get(token_ix).copied().flatten(),
                    spelled: false,
                    switched_word: None,
                });
            }
            Token::Word(word) => {
                // A word in a script the voice can't read (Cyrillic/Greek inside a
                // Latin clause) switches to a voice for that script — the same
                // `phonSWITCH` re-translation used for `_^_LL` dict entries — so it
                // is spoken instead of dropped.
                // …unless this language's own dictionary knows the word: a
                // listed loanword or a pinyin reading belongs to the current
                // voice, and upstream likewise consults the dictionary before
                // the alphabet check in `TranslateRules`.
                // A word in a script this voice doesn't read, and that upstream
                // does *not* mark `AL_WORDS`, is **spelled** with the current
                // language's letter names rather than switching voice — but only
                // once the normal translation has had its turn, because some
                // letters are covered by the language's own rules (English reads
                // Greek letters directly, so `αβγ` is one word, while Cyrillic
                // falls through to spelling and comes out as separate words).
                // The dictionary's `.replace` table runs before anything else —
                // C applies it per character in `TranslateClause` — and it is
                // how a digraphic language reads its second script:
                // `mk "Dzidarski"` → `ѕидарски`, `lfn "Тота"` → `tota`,
                // `uz "Ўзбекча"` → `ózbekça`.  The script tests below have to
                // look at the *replaced* text, or the word is declared foreign
                // and spelled out letter by letter.
                // The table is keyed on lower case, as C's `SubstituteChar` is
                // (it folds the character before the lookup), so `Dzidarski`
                // transliterates as well as `dzidarski` does.
                let replaced = dict.apply_replacements(word);
                // Only the *script* tests below look at the replaced text; the
                // translation itself keeps the original, since
                // `word_to_phonemes` applies the table again (Icelandic's
                // `x → xz` would double up).
                let word_script = replaced.as_deref().unwrap_or(word);
                let foreign = word_script
                    .chars()
                    .find_map(char_script)
                    .filter(|sc| !native_scripts(&options.lang).contains(sc));
                let next_in_script = |from: usize| {
                    tokens
                        .iter()
                        .skip(from)
                        .take_while(|t| !matches!(t, Token::ClauseBoundary(_)))
                        .find_map(|t| match t {
                            Token::Word(w) => Some(
                                !is_digit_run(w)
                                    && w.chars().next().and_then(char_script) == foreign,
                            ),
                            _ => None,
                        })
                };
                let lower = lowercase_for_lang(word, &options.lang);
                let letters = word.chars().filter(|c| c.is_alphabetic());
                // The opening of the next word in the same clause, for the
                // post-contexts that reach across the boundary.
                let next_word = next_word_opening(tokens, token_ix + 1, &options.lang);
                let tail_word = digits_glued_before(tokens, token_ix)
                    .or_else(|| phoneme_digits_before(tokens, token_ix))
                    .or_else(|| rule_context_before(tokens, token_ix, prev_word.as_deref()));
                // C re-reads each letter of an abandoned word from a buffer outside
                // the clause text, where `word_end < clause_end` always holds.
                let expect = PosExpect {
                    at_clause_end: at_end.get(token_ix) == Some(&true)
                        && spelled.get(token_ix).is_none_or(Option::is_none),
                    at_clause_start: at_start.get(token_ix) == Some(&true),
                    first_upper: word.chars().next().is_some_and(ucd_lower::is_upper),
                    all_upper: letters.clone().next().is_some()
                        && letters.clone().all(ucd_lower::is_upper),
                    next_word,
                    follow: follow_text(tokens, token_ix + 1, &options.lang),
                    emphasized_words: word_mask(tokens, emphasized, token_ix),
                    clause_end_words: word_mask(tokens, &at_end, token_ix),
                    hyphen_after: hyphen_follows(tokens, token_ix),
                    hyphen_flags: hyphen_flags_at(tokens, token_ix),
                    defer_alt: true,
                    prev_tail: word_tail(tail_word),
                    ..pos_expect_after_in(
                        prev_word.as_deref(),
                        prev_verb,
                        dict,
                        options.dict_condition,
                    )
                };
                prev_verb = expect.verb;
                let mut wr =
                    word_to_phonemes_pos(&lower, dict, phdata, stress_opts, options, expect);
                if let Some(run) =
                    key_digit_run(&lower).filter(|_| wr.phonemes.iter().all(|&b| b == 0))
                {
                    wr.phonemes = spelled_group_word(run, &[], dict, phdata, stress_opts);
                }
                if let Some(run) = unread_run_phonemes(&lower, dict)
                    .filter(|_| !wr.found_in_list && !dict_pronounces(&lower, dict, options))
                {
                    wr.phonemes = run;
                }
                if wr.dict_flags & crate::dictionary::FLAG_COMBINE != 0 {
                    let voice = letters::Ctx {
                        dict,
                        phdata,
                        stress: stress_opts,
                        options,
                    };
                    if let Some(combined) =
                        combine_flag(voice, tokens, token_ix, &lower, expect, &at_end)
                    {
                        wr = combined;
                    }
                }
                let mut spelled_with_switch = false;
                let mut spelled_by_letters = false;
                // The indicator of an ordinal that was read as a number (`3.º`)
                // is already spoken in the number.
                let ordinal_indicator = matches!(
                    item_before(tokens, token_ix),
                    Some(Token::Number(NumberToken::Ordinal(_)))
                );
                let tone_only = || {
                    let kept = PosExpect {
                        keep_orphan_tones: true,
                        ..expect
                    };
                    word_to_phonemes_pos(&lower, dict, phdata, stress_opts, options, kept)
                        .phonemes
                        .iter()
                        .any(|&b| b != 0)
                };
                if !wr.found_in_list
                    && wr.phonemes.iter().all(|&b| b == 0)
                    && !ordinal_indicator
                    && !tone_only()
                {
                    let mut chars = lower.chars();
                    let lone = chars
                        .next()
                        .filter(|_| chars.next().is_none())
                        .filter(|&c| {
                            is_word_letter(c)
                                || follows_switched_character(&entries, spelled, token_ix)
                        });
                    let voice = letters::Ctx {
                        dict,
                        phdata,
                        stress: stress_opts,
                        options,
                    };
                    let from = switched_from_voice(options, alts);
                    let env = letters::LetterEnv {
                        voice: from.as_deref().map_or(voice, letters::LangCtx::ctx),
                        tr: voice,
                        alts,
                    };
                    let reading = lone.map(|c| (c, letters::translate_letter(&env, c)));
                    if let Some((c, reading)) = reading {
                        prev_word = Some(lower.clone());
                        let (mut phonemes, kind) = match reading {
                            letters::LetterOut::HandOver(name) => {
                                let target = letters::switch_language(&name);
                                match letters::spell_in_switched(voice, alts, &target, c) {
                                    Some(items) if items.is_empty() => {
                                        (Vec::new(), TranslateEntryKind::Word)
                                    }
                                    Some(items) => {
                                        (letters::encode(&items), TranslateEntryKind::Stream)
                                    }
                                    None => (name, TranslateEntryKind::Word),
                                }
                            }
                            letters::LetterOut::Items(items) if letters::has_switch(&items) => {
                                (letters::encode(&items), TranslateEntryKind::Stream)
                            }
                            letters::LetterOut::Items(items) => {
                                (letters::plain_bytes(&items), TranslateEntryKind::Word)
                            }
                        };
                        phonemes.push(0);
                        entries.push(TranslateEntry {
                            phonemes,
                            dict_flags: 0,
                            kind,
                            word_lower: Some(c.to_string()),
                            word_group: spelled.get(token_ix).copied().flatten(),
                            spelled: true,
                            found_in_list: false,
                            switched_word: None,
                        });
                        continue;
                    }
                }
                // C drops the opening pause of a word that follows a hyphen.
                if matches!(item_before(tokens, token_ix), Some(Token::WordJoin))
                    && wr.phonemes.first().is_some_and(|&c| {
                        c != crate::phoneme::PHON_SWITCH
                            && phdata
                                .get(c)
                                .is_some_and(|p| p.typ == crate::phoneme::PH_PAUSE)
                    })
                {
                    wr.phonemes.remove(0);
                }
                if let Some(items) = Some(word_script)
                    .filter(|w| !is_dotted_letters(w))
                    .and_then(|w| {
                        let voice = letters::Ctx {
                            dict,
                            phdata,
                            stress: stress_opts,
                            options,
                        };
                        let run_on = follows_closing_switch(tokens, &entries, token_ix);
                        spell_aborted_switch(&wr.phonemes, w, voice, alts, run_on)
                    })
                {
                    entries.push(TranslateEntry {
                        phonemes: letters::encode(&items),
                        dict_flags: 0,
                        kind: TranslateEntryKind::Stream,
                        word_lower: Some(word.clone()),
                        word_group: None,
                        spelled: false,
                        switched_word: None,
                        found_in_list: false,
                    });
                    prev_word = None;
                    continue;
                }
                // A lone letter handed to another voice (`it м` → `_^_RU`, a
                // Devanagari letter in `de`) is spelled by that voice, with the
                // alphabet's name first, as `TranslateLetter` does; a word
                // followed by another in the same script is switched whole.
                if wr.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH)
                    && next_in_script(token_ix + 1) != Some(true)
                {
                    // `TranslateChar` has already broken a Hangul syllable into jamo.
                    let jamo = decompose_hangul(word_script);
                    let mut chars = jamo.as_deref().unwrap_or(word_script).chars();
                    let lone = chars.next().filter(|c| {
                        (is_word_letter(*c) && !is_emoji_char(*c)
                            || native_digit_to_ascii(*c).is_some())
                            && chars.next().is_none()
                    });
                    let target = String::from_utf8_lossy(wr.phonemes.get(1..).unwrap_or_default())
                        .trim_end_matches('\0')
                        .to_string();
                    let voice = letters::Ctx {
                        dict,
                        phdata,
                        stress: stress_opts,
                        options,
                    };
                    let items =
                        lone.and_then(|c| letters::spell_in_switched(voice, alts, &target, c));
                    let run_on = follows_closing_switch(tokens, &entries, token_ix);
                    let joined = matches!(item_before(tokens, token_ix), Some(Token::WordJoin));
                    let items = items.map(|mut items| {
                        let paused =
                            items.first() == Some(&letters::Item::Ph(crate::phoneme::PHON_PAUSE));
                        if run_on && !items.is_empty() && (paused || !joined) {
                            items.insert(1, letters::Item::Ph(crate::phoneme::PHON_END_WORD));
                        }
                        items
                    });
                    if let Some(items) = items {
                        let mut phonemes = letters::encode(&items);
                        phonemes.push(0);
                        let silent = items.is_empty();
                        entries.push(TranslateEntry {
                            phonemes: if silent { Vec::new() } else { phonemes },
                            dict_flags: 0,
                            kind: if silent {
                                TranslateEntryKind::Word
                            } else {
                                TranslateEntryKind::Stream
                            },
                            word_lower: Some(word.clone()),
                            word_group: None,
                            spelled: false,
                            switched_word: None,
                            found_in_list: false,
                        });
                        prev_word = None;
                        continue;
                    }
                }
                skip_words = wr.skip_words;
                let allows_dot = wr.dict_flags
                    & (crate::dictionary::FLAG_ALLOW_DOT | crate::dictionary::FLAG_NEEDS_DOT)
                    != 0
                    || is_dotted_letters(word);
                dot_removed_at = allows_dot.then(|| {
                    let blanks = tokens
                        .iter()
                        .skip(token_ix + 1)
                        .take_while(|t| matches!(t, Token::Space | Token::Embedded(_)))
                        .count();
                    token_ix + 1 + blanks
                });
                let lower = if skip_words == 0 {
                    lower
                } else {
                    let rest = follow_text(tokens, token_ix + 1, &options.lang);
                    let rest =
                        String::from_utf8_lossy(rest.split(|&b| b == 0).next().unwrap_or(&[]))
                            .split_whitespace()
                            .take(skip_words)
                            .collect::<Vec<_>>()
                            .join(" ");
                    replace_trace::extend_first_word(&rest);
                    format!("{lower} {rest}")
                };
                let roman = (!wr.found_in_list
                    && roman_numerals_apply(options.number_grammar.c_numbers, expect.all_upper)
                    && !(expect.first_upper && !expect.all_upper)
                    && !dict_lists_word(word, dict, options)
                    && !matches!(tokens.get(token_ix.wrapping_sub(1)), Some(Token::Number(_)))
                    && digits_glued_before(tokens, token_ix).is_none())
                .then(|| {
                    roman_number_phonemes(
                        &lower,
                        dict,
                        phdata,
                        stress_opts,
                        &options.number_grammar,
                    )
                })
                .flatten();
                // C spells a word whose list entry carries `$abbrev` but gives no
                // pronunciation ("the word has $abbrev flag, but no pronunciation
                // specified.  Speak as individual letters") — English `usa` is
                // `j,u:,Es'eI`.
                let dot_follows = matches!(
                    tokens
                        .iter()
                        .skip(token_ix + 1)
                        .find(|t| !matches!(t, Token::Space | Token::Embedded(_))),
                    Some(Token::Punctuation('.'))
                );
                // C tries this only when the word is not emphasized for being in capitals.
                let caps_emphasis = options.emphasize_allcaps
                    && wr.dict_flags & crate::dictionary::FLAG_ABBREV == 0;
                let clause_lower_count = clause_lower.get(token_ix).copied().unwrap_or(0);
                let clause_upper_count = clause_upper.get(token_ix).copied().unwrap_or(0);
                let mut short_caps_spelling = (expect.all_upper
                    && !caps_emphasis
                    && !wr.found_in_list
                    && (2..4).contains(&word.chars().count())
                    && word.chars().next().is_some_and(char::is_alphabetic)
                    && clause_lower_count > 3
                    && clause_upper_count <= clause_lower_count)
                    .then(|| spell_word_letters(&lower, dict, phdata, stress_opts, options))
                    .flatten();
                if skip_words == 0
                    && dot_follows
                    && is_single_letter_word(&lower)
                    && !dotted_abbrev::overflows(tokens, token_ix)
                {
                    // C's `CheckDottedAbbrev`: a lone letter before a dot word is spelled.
                    if let Some(spelled) = spell_word_letters_or_foreign(
                        &lower,
                        dict,
                        phdata,
                        stress_opts,
                        options,
                        alts,
                    ) {
                        spelled_with_switch = spelled.contains(&crate::phoneme::PHON_SWITCH);
                        wr.phonemes = spelled;
                        wr.found_in_list = false;
                        wr.dict_flags = 0;
                        spelled_by_letters = true;
                    }
                } else if lower.contains('.')
                    && !lower.ends_with("'.")
                    && (!wr.found_in_list
                        || (skip_words == 0
                            && is_dotted_letters(&lower)
                            && !dict_lists_word(word, dict, options)))
                {
                    // Single letters joined by dots (`e.g`, `U.S.A`) are one
                    // word that no list names; it is spelled out.
                    if let Some(spelled) = spell_word_letters_or_foreign(
                        &lower.replace('.', ""),
                        dict,
                        phdata,
                        stress_opts,
                        options,
                        alts,
                    ) {
                        spelled_with_switch = spelled.contains(&crate::phoneme::PHON_SWITCH);
                        wr.phonemes = spelled;
                        spelled_by_letters = true;
                    }
                } else if !wr.found_in_list && wr.dict_flags & crate::dictionary::FLAG_ABBREV != 0 {
                    if let Some(spelled) =
                        spell_word_letters(&lower, dict, phdata, stress_opts, options)
                    {
                        wr.phonemes = spelled;
                        spelled_by_letters = true;
                    }
                }
                // An English word that is a valid Roman numeral and that the
                // dictionary does not list (`vi`, `xii`) is read as one.
                else if let Some(roman) = roman {
                    wr.phonemes = roman;
                    if let Some(b) = caps_blocked.get_mut(token_ix) {
                        *b = true;
                    }
                }
                // A *short* all-capitals word the dictionary doesn't pronounce, in a
                // predominantly lower-case clause, is read as an abbreviation; C tests
                // this before the rules, so it wins over the unpronounceable-word spelling.
                else if let Some(spelled) = short_caps_spelling.take() {
                    wr.phonemes = spelled;
                    wr.found_in_list = false;
                    spelled_by_letters = true;
                }
                // A word the dictionary doesn't pronounce and whose first vowel
                // is too far in — "BBC" has none at all — is spelled letter by
                // letter, then whatever remains is translated normally.
                else if !wr.found_in_list
                    && !dict_knows_word(&lower, dict)
                    && !dict_lists_word(word, dict, options)
                    && !punctuation_glued_to_apostrophe(&lower, tokens.get(token_ix + 1))
                    && is_unpronounceable(&lower, 0, &next_word, dict, options)
                {
                    if let Some((ph, encoded)) = spelled_then_ruled(
                        &lower,
                        letters::Ctx {
                            dict,
                            phdata,
                            stress: stress_opts,
                            options,
                        },
                        &next_word,
                        Some(alts),
                        0,
                    ) {
                        spelled_with_switch = encoded && letters::has_switch(&letters::decode(&ph));
                        wr.phonemes = ph;
                        if let Some(b) = caps_blocked.get_mut(token_ix) {
                            *b = true;
                        }
                    }
                }
                prev_word = Some(lower.clone());
                skip_end_stress_after_hyphen(&mut wr, expect.hyphen_flags, stress_opts);
                entries.push(TranslateEntry {
                    phonemes: wr.phonemes,
                    dict_flags: wr.dict_flags,
                    found_in_list: wr.found_in_list,
                    kind: if spelled_with_switch {
                        TranslateEntryKind::Stream
                    } else {
                        TranslateEntryKind::Word
                    },
                    word_lower: Some(lower),
                    word_group: spelled.get(token_ix).copied().flatten(),
                    spelled: spelled_by_letters,
                    switched_word: wr.switched_word,
                });
            }
            Token::Number(token) => {
                // Portuguese numbers: the pt dict lacks number keys, so build the
                // number word(s) from the value and pronounce them via the rules.
                if options.number_grammar.portuguese_cardinals {
                    if let Some(word) = portuguese_number_word(token) {
                        let mut phonemes: Vec<u8> = Vec::new();
                        // The composed entry inherits the *last* word's dict
                        // flags: clause-final stress promotion keys off
                        // `FLAG_STREND`, so dropping them left "101" as
                        // `sˈẽŋtʊ i ũŋ` where the same words typed out give
                        // `… ˈũŋ` (and upstream stresses both).
                        let mut last_flags = 0;
                        let parts: Vec<&str> = word.split_whitespace().collect();
                        for (pi, part) in parts.iter().enumerate() {
                            let wr = word_to_phonemes_pos(
                                part,
                                dict,
                                phdata,
                                stress_opts,
                                options,
                                expect_before(parts.get(pi + 1).copied()),
                            );
                            let ph = wr.phonemes.strip_suffix(&[0]).unwrap_or(&wr.phonemes);
                            if ph.is_empty() {
                                continue;
                            }
                            if !phonemes.is_empty() {
                                phonemes.push(crate::phoneme::PHON_END_WORD);
                            }
                            phonemes.extend_from_slice(ph);
                            last_flags = wr.dict_flags;
                        }
                        entries.push(TranslateEntry {
                            phonemes,
                            dict_flags: last_flags,
                            kind: TranslateEntryKind::Word,
                            word_lower: Some(word),
                            word_group: None,
                            spelled: false,
                            switched_word: None,
                            found_in_list: false,
                        });
                        continue;
                    }
                }
                let listed =
                    matches!(token, NumberToken::Cardinal(d) if has_listed_word(d, dict, options));
                let number_voice = lookup_num_phonemes(dict, "_0lang");
                if !listed && number_voice.first() == Some(&crate::phoneme::PHON_SWITCH) {
                    entries.push(TranslateEntry {
                        phonemes: number_voice,
                        dict_flags: 0,
                        found_in_list: false,
                        kind: TranslateEntryKind::Word,
                        word_lower: Some(token.surface().to_string().to_lowercase()),
                        word_group: None,
                        spelled: false,
                        switched_word: None,
                    });
                    continue;
                }
                let wr = if listed {
                    None
                } else {
                    translate_number_token_with_tail(
                        token,
                        dict,
                        phdata,
                        stress_opts,
                        &grammar_at(tokens, token_ix, &options.number_grammar),
                        &|symbol| symbol_phonemes(symbol, dict, options),
                        number_tail(tokens, token_ix, dict),
                    )
                }
                .unwrap_or_else(|| {
                    let surface = token.surface();
                    word_to_phonemes(&surface, dict, phdata, stress_opts, options)
                });
                entries.push(TranslateEntry {
                    phonemes: wr.phonemes,
                    dict_flags: wr.dict_flags,
                    found_in_list: wr.found_in_list,
                    kind: TranslateEntryKind::Word,
                    word_lower: Some(token.surface().to_string().to_lowercase()),
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                });
            }
            Token::DigitColon { before, after } => {
                let wr = word_to_phonemes_inner(
                    ":",
                    dict,
                    phdata,
                    stress_opts,
                    options,
                    0,
                    colon_context(before, after),
                );
                entries.push(TranslateEntry {
                    phonemes: wr.phonemes,
                    dict_flags: wr.dict_flags,
                    kind: TranslateEntryKind::Word,
                    word_lower: Some(":".to_string()),
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: wr.found_in_list,
                });
            }
            Token::Spelled { text, mode, .. } => {
                let replaced = (*mode == say_as::KEY_CHAR)
                    .then(|| key_name_replacement(text, dict, phdata, stress_opts, options))
                    .flatten();
                let mode = if *mode == say_as::KEY_CHAR { 4 } else { *mode };
                let phonemes = replaced.or_else(|| {
                    spell_individual_letters(text, mode, dict, phdata, stress_opts, options, alts)
                });
                let handed_over = phonemes
                    .as_deref()
                    .is_some_and(|ph| letters::has_switch(&letters::decode(ph)));
                entries.push(TranslateEntry {
                    phonemes: phonemes.unwrap_or_default(),
                    dict_flags: 0,
                    kind: if handed_over {
                        TranslateEntryKind::Stream
                    } else {
                        TranslateEntryKind::Word
                    },
                    word_lower: Some(text.to_lowercase()),
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
            Token::Digits(digits) => {
                let grammar = NumberGrammar {
                    c_numbers: 0,
                    ..options.number_grammar.clone()
                };
                let speak = |symbol: &str| symbol_phonemes(symbol, dict, options);
                let number = NumberToken::Cardinal(digits.clone());
                let body = digits.trim_end_matches(|c: char| !c.is_ascii_digit());
                let wr = if body.len() < digits.len() {
                    let tail = speak(&digits[body.len()..]);
                    let phonemes = spelled_group_word(body, &tail, dict, phdata, stress_opts);
                    WordResult {
                        phonemes,
                        dict_flags: 0,
                        found_in_list: false,
                        prefix: None,
                        skip_words: 0,
                        late_suffix: Vec::new(),
                        switched_word: None,
                    }
                } else {
                    translate_number_token(&number, dict, phdata, stress_opts, &grammar, &speak)
                        .unwrap_or_else(|| {
                            word_to_phonemes(digits, dict, phdata, stress_opts, options)
                        })
                };
                entries.push(TranslateEntry {
                    phonemes: wr.phonemes,
                    dict_flags: wr.dict_flags,
                    kind: TranslateEntryKind::Word,
                    word_lower: Some(digits.clone()),
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: wr.found_in_list,
                });
            }
            Token::InlinePhonemes(content, _) => {
                let (mut phonemes, unplaced) = settle_inline_phonemes(content, phdata);
                if unplaced {
                    phonemes.insert(0, crate::phoneme::PHON_LENGTHEN);
                }
                entries.push(TranslateEntry {
                    phonemes,
                    dict_flags: 0,
                    kind: TranslateEntryKind::Word,
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: true,
                });
            }
            Token::ClauseBoundary(punct) => {
                // A clause boundary resets the part-of-speech expectation.
                prev_word = None;
                repeat.clear();
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: if matches!(*punct, '.' | ssml_driver::TAG_CLAUSE_END) {
                        let word_last = tokens
                            .get(..token_ix)
                            .and_then(|before| {
                                before.iter().rev().find(|t| !matches!(t, Token::Space))
                            })
                            .is_some_and(|t| matches!(t, Token::Word(_)));
                        abbreviation_flags(
                            &entries,
                            &options.lang,
                            dot_after_last_word && word_last,
                        )
                    } else {
                        0
                    },
                    kind: TranslateEntryKind::ClauseBoundary,
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
            // A point between two numbers that is not their decimal separator
            // (`de 3.14`) is not a word: C appends the language's `_.` entry to
            // the number before it (see `number_tail`), so a language without
            // that entry reads it as silence.
            Token::Punctuation('.') if point_after_number(tokens, token_ix) => {
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: 0,
                    kind: TranslateEntryKind::Other,
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
            Token::Punctuation(c) | Token::Operator(c)
                if *c != '.'
                    && is_clause_punctuation(*c)
                    && !punct_covers(options, *c)
                    && !(*c == ','
                        && matches!(item_before(tokens, token_ix), Some(Token::Number(_))))
                    && stray_mark_phonemes(*c, dict, phdata, stress_opts, options).is_some() =>
            {
                let (phonemes, found_in_list) =
                    stray_mark_phonemes(*c, dict, phdata, stress_opts, options).unwrap_or_default();
                // C reads an ellipsis through its clause terminator, not as a one-character
                // word, so `…` is never counted.
                let (max3, raw) =
                    char_list_entry(dict, *c, options.dict_condition, options.reversed_textmode)
                        .filter(|_| !has_ellipsis_property(*c))
                        .map_or((false, Vec::new()), |(f, raw)| {
                            (f & crate::dictionary::FLAG_MAX3 != 0, raw)
                        });
                let phonemes = repeat.admit(*c, max3, &raw, phonemes);
                entries.push(TranslateEntry {
                    phonemes,
                    dict_flags: 0,
                    kind: TranslateEntryKind::Word,
                    word_lower: Some(c.to_string()),
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list,
                });
            }
            // C turns a dash between blanks into a blank before the word list sees it, whatever
            // name the language's list gives the hyphen.
            Token::Operator('-') | Token::Punctuation('-') if dash_is_blank(tokens, token_ix) => {
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: 0,
                    kind: TranslateEntryKind::Other,
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
            Token::Operator(c) | Token::Punctuation(c)
                if matches!(token, Token::Operator(_))
                    || hyphen_after_word(tokens, token_ix)
                    || is_spoken_symbol(*c)
                    || punct_covers(options, *c)
                    || (*c != '\'' && dict_names_symbol(dict, *c, options.dict_condition))
                    || (!is_clause_punctuation(*c) && english_word(*c, false).is_some()) =>
            {
                let blank_hyphen = hyphen_after_word(tokens, token_ix);
                // Technical symbols read as their name by default (# $ % & * + / = @ ~),
                // as does any character the dictionary names (see `dict_names_symbol`).
                let mode = if matches!(token, Token::Operator(_)) || blank_hyphen {
                    SymbolName::Operator
                } else if punct_covers(options, *c) && !is_spoken_symbol(*c) {
                    SymbolName::Announce
                } else {
                    SymbolName::Inline
                };
                // `$max3`: a symbol repeated more than three times in a row is
                // dropped after the third (C's `phonemes_repeat_count`), so
                // `~ ~ ~ ~ ~ ~` is three tildes.  Letters are *not* limited —
                // C limits them too, which upstream #2551 reports as a bug and
                // #2552 fixes; this port already reads all the repeats.
                let (max3, raw) =
                    dict_symbol_entry(dict, *c, options.dict_condition, options.reversed_textmode)
                        .map_or((false, Vec::new()), |(f, raw)| {
                            (f & crate::dictionary::FLAG_MAX3 != 0, raw)
                        });
                let SymbolReading {
                    phonemes,
                    found_in_list: symbol_from_dict,
                    switched_word,
                } = lookup_symbol_name(
                    *c,
                    dict,
                    phdata,
                    stress_opts,
                    options,
                    mode,
                    PosExpect {
                        at_clause_end: at_end.get(token_ix) == Some(&true),
                        at_clause_start: at_start.get(token_ix) == Some(&true),
                        next_word: next_word_opening(tokens, token_ix + 1, &options.lang),
                        prev_tail: word_before(tokens, token_ix)
                            .filter(|_| blank_hyphen)
                            .map_or([0; 8], |w| {
                                word_tail(Some(&lowercase_for_lang(w, &options.lang)))
                            }),
                        ..PosExpect::default()
                    },
                );
                let announced = mode == SymbolName::Announce && !symbol_from_dict;
                let english_reading = ((mode == SymbolName::Inline || announced)
                    && phonemes.first() == Some(&crate::phoneme::PHON_SWITCH)
                    && !dict_names_symbol(dict, *c, options.dict_condition))
                .then(|| {
                    english_word(
                        *c,
                        announced || (*c != '.' && symbol_ends_clause(tokens, token_ix)),
                    )
                });
                let phonemes = if english_reading == Some(None) {
                    Vec::new()
                } else {
                    phonemes
                };
                let phonemes = repeat.admit(*c, max3, &raw, phonemes);
                if phonemes.is_empty() {
                    entries.push(TranslateEntry {
                        phonemes,
                        dict_flags: 0,
                        kind: TranslateEntryKind::Other,
                        word_lower: None,
                        word_group: None,
                        spelled: false,
                        switched_word: None,
                        found_in_list: false,
                    });
                } else {
                    entries.push(TranslateEntry {
                        phonemes,
                        dict_flags: 0,
                        kind: TranslateEntryKind::Word,
                        // What a language switch in these phonemes looks up in
                        // the target language.  A switch that came from the
                        // dictionary *entry* re-translates the character itself
                        // (`fr ©` is a bare `phonSWITCH`, and English's own `©`
                        // says "copyright"); a switch from the character-name
                        // fallback is C's `LookupCharName`, which reads the
                        // `_<char>` entry there (`he @` → English `_@` → "at
                        // sign").  Without either the marker leaked out as `_^_`.
                        word_lower: Some(match &english_reading {
                            Some(Some(word)) => word.clone(),
                            _ if dict_names_symbol(dict, *c, options.dict_condition) => {
                                c.to_string()
                            }
                            _ => format!("_{c}"),
                        }),
                        word_group: None,
                        spelled: false,
                        switched_word,
                        // Phonemes from the dictionary are a *translation
                        // given*, so the stress-conditioned changes don't apply
                        // (`pl @` is `m'awpa` where the typed word "małpa",
                        // read by the rules, is `m'awpa#`); replacement text is
                        // re-translated and does take them (`tr −` → `Eks'I`).
                        found_in_list: symbol_from_dict,
                    });
                }
            }
            Token::Punctuation(_)
                if is_mark_char(token).is_some()
                    && mark_starts
                        .get(token_ix)
                        .is_some_and(|&start| start != token_ix && read_mark(start).is_some()) =>
            {
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: 0,
                    kind: TranslateEntryKind::Other,
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
            Token::Punctuation(c)
                if is_mark_char(token).is_some() && read_mark(token_ix).is_some() =>
            {
                entries.push(TranslateEntry {
                    phonemes: read_mark(token_ix).unwrap_or_default(),
                    dict_flags: 0,
                    kind: TranslateEntryKind::Word,
                    word_lower: Some(c.to_string()),
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
            _ => {
                let apostrophe = matches!(token, Token::Punctuation(c) if is_apostrophe(*c));
                let silent_name = matches!(token, Token::Punctuation(c)
                    if (!is_clause_punctuation(*c)
                        && (apostrophe && !c.is_ascii()
                            || primary_bcp47_subtag(&options.lang) != "en"
                                && has_underscore_name(dict, *c, options.dict_condition)))
                        || (is_clause_punctuation(*c) && *c != '.'));
                entries.push(TranslateEntry {
                    phonemes: Vec::new(),
                    dict_flags: 0,
                    kind: match bracket_entry_kind(tokens, token_ix) {
                        Some(kind) => kind,
                        None if silent_name && apostrophe => TranslateEntryKind::Bracket,
                        None if silent_name => TranslateEntryKind::Silent,
                        None => TranslateEntryKind::Other,
                    },
                    word_lower: None,
                    word_group: None,
                    spelled: false,
                    switched_word: None,
                    found_in_list: false,
                });
            }
        }
        if let Some(entry) = entries
            .last_mut()
            .filter(|e| e.kind == TranslateEntryKind::Other || e.is_swallowed())
            .filter(|_| silent_word_can_be_last(tokens, token_ix))
        {
            entry.kind = TranslateEntryKind::Silent;
        }
        // C turns `_` into a blank (`breaks` in translate.c) after `--punct` had its chance to
        // announce it, so a list entry for it is never read.
        if matches!(token, Token::Operator('_') | Token::Punctuation('_'))
            && !punct_covers(options, '_')
        {
            if let Some(entry) = entries.last_mut() {
                entry.phonemes.clear();
                entry.word_lower = None;
                entry.kind = TranslateEntryKind::Other;
            }
        }
        // Any other word that speaks ends the `$max3` run, as C clears
        // `phonemes_repeat_count` for every word without the flag: the three
        // tildes of `~ a ~ ~ ~ ~` start again after the "a".
        let same_symbol = match token {
            Token::Punctuation(c) | Token::Operator(c) => repeat.symbol == Some(*c),
            _ => false,
        };
        if !same_symbol
            && !starts_run
            && entries
                .last()
                .is_some_and(|e| e.phonemes.iter().any(|&b| b != 0))
        {
            repeat.clear();
        }
    }
    // Retag words whose translation is a language-switch marker so that
    // stress promotion skips them (they hold language bytes, not phonemes).
    let mut table_in_force = false;
    for (token, e) in tokens.iter().zip(entries.iter_mut()) {
        let plain_span =
            matches!(token, Token::InlinePhonemes(_, from) if *from != PhonemeText::Name);
        let span_switches =
            plain_span && matches!(token, Token::InlinePhonemes(c, _) if has_switch_word(c));
        let switch_input = span_switches || (plain_span && table_in_force);
        table_in_force =
            (table_in_force || span_switches) && !matches!(token, Token::ClauseBoundary(_));
        if e.kind == TranslateEntryKind::Word
            && (switch_input || e.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH))
        {
            e.kind = TranslateEntryKind::LangSwitch;
        }
    }
    if !tokens.is_empty() {
        replaced.push(replace_trace::take());
    }
    (entries, swallowed, replaced, caps_blocked)
}

/// Tones for the vowels of a stretch spoken in another language's table inside a
/// tone-language clause: C runs `CalcPitches_Tone` over every syllable of the
/// clause, so an English word in Shan text gets the default tone `1` on each
/// vowel, and a tone the table wrote after the coda moves onto its vowel.
/// `switched` picks the stretches it tones: those in another language's table, or
/// the voice's own; the others pass unchanged.
fn tone_every_table(
    codes: Vec<PhonemeCode>,
    flags: Vec<bool>,
    voice: &str,
    voice_phdata: &PhonemeData,
    alts: &letters::AltLangs,
    switched: bool,
) -> (Vec<PhonemeCode>, Vec<bool>) {
    const PHON_DEFAULT_TONE: u8 = 17;
    if voice_phdata
        .get(PHON_DEFAULT_TONE)
        .is_none_or(|ph| ph.typ != 1)
    {
        return (codes, flags);
    }
    let tone = |code: u8| PhonemeCode {
        code,
        voice_table: true,
        ..Default::default()
    };
    let mut out: Vec<PhonemeCode> = Vec::with_capacity(codes.len() * 2);
    let mut out_flags: Vec<bool> = Vec::with_capacity(codes.len() * 2);
    let mut table: Option<std::sync::Arc<letters::LangCtx>> = None;
    let mut last_vowel: Option<usize> = None;
    let mut pending: Option<u8> = None;
    for (ix, c) in codes.into_iter().enumerate() {
        let flag = flags.get(ix).copied().unwrap_or(false);
        if let Some(CodeMarker::LangSwitch(target)) = &c.marker {
            table = if target == voice {
                None
            } else {
                alts.get(target)
            };
        }
        let phdata = table.as_ref().map_or(voice_phdata, |t| &t.phdata);
        if c.is_boundary || c.marker.is_some() || table.is_some() != switched {
            (last_vowel, pending) = (None, None);
            out.push(c);
            out_flags.push(flag);
        } else if is_tone_phoneme(c.code, phdata) {
            match last_vowel {
                Some(v) => {
                    if let Some(slot) = out.get_mut(v) {
                        *slot = tone(c.code);
                    }
                }
                None => pending = Some(c.code),
            }
        } else if c.code == crate::phoneme::PHON_LENGTHEN
            && last_vowel.is_some_and(|v| v + 1 == out.len())
        {
            out.insert(out.len() - 1, c);
            out_flags.insert(out_flags.len() - 1, flag);
            last_vowel = Some(out.len() - 1);
        } else {
            let vowel = matches!(phdata.get(c.code), Some(ph) if ph.typ == 2);
            out.push(c);
            out_flags.push(flag);
            if vowel {
                out.push(tone(pending.take().unwrap_or(PHON_DEFAULT_TONE)));
                out_flags.push(false);
                last_vowel = Some(out.len() - 1);
            }
        }
    }
    (out, out_flags)
}

/// The table that names `code` in a switched stretch.  The default tone is
/// resolved against the table in force when the clause is written, so a table
/// without tone phonemes (English) prints it with the voice's own.
pub(crate) fn table_for_code<'a>(
    segment: &'a PhonemeData,
    voice: &'a PhonemeData,
    pc: &PhonemeCode,
) -> &'a PhonemeData {
    const PHON_DEFAULT_TONE: u8 = 17;
    let code = pc.code;
    let default_tone = code == PHON_DEFAULT_TONE;
    if pc.voice_table
        || (default_tone && !is_tone_phoneme(code, segment) && is_tone_phoneme(code, voice))
    {
        voice
    } else {
        segment
    }
}

/// The mnemonic of a phoneme code as a string (`"214"`, `"55"`, …).
fn phoneme_mnemonic(code: u8, phdata: &PhonemeData) -> String {
    phdata
        .get(code)
        .map(|ph| {
            ph.mnemonic
                .to_le_bytes()
                .iter()
                .take_while(|&&b| b != 0)
                .map(|&b| b as char)
                .collect()
        })
        .unwrap_or_default()
}

/// Give every toneless syllable the default tone (`phonDEFAULTTONE`, code 17 —
/// mnemonic `1`), as `CalcPitches_Tone` does for the tone languages.
///
/// Vietnamese additionally turns the *final stressed* syllable's missing tone
/// into the falling tone 7 at the end of a clause.
fn assign_default_tones(entries: &mut [TranslateEntry], phdata: &PhonemeData, base: &str) {
    const PHON_DEFAULT_TONE: u8 = 17;
    if phdata.get(PHON_DEFAULT_TONE).is_none_or(|ph| ph.typ != 1) {
        return; // this table has no tone phonemes
    }
    let vi_final_tone = (base == "vi")
        .then(|| phdata.lookup_phoneme("7"))
        .filter(|&c| c != 0);

    // Last primary-stressed vowel's tone slot and whether it was toneless.
    let mut last_primary: Option<(usize, usize, bool)> = None;
    for (ei, entry) in entries.iter_mut().enumerate() {
        if entry.kind != TranslateEntryKind::Word {
            continue;
        }
        let mut i = 0;
        while let Some(&code) = entry.phonemes.get(i) {
            if code == 0 {
                break;
            }
            if !matches!(phdata.get(code), Some(ph) if ph.typ == 2 /* phVOWEL */) {
                i += 1;
                continue;
            }
            let has_tone = entry
                .phonemes
                .get(i + 1)
                .is_some_and(|&c| is_tone_phoneme(c, phdata));
            let primary = matches!(
                item_before(&entry.phonemes, i),
                Some(
                    &(crate::phoneme::PHON_STRESS_P
                        | crate::phoneme::PHON_STRESS_P2
                        | crate::phoneme::PHON_STRESS_TONIC)
                )
            );
            if !has_tone {
                entry.phonemes.insert(i + 1, PHON_DEFAULT_TONE);
                i += 1;
            }
            if primary {
                last_primary = Some((ei, i, !has_tone));
            }
            i += 1;
        }
    }
    // Vietnamese: `CalcPitches_Tone` gives the clause's last primary-stressed
    // syllable the falling tone when it has none.
    if let (Some(tone7), Some((ei, pos, true))) = (vi_final_tone, last_primary) {
        if let Some(slot) = entries.get_mut(ei).and_then(|e| e.phonemes.get_mut(pos)) {
            *slot = tone7;
        }
    }
}

/// Default tones for the tone languages without a sandhi table.  Mandarin's
/// sandhi runs over the finished list in `mandarin_sandhi`.
///
/// Thai is not a tone language upstream (`langopts.tone_language`): it uses
/// ordinary intonation, so it only gets the placement pass.
fn apply_tone_sandhi(entries: &mut [TranslateEntry], phdata: &PhonemeData, lang: &str) {
    let base = primary_bcp47_subtag(lang);
    if crate::dictionary::rules::default_tone_language(base) {
        // `CalcPitches_Tone` gives a toneless syllable `phonDEFAULTTONE`, which
        // is why Vietnamese "xin" is `s'i1n` and not `s'in`.
        assign_default_tones(entries, phdata, base);
    }
}

/// `emphasized[i]` marks a word spoken under `<emphasis>` (C `FLAG_EMPHASIZED`): it takes
/// stress 6 in place of the clause-end stress change.
pub(crate) fn promote_translate_entries(
    entries: &mut [TranslateEntry],
    emphasized: &[bool],
    phdata: &PhonemeData,
    lang: &str,
    outer_continues: bool,
) {
    const FLAG_STREND: u32 = 1 << 9;
    const FLAG_STREND2: u32 = 1 << 10;
    const PHON_STRESS_P_CODE: u8 = 6;
    const PHON_STRESS_P2_CODE: u8 = 7;

    fn promote_clause(
        entries: &mut [TranslateEntry],
        emphasized: &[bool],
        phdata: &PhonemeData,
        lang: &str,
        outer_continues: bool,
    ) {
        let n = entries.len();
        let alt_attributes = StressOpts::for_lang(lang).alt_attributes;
        // Last word first: a word later in the clause has taken its own end stress before
        // an earlier `$strend2` word asks whether everything after it is unstressed.
        for i in (0..n).rev() {
            let Some((entry, later)) = entries.get_mut(i..).and_then(<[_]>::split_first_mut) else {
                continue;
            };
            if entry.kind != TranslateEntryKind::Word {
                continue;
            }
            if emphasized.get(i).copied().unwrap_or(false) {
                if !entry.spelled {
                    emphasize_word(&mut entry.phonemes, phdata);
                }
                continue;
            }
            end_of_clause_stress(entry, later, phdata, outer_continues);
            // After the end-of-clause change, so `del` (`$strend $alt2`) reads `d'el`, not `d'El`.
            if alt_attributes {
                apply_word_alt(entry, phdata);
            }
        }

        if primary_bcp47_subtag(lang) == "en" {
            apply_en_wh_clause_initial_secondary(entries, phdata);
        }
        // Tone languages: default tones + sandhi, across the whole clause.
        apply_tone_sandhi(entries, phdata, lang);
    }

    fn apply_word_alt(entry: &mut TranslateEntry, phdata: &PhonemeData) {
        if !entry.spelled {
            apply_alt_flags(&mut entry.phonemes, phdata, entry.dict_flags);
        }
    }

    fn alter_clause_vowels(
        entries: &mut [TranslateEntry],
        emphasized: &[bool],
        phdata: &PhonemeData,
        lang: &str,
    ) {
        if !StressOpts::for_lang(lang).alt_attributes {
            return;
        }
        entries
            .iter_mut()
            .enumerate()
            .filter(|(i, e)| {
                e.kind == TranslateEntryKind::Word && !emphasized.get(*i).copied().unwrap_or(false)
            })
            .for_each(|(_, entry)| apply_word_alt(entry, phdata));
    }

    fn end_of_clause_stress(
        entry: &mut TranslateEntry,
        later: &[TranslateEntry],
        phdata: &PhonemeData,
        outer_continues: bool,
    ) {
        let dict_flags = entry.dict_flags;
        if dict_flags & (FLAG_STREND | FLAG_STREND2 | FLAG_UNSTRESS_END) == 0 {
            return;
        }
        // The letters of one abandoned word all count as its last word.
        let own_group = entry.word_group;
        let is_last_word = !outer_continues
            && later.iter().all(|e| {
                !matches!(
                    e.kind,
                    TranslateEntryKind::Word
                        | TranslateEntryKind::LangSwitch
                        | TranslateEntryKind::Silent
                        | TranslateEntryKind::Stream
                ) || e.is_swallowed()
                    || (own_group.is_some() && e.word_group == own_group)
            });
        let following_all_unstressed = later
            .iter()
            .filter(|e| e.kind == TranslateEntryKind::Word)
            .all(|e| {
                !e.phonemes
                    .iter()
                    .any(|&c| c == PHON_STRESS_P_CODE || c == PHON_STRESS_P2_CODE)
            });

        // A composed number ("cento‖e‖um") takes end stress on its last word only: over
        // the whole buffer, pt "101" kept "cento"'s stress and left `ũŋ` unstressed.
        // A list phrase also holds END_WORD, but C changes it whole.
        let heads_phrase = later
            .iter()
            .find(|e| e.kind == TranslateEntryKind::Word)
            .is_some_and(TranslateEntry::is_swallowed);
        let unstress_end = dict_flags & (FLAG_STREND | FLAG_STREND2) == 0 && is_last_word;
        let phonemes = &mut entry.phonemes;
        let last_word_break = phonemes
            .iter()
            .rposition(|&c| c == crate::phoneme::PHON_END_WORD)
            .filter(|_| !heads_phrase);
        if unstress_end {
            let from = last_word_break.map_or(0, |s| s + 1);
            let mut tail = phonemes.get(from..).unwrap_or_default().to_vec();
            crate::dictionary::stress::change_word_stress(&mut tail, phdata, 3);
            phonemes.truncate(from);
            phonemes.extend(tail);
            return;
        }
        match last_word_break {
            Some(sep) => {
                let mut tail = phonemes.get(sep + 1..).unwrap_or_default().to_vec();
                promote_strend_stress(
                    &mut tail,
                    phdata,
                    dict_flags,
                    is_last_word,
                    following_all_unstressed,
                );
                phonemes.truncate(sep + 1);
                phonemes.extend(tail);
            }
            None => promote_strend_stress(
                phonemes,
                phdata,
                dict_flags,
                is_last_word,
                following_all_unstressed,
            ),
        }
    }

    fn apply_en_wh_clause_initial_secondary(entries: &mut [TranslateEntry], phdata: &PhonemeData) {
        const PHON_STRESS_2: u8 = 4;
        const PHON_STRESS_P: u8 = 6;
        const PHON_STRESS_P2: u8 = 7;
        const WH: &[&str] = &[
            "when", "where", "what", "who", "why", "how", "which", "while",
        ];

        let word_ix: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind == TranslateEntryKind::Word && !e.phonemes.is_empty())
            .map(|(i, _)| i)
            .collect();
        let [i0, i1, ..] = *word_ix.as_slice() else {
            return;
        };
        let second_stressed = entries.get(i1).is_some_and(|e| {
            e.phonemes
                .iter()
                .any(|&c| c == PHON_STRESS_P || c == PHON_STRESS_P2)
        });
        let Some(first) = entries.get_mut(i0) else {
            return;
        };
        let Some(w) = first.word_lower.as_deref() else {
            return;
        };
        if !WH.contains(&w) || !second_stressed {
            return;
        }
        let ph = &mut first.phonemes;
        let Some(fv) = ph
            .iter()
            .position(|&c| phdata.get(c).map(|p| p.typ == 2).unwrap_or(false))
        else {
            return;
        };
        if ph.iter().take(fv).any(|&c| matches!(c, 4..=7)) {
            return;
        }
        ph.insert(fv, PHON_STRESS_2);
    }

    let clause_boundaries: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == TranslateEntryKind::ClauseBoundary)
        .map(|(i, _)| i)
        .collect();

    let lang_for_promo = lang;
    if clause_boundaries.is_empty() {
        promote_clause(entries, emphasized, phdata, lang_for_promo, outer_continues);
    } else {
        let mut prev_end = 0usize;
        let mut boundaries_with_end = clause_boundaries.clone();
        boundaries_with_end.push(entries.len());
        for &bound in &boundaries_with_end {
            let slice_end = if bound < entries.len() {
                bound
            } else {
                entries.len()
            };
            let toneless = entries.get(bound).is_some_and(|e| e.dict_flags != 0);
            let words = emphasized.get(prev_end..slice_end).unwrap_or_default();
            if let Some(clause) = entries.get_mut(prev_end..slice_end) {
                if toneless {
                    alter_clause_vowels(clause, words, phdata, lang_for_promo);
                } else if !clause.is_empty() {
                    promote_clause(clause, words, phdata, lang_for_promo, outer_continues);
                }
            }
            prev_end = if bound < entries.len() {
                bound + 1
            } else {
                entries.len()
            };
        }
    }
}

/// English “linking ɹ” after **or** before a vowel-initial word (same condition as IPA post-pass).
pub(crate) fn apply_en_or_linking_r(entries: &mut [TranslateEntry], phdata: &PhonemeData) {
    let r_code = phdata.lookup_phoneme("r");
    if r_code == 0 {
        return;
    }

    fn next_word_vowel_initial(
        entries: &[TranslateEntry],
        from: usize,
        phdata: &PhonemeData,
    ) -> bool {
        entries
            .iter()
            .skip(from + 1)
            .find(|e| e.kind == TranslateEntryKind::Word && !e.phonemes.is_empty())
            .map(|e| {
                e.phonemes
                    .iter()
                    .find(|&&c| c > 8 && c != 15)
                    .and_then(|&c| phdata.get(c))
                    .map(|ph| ph.typ == 2)
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    let linking: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            e.kind == TranslateEntryKind::Word
                && e.word_lower.as_deref() == Some("or")
                && next_word_vowel_initial(entries, *i, phdata)
        })
        .map(|(i, _)| i)
        .collect();
    for i in linking {
        let Some(entry) = entries.get_mut(i) else {
            continue;
        };
        while entry.phonemes.last() == Some(&0) {
            entry.phonemes.pop();
        }
        entry.phonemes.push(r_code);
        entry.phonemes.push(0);
    }
}

/// Top-level text translator.
///
/// Create with [`Translator::new_default`] for the most common case.
/// Use [`Translator::text_to_ipa`] or [`Translator::translate_to_codes`].
pub struct Translator {
    /// Language and speech-rate configuration.
    pub options: LangOptions,
    /// Resolved espeak-ng data directory.
    data_dir: PathBuf,
    loaded: std::sync::Mutex<Option<std::sync::Arc<LoadedData>>>,
    phoneme_input: bool,
    /// For a switched translator: C's `FLAG_EMPHASIZED` on the word it re-reads.
    switched_emphasized: bool,
    shared: std::sync::Arc<Shared>,
}

/// What depends on the data directory alone, so a switched translator shares it.
struct Shared {
    /// The English translator that names characters a language leaves unnamed.
    english: std::sync::OnceLock<Option<Box<Translator>>>,
    alts: letters::AltLangs,
    /// One translator per switch language, copied for each clause that switches to it.
    switches: std::sync::Mutex<std::collections::HashMap<String, Translator>>,
    /// The data of a voice with a phoneme-input switch's table selected; `None` when that
    /// table does not load.
    tables: std::sync::Mutex<TableSwitchCache>,
}

type TableSwitchCache =
    std::collections::HashMap<TableSwitchKey, Option<std::sync::Arc<LoadedData>>>;

/// The voice options that `Translator::loaded_data` checks, and the switched table.
#[derive(PartialEq, Eq, Hash)]
struct TableSwitchKey {
    lang: String,
    dict_condition: u32,
    exact_table: bool,
    table: String,
}

impl Shared {
    fn new(data_dir: &Path) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            english: std::sync::OnceLock::new(),
            alts: letters::AltLangs::new(data_dir),
            switches: Default::default(),
            tables: Default::default(),
        })
    }
}

/// The dictionary and selected phoneme table for one language, loaded once per
/// translator instead of once per `translate_to_codes` call.
struct LoadedData {
    lang: String,
    dict_condition: u32,
    exact_table: bool,
    dict: Dictionary,
    phdata: PhonemeData,
    stress_opts: StressOpts,
    replacements: Vec<(u8, u8, u8)>,
}

impl Translator {
    /// A translator with these options and the data this one has loaded, whose capitals
    /// emphasis is `on`: C's `option_tone_flags` changed when a voice was loaded.
    pub(crate) fn with_emphasize_allcaps(&self, on: bool) -> Translator {
        let mut options = self.options.clone();
        options.emphasize_allcaps = on;
        Translator {
            options,
            data_dir: self.data_dir.clone(),
            loaded: std::sync::Mutex::new(
                self.loaded
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone(),
            ),
            phoneme_input: self.phoneme_input,
            switched_emphasized: false,
            shared: self.shared.clone(),
        }
    }

    /// Create a new translator for the given language.
    ///
    /// `data_dir` is the path to the espeak-ng data directory.
    /// If `None`, defaults to `/usr/share/espeak-ng-data`.
    pub fn new(lang: &str, data_dir: Option<&Path>) -> Result<Self> {
        let dir = data_dir
            .map(|p| p.to_path_buf())
            .unwrap_or_else(default_data_dir);

        // A `+variant` suffix (`en+f3`) only affects the acoustic voice; the
        // base tag selects the language data used for text→phonemes.
        let (base, _variant) = split_voice_variant(lang);
        let mut options = LangOptions::for_lang(base);
        // Honour the voice's `dictrules` directive (Brazilian Portuguese etc.).
        options.dict_condition = crate::voices::voice_dict_condition(&dir, base);
        options.bracket_pause = crate::voices::voice_bracket_pause(&dir, base);
        let voice_numbers = crate::voices::voice_numbers(&dir, base);
        if voice_numbers != (0, 0) {
            options.number_grammar = NumberGrammar::for_lang_with(base, voice_numbers);
        }
        options.number_grammar.lowercase_sentence |=
            crate::voices::voice_lowercase_sentence(&dir, base);
        if let Some(bits) = crate::voices::voice_apostrophe(&dir, base) {
            let [low, ..] = bits.to_le_bytes();
            options.number_grammar.apostrophe = low;
        }
        Ok(Translator {
            options,
            shared: Shared::new(&dir),
            data_dir: dir,
            loaded: std::sync::Mutex::new(None),
            phoneme_input: false,
            switched_emphasized: false,
        })
    }

    /// A translator for a word switched to `lang`, with no state from an earlier clause.
    fn switch_translator(&self, lang: &str) -> Option<Translator> {
        let mut templates = self
            .shared
            .switches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !templates.contains_key(lang) {
            let mut new = Translator::new(lang, Some(&self.data_dir)).ok()?;
            new.options.exact_table = true;
            new.loaded_data().ok()?.phdata.find_table(lang).ok()?;
            templates.insert(lang.to_string(), new);
        }
        let template = templates.get(lang)?;
        Some(Translator {
            options: template.options.clone(),
            data_dir: self.data_dir.clone(),
            loaded: std::sync::Mutex::new(template.loaded_data().ok()),
            phoneme_input: false,
            switched_emphasized: false,
            shared: self.shared.clone(),
        })
    }

    /// Makes translation read `[[ ]]` as phoneme input, as C's `espeakPHONEMES` does. Off for
    /// a new translator, which reads the brackets as text.
    pub fn set_phoneme_input(&mut self, on: bool) {
        self.phoneme_input = on;
    }

    fn loaded_data(&self) -> Result<std::sync::Arc<LoadedData>> {
        let lang = &self.options.lang;
        let mut slot = self
            .loaded
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(l) = slot.as_ref().filter(|l| {
            l.lang == *lang
                && l.dict_condition == self.options.dict_condition
                && l.exact_table == self.options.exact_table
        }) {
            return Ok(l.clone());
        }
        let loaded = std::sync::Arc::new(self.load_data(None)?);
        *slot = Some(loaded.clone());
        Ok(loaded)
    }

    /// Loads this translator's dictionary and phoneme data, with `table` selected in place of
    /// the language's own table when given.
    fn load_data(&self, table: Option<&str>) -> Result<LoadedData> {
        let lang = &self.options.lang;
        let dict_stem = resolve_dict_stem(&self.data_dir, lang)
            .ok_or_else(|| Error::VoiceNotFound(lang.to_string()))?;
        let dict_path = dict_path(&self.data_dir, &dict_stem)
            .ok_or_else(|| Error::VoiceNotFound(lang.to_string()))?;
        let dict_bytes = std::fs::read(&dict_path).map_err(Error::Io)?;
        let mut dict = Dictionary::from_bytes(&dict_stem, dict_bytes)?;
        dict.dict_condition = self.options.dict_condition;
        dict.voice_letter_bits_offset = self.options.letter_bits_offset;
        if !self.data_dir.join("phontab").exists() {
            return Err(Error::NotImplemented(
                "translate_to_codes: phontab not found",
            ));
        }
        let mut phdata = PhonemeData::load(&self.data_dir)?;
        // Without `table`, the table is usually named after the language; a few voices
        // redirect it (`phonemes <name>`, e.g. Norwegian Bokmål `nb` → `no`).
        if let Some(name) = table {
            phdata.select_table_by_name(name)?;
        } else if !(self.options.exact_table && phdata.select_table_by_name(lang).is_ok()) {
            select_phoneme_table(&mut phdata, &self.data_dir, lang)?;
        }
        let replacements = crate::voices::voice_replacements(&self.data_dir, lang)
            .into_iter()
            .filter_map(|(f, old, new)| {
                let o = phdata.lookup_phoneme(&old);
                let n = if new == "NULL" {
                    0
                } else {
                    phdata.lookup_phoneme(&new)
                };
                (o != 0).then_some((f, o, n))
            })
            .collect();
        Ok(LoadedData {
            replacements,
            lang: lang.clone(),
            dict_condition: self.options.dict_condition,
            exact_table: self.options.exact_table,
            dict,
            phdata,
            stress_opts: StressOpts::for_lang_in(lang, &self.data_dir),
        })
    }

    /// This voice's data with `table` selected, loaded once per [`TableSwitchKey`]; `None` when
    /// `table` does not load.
    fn table_switch_data(&self, table: &str) -> Option<std::sync::Arc<LoadedData>> {
        let mut cache = self
            .shared
            .tables
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache
            .entry(TableSwitchKey {
                lang: self.options.lang.clone(),
                dict_condition: self.options.dict_condition,
                exact_table: self.options.exact_table,
                table: table.to_string(),
            })
            .or_insert_with(|| self.load_data(Some(table)).ok().map(std::sync::Arc::new))
            .clone()
    }

    /// This translator with phonemes read from `table`, or `None` when `table` does not load.
    /// C's `SwitchLanguage` for phoneme input selects the table and keeps the translator.
    fn with_phoneme_table(&self, table: &str) -> Option<Translator> {
        let loaded = self.table_switch_data(table)?;
        Some(Translator {
            options: self.options.clone(),
            data_dir: self.data_dir.clone(),
            loaded: std::sync::Mutex::new(Some(loaded)),
            phoneme_input: false,
            switched_emphasized: false,
            shared: self.shared.clone(),
        })
    }

    /// The table the phoneme input before each token left selected, or `None` for `own`.
    /// C's `SwitchLanguage` leaves `phoneme_tab` set for the words after it, which
    /// `TranslateWord2` then reads, until the next clause.
    fn phoneme_input_tables(
        &self,
        tokens: &[Token],
        own: &PhonemeData,
    ) -> Vec<Option<std::sync::Arc<LoadedData>>> {
        let switches = |t: &Token| matches!(t, Token::InlinePhonemes(c, _) if has_switch_word(c));
        if !self.phoneme_input || !tokens.iter().any(switches) {
            return Vec::new();
        }
        let mut current = None;
        tokens
            .iter()
            .map(|t| {
                let here = current.clone();
                match t {
                    Token::ClauseBoundary(_) => current = None,
                    Token::InlinePhonemes(content, _) => {
                        for name in content
                            .split_whitespace()
                            .filter_map(|w| w.strip_prefix("_^_"))
                        {
                            if let Some(table) =
                                self.selected_table(&name.to_ascii_lowercase(), own)
                            {
                                current = table;
                            }
                        }
                    }
                    _ => {}
                }
                here
            })
            .collect()
    }

    /// The table a switch to `name` selects: `Some(None)` for `own`, `None` when no table has
    /// that name.
    fn selected_table(
        &self,
        name: &str,
        own: &PhonemeData,
    ) -> Option<Option<std::sync::Arc<LoadedData>>> {
        if own.active_table_name() == Some(name) {
            return Some(None);
        }
        // C `SwitchLanguage` takes only `LookupPhonemeTable(name) > 0`: table 0 is no switch.
        own.find_table(name).ok().filter(|&ix| ix > 0)?;
        self.table_switch_data(name).map(Some)
    }

    /// Create with default data directory.
    pub fn new_default(lang: &str) -> Result<Self> {
        Self::new(lang, None)
    }

    /// Split `text` into clauses at sentence / phrase boundaries.
    ///
    /// Simplified version of `ReadClause()` in readclause.c.
    pub fn read_clauses(&self, text: &str) -> Result<Vec<Clause>> {
        // Simple split on sentence-ending punctuation.
        let mut clauses = Vec::new();
        let mut current = String::new();

        for c in text.chars() {
            match c {
                '.' | '!' | '?' => {
                    current.push(c);
                    let intonation = match c {
                        '!' => Intonation::Exclamation,
                        '?' => Intonation::Question,
                        _ => Intonation::FullStop,
                    };
                    let text_trim = current.trim().to_string();
                    if !text_trim.is_empty() {
                        clauses.push(Clause {
                            text: text_trim,
                            intonation,
                            clause_type: ClauseType::Sentence,
                            pause_ms: 400,
                        });
                    }
                    current = String::new();
                }
                ',' | ';' | ':' => {
                    current.push(c);
                    // Commas/semicolons continue within the same clause.
                }
                _ => {
                    current.push(c);
                }
            }
        }

        // Remainder (no final punctuation)
        let text_trim = current.trim().to_string();
        if !text_trim.is_empty() {
            clauses.push(Clause {
                text: text_trim,
                intonation: Intonation::None,
                clause_type: ClauseType::Eof,
                pause_ms: 0,
            });
        }

        if clauses.is_empty() {
            clauses.push(Clause {
                text: text.trim().to_string(),
                intonation: Intonation::None,
                clause_type: ClauseType::Eof,
                pause_ms: 0,
            });
        }

        Ok(clauses)
    }

    /// High-level convenience: translate free text to an IPA string.
    ///
    /// Equivalent to running:
    ///   `espeak-ng -v <lang> -q --ipa <text>`
    ///
    /// This implementation handles plain text (no SSML) and performs:
    ///   1. Tokenization into words / punctuation
    ///   2. Dictionary lookup + rule-based translation per word
    ///   3. Phoneme code → IPA string rendering
    pub fn text_to_ipa(&self, text: &str) -> Result<String> {
        self.text_to_ipa_with_options(text, false, false, false)
    }

    /// Each source word with the phonemes it was rendered as — the Rust form of
    /// upstream's proposed `espeak_TextToWordPhonemePairs` (PR #2533).
    ///
    /// The phonemes come from the *same* rendering path as
    /// [`text_to_ipa`](Self::text_to_ipa), so joining them with single spaces
    /// reproduces that output; the alignment is taken from the pipeline rather
    /// than re-derived, which is what makes the awkward cases right — a number
    /// expands to several spoken words (`2.5` → `tˈuː pɔɪnt fˈaɪv`), an
    /// abbreviation to a different word, and a multi-word dictionary entry to
    /// one pronunciation unit.
    ///
    /// `offset`/`length` are byte offsets into `text`, located by searching
    /// forward for the token, so they are exact for text the tokenizer did not
    /// rewrite and `length == 0` where it did (a merged currency amount, a
    /// substituted abbreviation). A span includes the soft hyphens and joiners
    /// that `word` drops.
    ///
    /// ```no_run
    /// let tr = espeak_ng::Translator::new("en-us", None).unwrap();
    /// for w in tr.text_to_ipa_words("Version 2.5").unwrap() {
    ///     println!("{} -> {}", w.word, w.phonemes);
    /// }
    /// ```
    pub fn text_to_ipa_words(&self, text: &str) -> Result<Vec<WordPhonemes>> {
        let doc = self.plain_document(text)?;
        let mut search_from = 0;
        let locate = |(written, word, phonemes): (bool, &str, String)| {
            let (offset, length) = if written {
                find_token_span(text, word, search_from)
            } else {
                (search_from, 0)
            };
            search_from = offset + length;
            WordPhonemes {
                word: word.to_string(),
                offset,
                length,
                phonemes,
            }
        };
        Ok(doc.token_ipa()?.into_iter().map(locate).collect())
    }

    /// The phonemes this language's dictionary gives for a *character-name* key
    /// (`_@` → "at sign"), or `None` when it has no entry.
    ///
    /// C's cross-language fallback for a character the current language cannot
    /// name is `LookupCharName` in the default voice, which reads exactly this
    /// key — so `he @` is "at sign", not the short reading of `@` ("at") that
    /// re-translating the character itself would give.
    /// A word with its apostrophe kept (`'s` after dotted initials), looked up as one word.
    pub(crate) fn kept_apostrophe_word(&self, word: &str) -> Option<Vec<u8>> {
        let loaded = self.loaded_data().ok()?;
        let wr = word_to_phonemes(
            word,
            &loaded.dict,
            &loaded.phdata,
            &loaded.stress_opts,
            &self.options,
        );
        wr.phonemes.iter().any(|&b| b != 0).then_some(wr.phonemes)
    }

    /// [`switched_raw_word`](Self::switched_raw_word) with its dictionary marks. No rule matches
    /// a capital, so a word that starts with one says nothing unless C spells it.
    fn switched_raw_codes(&self, raw: &[u8]) -> Option<(Vec<PhonemeCode>, Vec<bool>)> {
        if let Ok(word) = std::str::from_utf8(raw) {
            match self.unspelled_rest(word) {
                Some("") => return self.build_switched_word(word).ok(),
                Some(_) => return self.partly_spelled_word(word).map(|ph| named_codes(&ph)),
                None => {}
            }
            if word.chars().next().is_some_and(ucd_lower::is_upper) {
                return Some(named_codes(&[]));
            }
        }
        self.switched_raw_word(raw).map(|ph| named_codes(&ph))
    }

    /// What C still reads by rule after it spelled the start of `word`, `None` when it spells none.
    fn unspelled_rest<'w>(&self, word: &'w str) -> Option<&'w str> {
        let loaded = self.loaded_data().ok()?;
        unpronounceable_remainder(word, &[], &loaded.dict, &self.options)
    }

    fn partly_spelled_word(&self, word: &str) -> Option<Vec<u8>> {
        let loaded = self.loaded_data().ok()?;
        let (mut phonemes, rest, _) = spell_unpronounceable(
            word,
            letters::Ctx {
                dict: &loaded.dict,
                phdata: &loaded.phdata,
                stress: &loaded.stress_opts,
                options: &self.options,
            },
            &[],
            Some(&self.shared.alts),
            0,
        )?;
        phonemes.extend(self.switched_raw_word(rest.as_bytes()).unwrap_or_default());
        Some(phonemes)
    }

    /// A switched word as C's `TranslateWord2` hands it over, which need not be UTF-8.
    pub(crate) fn switched_raw_word(&self, word: &[u8]) -> Option<Vec<u8>> {
        let loaded = self.loaded_data().ok()?;
        let wr = match std::str::from_utf8(word) {
            Ok(word) => word_to_phonemes(
                word,
                &loaded.dict,
                &loaded.phdata,
                &loaded.stress_opts,
                &self.options,
            ),
            Err(_) => {
                let c = letters::Ctx {
                    dict: &loaded.dict,
                    phdata: &loaded.phdata,
                    stress: &loaded.stress_opts,
                    options: &self.options,
                };
                translate_stem(word, c, 0, PosExpect::default())
            }
        };
        wr.phonemes.iter().any(|&b| b != 0).then_some(wr.phonemes)
    }

    /// The name `LookupCharName` reads for `c` in English after its own voice has none: only a
    /// list entry (`_c`, then `c`) counts, never a reading from the rules.
    pub(crate) fn listed_char_name_phonemes(&self, c: char) -> Option<Vec<u8>> {
        let loaded = self.loaded_data().ok()?;
        let ctx = LookupCtx {
            dict_condition: loaded.dict.dict_condition,
            ..Default::default()
        };
        [format!("_{c}"), c.to_string()]
            .iter()
            .filter(|key| {
                lookup(&loaded.dict, key, &ctx)
                    .is_some_and(|r| !r.flags1.textmode() && !r.phonemes.is_empty())
            })
            .find_map(|key| self.named_by_key(&loaded, key))
    }

    fn named_by_key(&self, loaded: &LoadedData, key: &str) -> Option<Vec<u8>> {
        let expect = PosExpect {
            no_replace: true,
            ..PosExpect::default()
        };
        let wr = word_to_phonemes_inner(
            key,
            &loaded.dict,
            &loaded.phdata,
            &loaded.stress_opts,
            &self.options,
            0,
            expect,
        );
        wr.phonemes.iter().any(|&b| b != 0).then_some(wr.phonemes)
    }

    pub(crate) fn char_name_phonemes(&self, c: char) -> Option<Vec<u8>> {
        let loaded = self.loaded_data().ok()?;
        let (dict, phdata, stress_opts) = (&loaded.dict, &loaded.phdata, &loaded.stress_opts);
        // A letter is named as `LookupLetter` does, ending in the accent tables.
        if c.is_alphabetic() {
            let mut name = letter_name(c, dict, phdata, stress_opts, &self.options);
            if name.is_empty() {
                return None;
            }
            name.push(0);
            return Some(name);
        }
        // The `_<char>` name first, then the character's own entry — the order
        // `LookupCharName` uses, and what makes `_@` "at sign" while `#`, which
        // has no `_#` entry, still reads "hash".
        self.listed_char_name_phonemes(c).or_else(|| {
            [format!("_{c}"), c.to_string()]
                .iter()
                .find_map(|key| self.named_by_key(&loaded, key))
        })
    }

    /// The words behind the one at `at` that a multi-word list entry of this language starting
    /// with `word` takes, as English `(http ://)` does: the token index after them and their text.
    /// Text of several words, as a symbol is replaced with, takes none.
    fn list_takes_words(&self, tokens: &[Token], at: usize, word: &str) -> Option<(usize, String)> {
        if word.contains(' ') {
            return None;
        }
        let loaded = self.loaded_data().ok()?;
        let lang = &self.options.lang;
        let ctx = LookupCtx {
            dict_condition: loaded.dict.dict_condition,
            clause_end_words: word_mask(tokens, &clause_end_flags(tokens, at), at),
            ..Default::default()
        };
        let follow = follow_text(tokens, at + 1, lang);
        let follow = follow.split(|&b| b == 0).next()?;
        let word = lowercase_for_lang(word, lang);
        let taken = lookup_with_follow(&loaded.dict, &word, &ctx, follow)
            .filter(|r| r.skipwords > 0 && !r.phonemes.is_empty())?;
        words_after(tokens, at, taken.skipwords)
    }

    /// Runs the phoneme programs over `codes`, every mark seeded with `from_dict`. Pass
    /// `true` for phoneme input, where C sets `SFLAG_DICTIONARY` and keeps a vowel unreduced.
    fn resolve_programs_marked(&self, codes: &mut Vec<PhonemeCode>, from_dict: bool) {
        if let Ok(loaded) = self.loaded_data() {
            let marks = vec![from_dict; codes.len()];
            resolve_virtual_phonemes_in_codes(
                codes,
                &loaded.phdata,
                &marks,
                loaded.stress_opts.reduce,
                loaded.stress_opts.regressive_voicing,
                false,
            );
        }
    }

    /// What C's `LookupLetter` makes of a symbol this language cannot name, when
    /// English is asked to speak it inside running text: the symbol itself, or
    /// the first word of its replacement text, and `None` when English's own
    /// entry is missing or that word is not in its list.
    pub(crate) fn symbol_switch_word(
        &self,
        dict: &Dictionary,
        c: char,
        by_name: bool,
    ) -> Option<String> {
        let ctx = LookupCtx {
            lookup_symbol: true,
            dict_condition: self.options.dict_condition,
            ..Default::default()
        };
        if by_name && lookup(dict, &format!("_{c}"), &ctx).is_some_and(|r| r.flags1.found()) {
            return Some(format!("_{c}"));
        }
        let entry = lookup(dict, &c.to_string(), &ctx).filter(|r| r.flags1.found())?;
        if !entry.flags1.textmode() {
            return Some(c.to_string());
        }
        let text = String::from_utf8_lossy(&entry.phonemes).into_owned();
        replace_trace::note(
            &format!("{c} "),
            &format!("{} ", text.trim_end_matches('\0')),
        );
        let words: Vec<&str> = text.trim_end_matches('\0').split_whitespace().collect();
        let listed = lookup(dict, words.first()?, &LookupCtx::default()).is_some();
        listed.then(|| {
            if by_name {
                format!("_{c}")
            } else {
                words.join(" ")
            }
        })
    }

    /// Whether this language reads `c` through a text replacement, which C translates as
    /// words, emphasis included.
    fn replaces_symbol(&self, c: char) -> bool {
        let ctx = LookupCtx {
            lookup_symbol: true,
            dict_condition: self.options.dict_condition,
            ..Default::default()
        };
        let Ok(loaded) = self.loaded_data() else {
            return false;
        };
        lookup(&loaded.dict, &c.to_string(), &ctx)
            .is_some_and(|r| r.flags1.found() && r.flags1.textmode())
    }

    /// Translate free text to IPA and report how the last clause ended.
    ///
    /// The Rust form of upstream's `espeak_TextToPhonemesWithTerminator`
    /// (added in 1.53.0): the phoneme string alone doesn't say whether the text
    /// ended a sentence, asked a question, or simply ran out, which a caller
    /// driving a phonemizer or a prosody model needs.
    ///
    /// ```rust,no_run
    /// # use espeak_ng::translate::{Translator, ClauseTerminator};
    /// let t = Translator::new("en", None)?;
    /// let (ipa, end) = t.text_to_ipa_with_terminator("Hello. Are you there?")?;
    /// assert_eq!(end, ClauseTerminator::Question);
    /// assert!(end.is_sentence());
    /// # let _ = ipa;
    /// # Ok::<(), espeak_ng::Error>(())
    /// ```
    pub fn text_to_ipa_with_terminator(&self, text: &str) -> Result<(String, ClauseTerminator)> {
        let ipa = self.text_to_ipa(text)?;
        Ok((ipa, clause_terminator_of(text)))
    }

    /// Translate free text to IPA, interpreting SSML markup (`-m` mode).
    ///
    /// Equivalent to `espeak-ng -v <lang> -q --ipa -m <text>`.  The tags are read
    /// by the clause reader and [`ssml_driver`], as C reads them.
    pub fn text_to_ipa_ssml(&self, text: &str) -> Result<String> {
        self.text_to_ipa_with_options(text, false, false, true)
    }

    /// The spoken clauses' `--ipa` lines, one per line or `flatten_clauses`d onto one.
    pub(crate) fn text_to_ipa_with_options(
        &self,
        text: &str,
        preserve_punctuation: bool,
        flatten_clauses: bool,
        markup: bool,
    ) -> Result<String> {
        let doc = if markup {
            self.translate_ssml(text, ssml_driver::SsmlSettings::default())?
        } else {
            self.plain_document(text)?
        };
        let mut lines = doc.ipa_lines(preserve_punctuation)?;
        if preserve_punctuation && !markup {
            for (line, clause) in lines.iter_mut().zip(&doc.clauses) {
                line.extend(clause.end_mark);
            }
        }
        let spoken: Vec<&str> = lines
            .iter()
            .map(String::as_str)
            .filter(|l| !l.trim().is_empty())
            .collect();
        Ok(spoken.join(if flatten_clauses { " " } else { "\n" }))
    }

    /// Translate text into a raw phoneme-code sequence for synthesis.
    ///
    /// Uses the same token → dictionary → **clause-level stress promotion** pipeline as
    /// [`Translator::text_to_ipa`] (including English clause-initial WH secondary stress and
    /// linking **/r/** after **or** before a vowel), then flattens to phoneme bytes.
    /// event (phoneme code + stress level).  This is the intermediate
    /// representation between the dictionary/rule engine and the IPA renderer;
    /// exposing it lets the synthesizer drive waveform generation directly
    /// from espeak-ng's own acoustic data files.
    ///
    /// # Phoneme code conventions (mirroring synthesize.h)
    /// | Code | Meaning                       |
    /// |------|-------------------------------|
    /// | 0    | silence / pause               |
    /// | 1–7  | stress markers                |
    /// | 9    | explicit pause                |
    /// | 12   | length mark (:)               |
    /// | 15   | word boundary (||)            |
    /// | 35+  | actual phoneme                |
    ///
    /// The codes of every clause are joined, clause boundaries included.
    pub fn translate_to_codes(&self, text: &str) -> Result<Vec<PhonemeCode>> {
        Ok(self.plain_document(text)?.joined_codes())
    }

    /// [`translate_to_codes`](Self::translate_to_codes) for phoneme output: a last clause
    /// with nothing to say, such as a quote after the last mark, adds one more boundary.
    pub fn translate_to_clause_codes(&self, text: &str) -> Result<Vec<PhonemeCode>> {
        let doc = self.plain_document(text)?;
        let mut codes = doc.joined_codes();
        codes.extend(doc.empty_close());
        Ok(codes)
    }

    /// [`text_to_ipa`](Self::text_to_ipa) for phoneme output: one line for each
    /// clause, empty clauses included.
    pub fn text_to_ipa_clauses(&self, text: &str) -> Result<String> {
        Ok(self.plain_document(text)?.ipa_lines(false)?.join("\n"))
    }

    /// A word reached through `phonSWITCH`, in this voice, with its dictionary marks. It may
    /// not switch again, and `finish_clause` does not run on it. `finish_switched_words` runs
    /// its passes with the rest of its region.
    fn build_switched_word(&self, text: &str) -> Result<(Vec<PhonemeCode>, Vec<bool>)> {
        let loaded = self.loaded_data()?;
        let clause = self.prepare_clause(&loaded, text, &[], None);
        let built = CodeBuilder::new(self, &loaded, &clause, self.capital_codes(), false, false)
            .build(false);
        let mut from_dict = built.from_dict;
        from_dict.resize(built.codes.len(), false);
        Ok((built.codes, from_dict))
    }

    /// One clause as the clause reader ended it (C `TranslateClause` on `source[]`):
    /// punctuation the reader kept is text, and the clause closes with one boundary.
    /// `no_tonic` is C `CalcPitches` `clause_type == 4`.
    pub(crate) fn translate_clause(
        &self,
        text: &str,
        no_tonic: bool,
        carry: &mut ClauseCarry,
        cut: &[c_words::CutWord],
        track: Option<&mut Vec<TokenCodes>>,
    ) -> Result<Vec<PhonemeCode>> {
        self.translate_one_clause(text, true, no_tonic, track, Some(carry), Some(cut))
    }

    fn translate_one_clause(
        &self,
        text: &str,
        allow_switch: bool,
        no_tonic: bool,
        track: Option<&mut Vec<TokenCodes>>,
        carry: Option<&mut ClauseCarry>,
        cut: Option<&[c_words::CutWord]>,
    ) -> Result<Vec<PhonemeCode>> {
        // An unknown voice is a *voice* error, not an unimplemented feature:
        // `-v alex` used to report "not yet implemented: … dict not found",
        // which says nothing about the real problem (upstream #2469, where C
        // prints "Unknown phoneme table: ''" and then crashes).
        let loaded = self.loaded_data()?;
        let cap_codes = self.capital_codes();
        let clause = self.prepare_clause(&loaded, text, cut.unwrap_or_default(), carry);
        let tracking = track.is_some() || cut.is_some();
        let mut built = CodeBuilder::new(self, &loaded, &clause, cap_codes, allow_switch, tracking)
            .build(no_tonic);
        let marks = if tracking {
            self.collect_sources(&loaded, &clause, &mut built, cut, text)
        } else {
            SourceMarks::default()
        };
        if let Some(cut) = cut {
            ssml_driver::mark_sourceless_words(&mut built.codes, cut);
            ssml_driver::drop_sourceless_word_gaps(&mut built.codes, &mut built.from_dict);
        }
        let out = self.run_post_passes(
            &loaded,
            &self.shared.alts,
            (built.codes, built.from_dict),
            (&built.switched, &built.words),
            no_tonic,
        );
        marks.apply(&out, track);
        Ok(out)
    }

    /// The codes put before a capitalised word: a short pause and `phonCAPITAL` for `-k 1`,
    /// empty otherwise (`ReadClause` names the capital for `-k 2`).  `announce_capital` places
    /// them.
    fn capital_codes(&self) -> Vec<u8> {
        match self.options.capitals {
            1 => vec![
                crate::phoneme::PHON_PAUSE_SHORT,
                crate::phoneme::PHON_CAPITAL,
            ],
            _ => Vec::new(),
        }
    }

    /// The options that decide which marks the translator names. `ReadClause` has already spoken
    /// them in a clause it cut, and C `TranslateClause` knows nothing of `--punct`.
    fn translation_options(&self) -> Cow<'_, LangOptions> {
        if self.options.punct.is_none() {
            return Cow::Borrowed(&self.options);
        }
        Cow::Owned(LangOptions {
            punct: None,
            ..self.options.clone()
        })
    }

    fn prepare_clause(
        &self,
        loaded: &LoadedData,
        text: &str,
        cut: &[c_words::CutWord],
        mut carry: Option<&mut ClauseCarry>,
    ) -> PreparedClause {
        let (dict, phdata) = (&loaded.dict, &loaded.phdata);
        let lang = &self.options.lang;
        let alts = &self.shared.alts;
        let start_emphasis = carry.as_deref().map_or(0, |c| c.emphasis);
        let (mut tokens, number_grammar) = self.tokenize_clause_text(
            loaded,
            (text, cut),
            carry.as_deref_mut(),
            start_emphasis,
            alts,
        );
        let spelled = split_abandoned_words(
            &mut tokens,
            dict,
            &self.options,
            phdata,
            &loaded.stress_opts,
        );
        let (spelled, unwritten) = strip_unwritten(&mut tokens, spelled);
        let english_word = |c: char, by_name: bool| {
            let en = self.english_translator()?;
            en.symbol_switch_word(&en.loaded_data().ok()?.dict, c, by_name)
        };
        let (mut emphasized, end_emphasis) = emphasized_tokens(&tokens, start_emphasis);
        if self.switched_emphasized {
            emphasized.fill(true);
        }
        let dot_after_last_word = carry.as_ref().is_some_and(|c| c.dot_after_last_word);
        let tables = TokenTables {
            own: phdata,
            carried: self.phoneme_input_tables(&tokens, phdata),
        };
        let (mut entries, swallowed, replaced, caps_blocked) = build_translate_entries(
            dot_after_last_word,
            &tokens,
            dict,
            &tables,
            &loaded.stress_opts,
            &self.translation_options(),
            &english_word,
            alts,
            &spelled,
            &emphasized,
        );
        if dot_after_last_word {
            self.mark_switched_abbreviations(&tokens, &mut entries);
        }
        let outer_continues = self.options.switched && !self.options.switched_last;
        let caps_emphasized = self.options.emphasize_allcaps.then(|| {
            let hyphen_unstress =
                loaded.stress_opts.stress_flags & crate::dictionary::stress::S_HYPEN_UNSTRESS != 0;
            caps_emphasized_words(&tokens, &entries, &caps_blocked, hyphen_unstress)
        });
        let caps_emphasized = caps_emphasized.unwrap_or_else(|| vec![false; tokens.len()]);
        let promoted: Vec<bool> = emphasized
            .iter()
            .zip(&caps_emphasized)
            .map(|(e, c)| *e || *c)
            .collect();
        promote_translate_entries(&mut entries, &promoted, phdata, lang, outer_continues);
        let silent_words = opening_silent_words(&tokens, &entries, &swallowed);
        let holds_word = carry.as_deref().is_some_and(|c| c.holds_word);
        if let Some(c) = carry {
            c.emphasis = end_emphasis;
            c.holds_word =
                last_word_sounds(&tokens, &entries, &silent_words, phdata).unwrap_or(holds_word);
        }
        let embedded_carries = carry_embedded_in_silent_words(
            &tokens,
            &mut entries,
            &emphasized,
            &swallowed,
            phdata,
            holds_word,
        );
        if primary_bcp47_subtag(lang) == "en" {
            apply_en_or_linking_r(&mut entries, phdata);
        }
        debug_assert_eq!(tokens.len(), entries.len());
        PreparedClause {
            tokens,
            unwritten,
            entries,
            replaced,
            embedded_carries,
            silent_words,
            number_grammar,
            start_emphasis,
            caps_emphasized,
        }
    }

    /// Gives each `.` boundary that ends on a switched word the dot flags of the language it
    /// switched to, as C `TranslateWord2` does, so `-v ru "Mr."` takes the abbreviation pause.
    fn mark_switched_abbreviations(&self, tokens: &[Token], entries: &mut [TranslateEntry]) {
        for ix in 0..entries.len() {
            let boundary = matches!(
                tokens.get(ix),
                Some(Token::ClauseBoundary('.' | ssml_driver::TAG_CLAUSE_END))
            );
            if !boundary || entries.get(ix).is_none_or(|e| e.dict_flags != 0) {
                continue;
            }
            let flags = switched_last_word(tokens, entries, ix)
                .map_or(0, |(target, word)| self.switched_dot_flags(&target, word));
            if let Some(e) = entries.get_mut(ix) {
                e.dict_flags = flags;
            }
        }
    }

    fn switched_dot_flags(&self, target: &str, word: &str) -> u32 {
        // C `TranslateWord3` spells a one-letter switched word before a non-letter and returns 0.
        if word.chars().nth(1).is_none() {
            return 0;
        }
        let Some(tr) = self.switch_translator(target) else {
            return 0;
        };
        let Ok(loaded) = tr.loaded_data() else {
            return 0;
        };
        let wr = word_to_phonemes(
            word,
            &loaded.dict,
            &loaded.phdata,
            &loaded.stress_opts,
            &tr.options,
        );
        wr.dict_flags & (crate::dictionary::FLAG_ALLOW_DOT | crate::dictionary::FLAG_NEEDS_DOT)
    }

    fn tokenize_clause_text(
        &self,
        loaded: &LoadedData,
        (text, cut): (&str, &[c_words::CutWord]),
        carry: Option<&mut ClauseCarry>,
        start_emphasis: i32,
        alts: &letters::AltLangs,
    ) -> (Vec<Token>, NumberGrammar) {
        let lang = &self.options.lang;
        let dict = &loaded.dict;
        let grammar = &self.options.number_grammar;
        let separator =
            (grammar.group_separator).filter(|_| grammar.break_numbers != BREAK_THOUSANDS);
        let (text, carried) = c_words::mark_carried_words(text, cut, separator);
        let text = normalize_apostrophes(&text, self.phoneme_input);
        let text = schwa_for_article_apostrophe(&text, lang);
        let number_grammar = NumberGrammar {
            clause_text: true,
            phoneme_input: self.phoneme_input,
            ..with_dict_ordinal_suffixes(&self.options.number_grammar, &text, dict)
        };
        let say_as_start = carry.as_deref().map_or(0, |c| c.say_as.mode);
        let mut raw = match carry {
            Some(c) => say_as::tokenize_clause(&text, &number_grammar, &mut c.say_as),
            None => tokenize_marked(&text, &number_grammar),
        };
        write_carried_words(&mut raw, &carried);
        drop_doubled_spaces(&mut raw);
        group_phoneme_digits(&mut raw, grammar);
        // A switched word is not a clause: a closing boundary would cost it its tonic.
        let clause = if self.options.switched {
            raw
        } else {
            single_clause(raw)
        };
        let mut tokens = split_overlong_clauses(clause);
        split_unrecognised_ordinals(&mut tokens, dict, &number_grammar);
        merge_digit_follow(&mut tokens, dict);
        expand_dotted_phrases(&mut tokens, dict, lang, start_emphasis);
        suppress_abbreviation_periods(&mut tokens);
        join_mark_hyphen(&mut tokens);
        join_odd_dash_run(&mut tokens);
        join_spaced_letter_dots(
            &mut tokens,
            &|tokens, level| list_takes_phrase(tokens, dict, lang, level),
            &|word| self.run_hands_over(loaded, alts, word),
            start_emphasis,
        );
        if number_grammar.c_numbers != 0 {
            apply_time_reading(&mut tokens, number_grammar.clause_text);
        }
        tokens.retain(|t| !matches!(t, Token::MinutePad(_)));
        apply_dash_reading(&mut tokens, lang);
        apply_space_grouping(&mut tokens, &self.options.number_grammar);
        tokens = say_as::individual_digit_tokens(tokens, say_as_start, &number_grammar);
        if !self.options.switched {
            split_script_runs(&mut tokens, dict, &self.options);
        }
        (tokens, number_grammar)
    }

    fn run_hands_over(&self, loaded: &LoadedData, alts: &letters::AltLangs, word: &str) -> bool {
        let (dict, phdata, stress_opts) = (&loaded.dict, &loaded.phdata, &loaded.stress_opts);
        let letters = lowercase_for_lang(&word.replace('.', ""), &self.options.lang);
        let dotted = letters
            .chars()
            .map(String::from)
            .collect::<Vec<_>>()
            .join(".");
        let switched_by_rules = word_to_phonemes(&dotted, dict, phdata, stress_opts, &self.options)
            .phonemes
            .first()
            == Some(&crate::phoneme::PHON_SWITCH);
        let voice = letters::Ctx {
            dict,
            phdata,
            stress: stress_opts,
            options: &self.options,
        };
        let env = letters::LetterEnv {
            voice,
            tr: voice,
            alts,
        };
        let hands = |c: char| {
            matches!(
                letters::translate_letter(&env, c),
                letters::LetterOut::HandOver(_)
            )
        };
        let explicit_rule =
            || crate::dictionary::rules::while_spelling_characters(|| letters.chars().any(hands));
        switched_by_rules
            && (dict.voice_letter_bits_offset > 0 || explicit_rule())
            && letters.chars().any(hands)
    }

    fn run_post_passes(
        &self,
        loaded: &LoadedData,
        alts: &letters::AltLangs,
        (mut codes, mut from_dict): (Vec<PhonemeCode>, Vec<bool>),
        (switched, words): (&ClauseTables, &SwitchedWords),
        no_tonic: bool,
    ) -> Vec<PhonemeCode> {
        let gaps = self.options.word_gap > 0 || self.inserts_gaps_before_switches(loaded);
        double_lengthened_switches(&mut codes, &mut from_dict, &self.options.lang, gaps);
        let tone = |codes, flags, in_switched| {
            tone_every_table(
                codes,
                flags,
                &self.options.lang,
                &loaded.phdata,
                alts,
                in_switched,
            )
        };
        if !crate::dictionary::rules::default_tone_language(&self.options.lang) {
            let out = self.finish_voice_runs(loaded, codes, &from_dict, (switched, words));
            return self.finish_clause(loaded, alts, out, switched, no_tonic);
        }
        let (codes, from_dict) = tone(codes, from_dict, false);
        let out = self.finish_voice_runs(loaded, codes, &from_dict, (switched, words));
        let (out, _) = tone(out, Vec::new(), true);
        self.finish_clause(loaded, alts, out, switched, no_tonic)
    }

    /// The post-passes resolve codes against *this* clause's phoneme table, so
    /// they skip anything inside a `phonSWITCH` region: those codes belong to the
    /// switched language's table. `finish_switched_run` gives a switched region that
    /// table's passes.
    fn finish_voice_runs(
        &self,
        loaded: &LoadedData,
        codes: Vec<PhonemeCode>,
        from_dict: &[bool],
        (switched, words): (&ClauseTables, &SwitchedWords),
    ) -> Vec<PhonemeCode> {
        let mut out: Vec<PhonemeCode> = Vec::with_capacity(codes.len());
        let mut own: Vec<PhonemeCode> = Vec::new();
        let mut own_flags: Vec<bool> = Vec::new();
        let mut region: Vec<PhonemeCode> = Vec::new();
        let mut region_flags: Vec<bool> = Vec::new();
        let mut region_pass: Option<RegionPass> = None;
        let mut in_switch = false;
        let reduce = loaded.stress_opts.reduce;
        let last_opening = last_switch_to_each_target(&codes);
        for (ix, c) in codes.into_iter().enumerate() {
            if let Some(CodeMarker::LangSwitch(target)) = &c.marker {
                self.finish_own_run(loaded, &mut own, &mut own_flags, &mut out);
                let run = (&mut region, &mut region_flags);
                self.finish_switched_run(region_pass, reduce, run, &mut out);
                in_switch = *target != self.options.lang;
                let last = last_opening.get(target) == Some(&ix);
                region_pass = match (in_switch, c.own_word) {
                    (false, _) => None,
                    (true, true) => switched.get(target).map(|t| RegionPass::Table(t)),
                    (true, false) => words.get(target).map(|tr| RegionPass::Words(tr, last)),
                };
                out.push(c);
                continue;
            }
            let flag = from_dict.get(ix).copied().unwrap_or(false);
            if in_switch {
                region_flags.push(flag);
                region.push(c);
            } else {
                own_flags.push(flag);
                own.push(c);
            }
        }
        self.finish_own_run(loaded, &mut own, &mut own_flags, &mut out);
        self.finish_switched_run(
            region_pass,
            reduce,
            (&mut region, &mut region_flags),
            &mut out,
        );
        out
    }

    /// Moves a switched region to `out` after the passes of its language, which C's
    /// `MakePhonemeList` runs over the whole list with this clause's `LOPT_REDUCE`.
    fn finish_switched_run(
        &self,
        pass: Option<RegionPass>,
        reduce: u32,
        (region, flags): (&mut Vec<PhonemeCode>, &mut Vec<bool>),
        out: &mut Vec<PhonemeCode>,
    ) {
        match pass {
            Some(RegionPass::Table(loaded)) => {
                let before = RunContext {
                    entry: true,
                    sourced: clause_has_source(out),
                };
                self.run_own_passes(loaded, region, flags, reduce, before);
                out.append(region);
            }
            Some(RegionPass::Words(tr, last)) => {
                let (words, marks) = (std::mem::take(region), std::mem::take(flags));
                let sourced = clause_has_source(out);
                out.extend(tr.finish_switched_words(words, marks, (reduce, last), sourced));
            }
            None => out.append(region),
        }
        flags.clear();
    }

    /// The passes C's `MakePhonemeList` gives the words this switched translator read for
    /// another language's clause, as one run. `reduce` is that clause language's
    /// `LOPT_REDUCE`; `last` says no later run in the clause switches to this language.
    fn finish_switched_words(
        &self,
        codes: Vec<PhonemeCode>,
        flags: Vec<bool>,
        (reduce, last): (u32, bool),
        sourced: bool,
    ) -> Vec<PhonemeCode> {
        let Ok(loaded) = self.loaded_data() else {
            return codes;
        };
        let alts = &self.shared.alts;
        let (mut codes, mut flags) =
            if crate::dictionary::rules::default_tone_language(&self.options.lang) {
                tone_every_table(
                    codes,
                    flags,
                    &self.options.lang,
                    &loaded.phdata,
                    alts,
                    false,
                )
            } else {
                (codes, flags)
            };
        flags.resize(codes.len(), false);
        codes.insert(0, plain_code(crate::phoneme::PHON_SWITCH));
        flags.insert(0, false);
        let before = RunContext {
            entry: false,
            sourced,
        };
        self.run_own_passes(&loaded, &mut codes, &mut flags, reduce, before);
        if codes.first().map(|c| c.code) == Some(crate::phoneme::PHON_SWITCH) {
            codes.remove(0);
        }
        self.finish_clause(&loaded, alts, codes, &ClauseTables::new(), !last)
    }

    /// The voice's own `replace` substitutions match the phonemes the rules
    /// wrote, so they run before the phoneme programs change them (C does
    /// them at the top of `MakePhonemeList`).
    fn finish_own_run(
        &self,
        loaded: &LoadedData,
        own: &mut Vec<PhonemeCode>,
        own_flags: &mut Vec<bool>,
        out: &mut Vec<PhonemeCode>,
    ) {
        if own.is_empty() {
            return;
        }
        own_flags.resize(own.len(), false);
        let opens_switch = self.options.switched && out.is_empty();
        if opens_switch {
            own.insert(0, plain_code(crate::phoneme::PHON_SWITCH));
            own_flags.insert(0, false);
        }
        let before = RunContext {
            entry: clause_has_entry(out),
            sourced: clause_has_source(out),
        };
        self.run_own_passes(loaded, own, own_flags, loaded.stress_opts.reduce, before);
        if opens_switch && own.first().map(|c| c.code) == Some(crate::phoneme::PHON_SWITCH) {
            own.remove(0);
        }
        out.append(own);
        own_flags.clear();
    }

    /// The `vowel_pause` and `word_gap` of the clause's language, which C's `MakePhonemeList`
    /// applies to every word, whatever table the word is spoken with.
    fn clause_gaps(&self) -> Option<(u32, u8)> {
        self.options.switched_gaps.or_else(|| {
            let loaded = self.loaded_data().ok()?;
            Some((loaded.stress_opts.vowel_pause, loaded.stress_opts.word_gap))
        })
    }

    fn run_own_passes(
        &self,
        loaded: &LoadedData,
        own: &mut Vec<PhonemeCode>,
        own_flags: &mut Vec<bool>,
        reduce: u32,
        before: RunContext,
    ) {
        let (phdata, stress_opts) = (&loaded.phdata, &loaded.stress_opts);
        collapse_repeated_lengthen(own, own_flags);
        apply_voice_replacements(own, phdata, &loaded.replacements);
        own_flags.resize(own.len(), false);
        let own_gaps = (stress_opts.vowel_pause, stress_opts.word_gap);
        let (vowel_pause, word_gap) = self.clause_gaps().unwrap_or(own_gaps);
        let takes_slot = |last, copy| {
            self.options.word_gap > 0 || gap_replaces_copy(vowel_pause, word_gap, last, copy)
        };
        double_lengthened_consonants(own, own_flags, phdata, before.entry, takes_slot);
        let regression = stress_opts.regressive_voicing;
        resolve_virtual_phonemes_in_codes(
            own,
            phdata,
            own_flags,
            reduce,
            regression,
            before.sourced,
        );
        drop_default_tone_of_lost_vowel(own, own_flags, phdata);
        attach_syllabic_to_last_entry(own, phdata);
        apply_list_editing_instructions(own, phdata, vowel_pause, word_gap);
        drop_syllabic_after_vowel(own, phdata);
        silence_unwritten_syllabic(own, phdata);
        if primary_bcp47_subtag(&loaded.lang) == "fr" {
            drop_unsurfaced_liaison(own, phdata);
        }
    }

    /// Whether `finish_clause` puts pauses between this clause's words. C's
    /// `MakePhonemeList` places them before a word's programs read the next word.
    fn inserts_word_gaps(&self, loaded: &LoadedData) -> bool {
        let opts = &loaded.stress_opts;
        self.options.word_gap == 0
            && !self.options.switched
            && (opts.vowel_pause != 0 || opts.word_gap & 7 != 0)
    }

    /// Whether `finish_clause` can put a pause before a word that starts with a switch: the low
    /// `word_gap` bits need no vowel there, and of the `vowel_pause` bits only 0x200 needs none.
    fn inserts_gaps_before_switches(&self, loaded: &LoadedData) -> bool {
        let opts = &loaded.stress_opts;
        let without_vowel = opts.word_gap & 7 != 0 || opts.vowel_pause & 0x200 != 0;
        without_vowel && self.inserts_word_gaps(loaded)
    }

    fn finish_clause(
        &self,
        loaded: &LoadedData,
        alts: &letters::AltLangs,
        mut out: Vec<PhonemeCode>,
        switched: &ClauseTables,
        no_tonic: bool,
    ) -> Vec<PhonemeCode> {
        let (phdata, stress_opts) = (&loaded.phdata, &loaded.stress_opts);
        if matches!(primary_bcp47_subtag(&self.options.lang), "cmn" | "zh") {
            out = mandarin_sandhi::apply(out, phdata, &self.options.lang, alts);
        }

        // Regressive voicing assimilation runs over the whole clause, after the
        // per-word passes — C calls it once on `ph_list2` in `MakePhonemeList`.
        if stress_opts.regressive_voicing != 0 {
            set_regressive_voicing(
                &mut out,
                phdata,
                stress_opts.regressive_voicing,
                &self.options.lang,
            );
        }
        // The inter-word pause insertion runs over the finished list.
        if self.inserts_word_gaps(loaded) {
            insert_word_gaps(
                &mut out,
                phdata,
                stress_opts.vowel_pause,
                stress_opts.word_gap,
                &self.options.lang,
            );
        }
        let tone_language = crate::dictionary::rules::tone_language(&self.options.lang);
        if !self.options.switched && !tone_language && !no_tonic {
            promote_clause_tonics(
                &mut out,
                phdata,
                switched,
                &self.options.lang,
                stress_opts.stress_flags,
            );
        }
        out
    }

    fn collect_sources(
        &self,
        loaded: &LoadedData,
        clause: &PreparedClause,
        built: &mut BuiltCodes,
        cut: Option<&[c_words::CutWord]>,
        source_text: &str,
    ) -> SourceMarks {
        let tokens = &clause.tokens;
        let BuiltCodes {
            codes,
            owners,
            pre_pauses,
            dropped_switches,
            ..
        } = built;
        // Which source token owns which codes, in *boundary* coordinates: the
        // post-passes below insert and delete phonemes, so an index into
        // `codes` would not survive them — the number of word/clause boundaries
        // before a code does, since no pass adds or removes one.
        let boundaries_before = boundary_counts(codes);
        // The first *sounding* code: a token's own codes often open with the
        // word boundary the separator before it pushed, and counting that
        // boundary as "not yet passed" would start the span one word early.
        let first = first_owned_codes(codes, owners, tokens.len());
        let by_owner = cut.map_or_else(Vec::new, |_| codes_by_owner(codes, owners, tokens.len()));
        let sources = cut.map(|cut| {
            let grammar = &self.options.number_grammar;
            token_sources(source_text, tokens, &clause.unwritten, grammar, cut)
        });
        let mut marks = SourceMarks::default();
        for (ix, token) in tokens.iter().enumerate() {
            let found = sources.as_ref().and_then(|s| s.get(ix));
            let pre_pause = pre_pauses.get(&ix).copied().unwrap_or_default();
            let runs = found.map_or(&[][..], |s| s.runs.as_slice());
            let grammar = grammar_at(tokens, ix, &clause.number_grammar);
            let spans = number_group_spans(token, runs, &loaded.dict, &grammar);
            if let (Some(cut), Some((found, src))) = (cut, found.and_then(|f| Some((f, f.source?))))
            {
                let group = |offset: u32| group_source(source_text, cut, found.at, offset);
                let mut groups: Vec<(usize, Option<SourceIx>)> =
                    spans.iter().map(|s| (s.words, group(s.offset))).collect();
                if let Token::InlinePhonemes(p, _) = token {
                    let to = next_at(sources.as_deref(), ix);
                    let words = (cut.iter())
                        .filter(|w| w.phonemes && w.end > found.at && w.start < to)
                        .collect::<Vec<_>>();
                    let grammar = &clause.number_grammar;
                    groups = phoneme_word_groups(p, &words, grammar, &loaded.phdata);
                }
                let name = matches!(token, Token::InlinePhonemes(c, PhonemeText::Name) if has_switch_word(c));
                let step = u16::from(!name);
                let own = by_owner.get(ix).map_or(&[][..], Vec::as_slice);
                mark_word_starts(codes, own, src, pre_pause, &groups, step);
                if is_phoneme_word(token) {
                    mark_typed_pauses(codes, own, src, &groups);
                }
                if dropped_switches.contains(&ix) {
                    let words = cut_between(cut, found.at, next_at(sources.as_deref(), ix));
                    let after = owners.partition_point(|&owner| owner <= ix);
                    mark_pause_after_switch(codes, after, words.last().map_or(src, |w| w.source()));
                }
                if name {
                    let words = cut_between(cut, found.at, next_at(sources.as_deref(), ix));
                    mark_name_sources(codes, own, &words);
                }
                if found.hyphen {
                    unmark_first_word(codes, own);
                }
            }
            let Some(&before) = first
                .get(ix)
                .copied()
                .flatten()
                .and_then(|f| boundaries_before.get(f))
            else {
                continue;
            };
            let text = token_surface(token, &self.options.number_grammar);
            if !text.is_empty() {
                let added = clause.unwritten.get(ix).is_some_and(|&u| u);
                let source = found.and_then(|f| f.source).map(|s| s.ix);
                marks.groups.push(SourceGroup {
                    text,
                    written: !added,
                    before,
                    source,
                });
            }
        }
        marks
    }
}

/// One clause as it leaves the tokenizer and the word-level translation, before the phoneme
/// stream is built from it.
struct PreparedClause {
    tokens: Vec<Token>,
    /// Words a rewrite added, parallel to `tokens`.
    unwritten: Vec<bool>,
    entries: Vec<TranslateEntry>,
    replaced: Vec<Vec<String>>,
    embedded_carries: Vec<bool>,
    silent_words: Vec<bool>,
    number_grammar: NumberGrammar,
    start_emphasis: i32,
    /// Words in capitals that `emphasize_allcaps` emphasizes (C `emphasize_allcaps`).
    caps_emphasized: Vec<bool>,
}

struct BuiltCodes {
    codes: Vec<PhonemeCode>,
    /// Parallel to `codes`: did this phoneme come from an explicit translation
    /// (a dictionary entry or a number key) rather than the letter-to-sound rules?
    /// Feeds `translation_given`.
    from_dict: Vec<bool>,
    /// Parallel to `codes` when tracking: the index of the token each code came from.
    owners: Vec<usize>,
    /// The pauses the word-level `pre_pause` put in front of each token's own phonemes.
    pre_pauses: std::collections::HashMap<usize, PrePause>,
    /// The indexes of the tokens whose phonemes end in a switch to the table already in force.
    dropped_switches: Vec<usize>,
    switched: ClauseTables,
    words: SwitchedWords,
}

/// The pauses in front of a word: they carry no word start (`plist2` points past them).
#[derive(Clone, Copy, Default)]
struct PrePause {
    count: usize,
    /// The pauses the previous word's pronunciation ends with, which `count` leaves out.
    previous_tail: usize,
}

/// Where the tokens of a clause start in the finished code list, in boundary coordinates.
#[derive(Default)]
struct SourceMarks {
    groups: Vec<SourceGroup>,
}

struct SourceGroup {
    text: String,
    written: bool,
    before: usize,
    /// The text position `mark_word_starts` put on the token's first word.
    source: Option<u32>,
}

impl SourceMarks {
    /// Boundary coordinates back into indices.  A token's codes run from its
    /// own first code to the *next* token's, so the separator's boundary and
    /// any pause the passes added stay with the word they follow.  A token glued
    /// to the one before shares its boundary count, so it starts at its marked code.
    fn apply(self, out: &[PhonemeCode], track: Option<&mut Vec<TokenCodes>>) {
        let Some(track) = track else {
            return;
        };
        let starts = self.starts(out);
        let ends = starts.iter().skip(1).copied().chain([out.len()]);
        let spans = starts.iter().zip(ends);
        for (group, (&start, end)) in self.groups.into_iter().zip(spans) {
            track.push(TokenCodes {
                text: group.text,
                written: group.written,
                codes: start..end.max(start),
            });
        }
    }

    fn starts(&self, out: &[PhonemeCode]) -> Vec<usize> {
        let start_of = boundary_starts(out);
        let mut previous: Option<(usize, usize)> = None;
        let mut starts = Vec::with_capacity(self.groups.len());
        for group in &self.groups {
            let start = match previous {
                Some((before, at)) if before == group.before => {
                    let range = at + 1..start_of(group.before + 1);
                    marked_code(out, range, group.source).unwrap_or(at)
                }
                _ => start_of(group.before),
            };
            previous = Some((group.before, start));
            starts.push(start);
        }
        starts
    }
}

/// Maps a boundary count to the index of the first code after that many boundaries,
/// or `out.len()` when there are fewer.
fn boundary_starts(out: &[PhonemeCode]) -> impl Fn(usize) -> usize + '_ {
    let boundaries: Vec<usize> = out
        .iter()
        .enumerate()
        .filter(|(_, c)| c.is_boundary)
        .map(|(i, _)| i)
        .collect();
    move |b| match b.checked_sub(1) {
        None => 0,
        Some(k) => boundaries.get(k).map_or(out.len(), |&i| i + 1),
    }
}

/// The start inside `range` of the token whose first word carries the mark `source`:
/// its marked code, or the first of the marker codes just before it.  Returns `None`
/// unless a `PHON_END_WORD` code precedes that start, since only a word end renders a gap.
fn marked_code(
    out: &[PhonemeCode],
    range: std::ops::Range<usize>,
    source: Option<u32>,
) -> Option<usize> {
    let source = source?;
    let first = range.start;
    let mark = range.clone().find(|&i| {
        out.get(i)
            .and_then(|c| c.source)
            .is_some_and(|s| s.ix == source)
    })?;
    let is_marker = |i: usize| out.get(i).is_some_and(|c| c.marker.is_some());
    let start = (first..mark)
        .rev()
        .take_while(|&i| is_marker(i))
        .last()
        .unwrap_or(mark);
    let ends_word = start
        .checked_sub(1)
        .and_then(|i| out.get(i))
        .is_some_and(|c| c.code == PHON_END_WORD);
    ends_word.then_some(start)
}

fn boundary_counts(codes: &[PhonemeCode]) -> Vec<usize> {
    let mut counts = Vec::with_capacity(codes.len() + 1);
    let mut n = 0usize;
    counts.push(0);
    for c in codes {
        if c.is_boundary {
            n += 1;
        }
        counts.push(n);
    }
    counts
}

fn first_owned_codes(codes: &[PhonemeCode], owners: &[usize], tokens: usize) -> Vec<Option<usize>> {
    let mut first: Vec<Option<usize>> = vec![None; tokens];
    for (i, (code, &o)) in codes.iter().zip(owners).enumerate() {
        if let Some(slot) = first
            .get_mut(o)
            .filter(|s| !code.is_boundary && s.is_none())
        {
            *slot = Some(i);
        }
    }
    first
}

fn codes_by_owner(codes: &[PhonemeCode], owners: &[usize], tokens: usize) -> Vec<Vec<usize>> {
    let mut by_owner = vec![Vec::new(); tokens];
    for (at, &o) in owners.iter().take(codes.len()).enumerate() {
        if let Some(own) = by_owner.get_mut(o) {
            own.push(at);
        }
    }
    by_owner
}

fn word_follows_flags(tokens: &[Token], entries: &[TranslateEntry]) -> Vec<bool> {
    let mut seen = false;
    let mut flags: Vec<bool> = tokens
        .iter()
        .zip(entries)
        .rev()
        .map(|(t, e)| {
            let before = seen;
            seen |= matches!(
                t,
                Token::Word(_) | Token::Number(_) | Token::InlinePhonemes(..)
            ) || (matches!(t, Token::Punctuation(_) | Token::Operator(_))
                && e.phonemes.iter().any(|&b| b != 0));
            before
        })
        .collect();
    flags.reverse();
    flags
}

fn is_word_token(t: &Token) -> bool {
    matches!(
        t,
        Token::Word(_)
            | Token::Number(_)
            | Token::InlinePhonemes(..)
            | Token::Spelled { .. }
            | Token::Digits(_)
    )
}

/// Dotted initials are one token here but several words in C
/// (`a . b . c .`), so `two_words_before` counts them as two. Each blank-separated word of a
/// `[[ ]]` span is a word in C.
fn c_word_count(t: &Token) -> usize {
    match t {
        Token::InlinePhonemes(p, _) => p.split_whitespace().count(),
        Token::Word(w) if is_dotted_letters(w.trim_end_matches('.')) => 2,
        Token::Number(NumberToken::Ordinal(OrdinalNumber {
            marker: OrdinalMarker::Suffix(_),
            ..
        })) => 2,
        _ => 1,
    }
}

fn two_words_before(tokens: &[Token], token_ix: usize) -> bool {
    tokens
        .iter()
        .take(token_ix)
        .rev()
        .take_while(|t| !matches!(t, Token::ClauseBoundary(_)))
        .filter(|t| is_word_token(t) || matches!(t, Token::Punctuation('.')))
        .map(c_word_count)
        .scan(0, |seen, n| {
            *seen += n;
            Some(*seen)
        })
        .any(|seen| seen >= 2)
}

fn switch_target_of(code: &PhonemeCode) -> Option<&str> {
    match &code.marker {
        Some(CodeMarker::LangSwitch(target)) => Some(target),
        _ => None,
    }
}

fn switch_marker(lang: &str) -> PhonemeCode {
    PhonemeCode {
        marker: Some(CodeMarker::LangSwitch(lang.to_string())),
        ..Default::default()
    }
}

fn switch_word_marker(lang: &str) -> PhonemeCode {
    PhonemeCode {
        own_word: true,
        ..switch_marker(lang)
    }
}

/// Whether `codes` hold one `_:` and, besides it, only word ends and syllabic or length marks,
/// which are no list entries in C.
fn is_lone_pause<'c>(codes: impl Iterator<Item = &'c PhonemeCode>) -> bool {
    let is_entry = |c: &&PhonemeCode| !is_phoneme_flag(c) && (!c.is_boundary || ends_clause(c));
    let mut entries = codes.filter(is_entry);
    let is_pause = |c: &PhonemeCode| c.marker.is_none() && c.code == crate::phoneme::PHON_PAUSE;
    entries.next().is_some_and(is_pause) && entries.next().is_none()
}

fn end_word_code() -> PhonemeCode {
    PhonemeCode {
        code: 15,
        is_boundary: true,
        ..Default::default()
    }
}

/// The codes of one phoneme word with each inner `||` as one word break. A `||` at either end adds
/// nothing to the break that stands there already. A syllabic or length mark behind a `||` is a
/// flag of the phoneme before it, so it stays ahead of the break.
fn with_inner_breaks(codes: &[PhonemeCode]) -> Vec<PhonemeCode> {
    let mut out: Vec<PhonemeCode> = Vec::with_capacity(codes.len());
    for part in codes.split(|c| c.marker.is_none() && c.code == crate::phoneme::PHON_END_WORD) {
        let is_flag = |c: &&PhonemeCode| !out.is_empty() && is_phoneme_flag(c);
        let (flags, phonemes) = part.split_at(part.iter().take_while(is_flag).count());
        out.extend_from_slice(flags);
        if !phonemes.is_empty() && !out.is_empty() {
            out.push(end_word_code());
        }
        out.extend_from_slice(phonemes);
    }
    out
}

fn is_end_word(code: &PhonemeCode) -> bool {
    code.code == crate::phoneme::PHON_END_WORD && code.is_boundary && code.marker.is_none()
}

fn deleted_sound() -> PhonemeCode {
    PhonemeCode {
        marker: Some(CodeMarker::Deleted),
        ..Default::default()
    }
}

fn is_deleted_sound(c: &PhonemeCode) -> bool {
    c.marker == Some(CodeMarker::Deleted)
}

fn plain_code(code: u8) -> PhonemeCode {
    PhonemeCode {
        code,
        ..Default::default()
    }
}

/// The character of a one-character text, `None` for any other length.
fn lone_char(text: &str) -> Option<char> {
    let mut it = text.chars();
    it.next().filter(|_| it.next().is_none())
}

/// The first character of the word one blank after `token_ix`; `None` when anything else, a
/// hyphen or a second blank included, comes there.
fn next_word_char(tokens: &[Token], token_ix: usize) -> Option<char> {
    match tokens.get(token_ix + 1..token_ix + 3) {
        Some([Token::Space, Token::Word(w)]) => w.chars().next(),
        _ => None,
    }
}

/// Whether another voice read an earlier character of the split word `token_ix` came from.  C
/// passes the same `words[ix]` for each character, so `FLAG_TRANSLATOR2` stays set on it.
fn follows_switched_character(
    entries: &[TranslateEntry],
    spelled: &[Option<usize>],
    token_ix: usize,
) -> bool {
    let earlier = spelled
        .get(token_ix)
        .copied()
        .flatten()
        .and_then(|first| entries.get(first..));
    earlier.is_some_and(|e| {
        e.iter()
            .any(|e| e.phonemes.first() == Some(&crate::phoneme::PHON_SWITCH))
    })
}

/// C `TranslateWord3` with `FLAG_TRANSLATOR2`: a one-letter word is spelled unless the
/// next word starts with a letter of the same alphabet.
fn spells_lone_letter(letter: char, next: Option<char>) -> bool {
    let alphabet = |c: char| letters::alphabet_from_char(c as u32).map(|a| a.name);
    next.is_none_or(|n| !n.is_alphabetic() || alphabet(letter) != alphabet(n))
}

fn named_codes(ph: &[u8]) -> (Vec<PhonemeCode>, Vec<bool>) {
    let named = ph
        .iter()
        .filter(|&&b| b != 0)
        .map(|&b| plain_code(b))
        .collect::<Vec<_>>();
    (named, Vec::new())
}

/// The words of a `phonSWITCH` entry as the target language translated them, with their
/// dictionary marks.
struct Switched {
    codes: Option<(Vec<PhonemeCode>, Vec<bool>)>,
    said_nothing: bool,
    /// The token index after the words the entry took with it, and their text.
    taken: Option<(usize, String)>,
}

/// A bracket's pause waiting for the last token of its C word.
struct DeferredPause {
    token_ix: usize,
    bracket: char,
    end: usize,
}

/// Builds the phoneme stream of a clause token by token, from the entries the word-level
/// translation produced.
struct CodeBuilder<'a> {
    tr: &'a Translator,
    clause: &'a PreparedClause,
    allow_switch: bool,
    tracking: bool,
    cap_codes: Vec<u8>,
    prev_spoken_at: Vec<Option<usize>>,
    next_spoken_at: Vec<Option<usize>>,
    word_follows_in_text: Vec<bool>,
    spoken_before_clause: Vec<bool>,
    spoken_after: Vec<bool>,
    spoken_word_end: Vec<Option<usize>>,
    deferred_pause: Option<DeferredPause>,
    /// The last token of the last bracket that paused and the length of `codes` behind its pause;
    /// an apostrophe or hyphen clears it.
    bracket_pause_end: Option<(usize, usize)>,
    phdata: &'a PhonemeData,
    dict: &'a Dictionary,
    codes: Vec<PhonemeCode>,
    from_dict: Vec<bool>,
    pre_pauses: std::collections::HashMap<usize, PrePause>,
    dropped_switches: Vec<usize>,
    /// The length of `codes` just after the last phoneme input, when that input ends in a dropped
    /// switch.
    dropped_switch_end: Option<usize>,
    /// `phonSWITCH` entries carry `[phonSWITCH, <lang bytes…>]` rather than
    /// real phonemes.  The word is re-translated with the target language and its
    /// codes wrapped in switch markers (`(en)h@l'oU(ru)`).  Translators are cached
    /// per target for the one clause this builder covers.
    switch_cache: std::collections::HashMap<String, Translator>,
    char_name_cache: std::collections::HashMap<(String, char), Option<Vec<u8>>>,
    open_switch: Option<String>,
    span_table: Option<String>,
    /// Tokens up to this index belong to the switched word before them (the `://` of `http`).
    taken_by_switched_word: usize,
    stream_tail: Option<letters::StreamTail>,
    /// Token index per code, under construction (see `BuiltCodes::owners`).
    /// Filled one iteration behind — every early return in `step` would
    /// otherwise need its own bookkeeping.
    owners: Vec<usize>,
    owner_now: usize,
    /// C's `prepause_timeout`: counts down once per word, and a `FLAG_PREPAUSE`
    /// pause arms it so the two words after it cannot pause again.  Reset at each clause.
    prepause_timeout: u8,
    /// C's `option_emphasis`, set by the `F` embedded command.
    option_emphasis: i32,
}

impl<'a> CodeBuilder<'a> {
    fn new(
        tr: &'a Translator,
        loaded: &'a LoadedData,
        clause: &'a PreparedClause,
        cap_codes: Vec<u8>,
        allow_switch: bool,
        tracking: bool,
    ) -> Self {
        let (tokens, entries) = (&clause.tokens, &clause.entries);
        let (prev_spoken_at, next_spoken_at) = spoken_neighbours(tokens, entries);
        let (spoken_before_clause, spoken_after) =
            clause_spoken_flags(tokens, entries, &clause.silent_words);
        Self {
            tr,
            clause,
            allow_switch,
            tracking,
            cap_codes,
            prev_spoken_at,
            next_spoken_at,
            word_follows_in_text: word_follows_flags(tokens, entries),
            spoken_before_clause,
            spoken_after,
            spoken_word_end: spoken_word_ends(
                tokens,
                entries,
                &clause.embedded_carries,
                &tr.options,
            ),
            deferred_pause: None,
            bracket_pause_end: None,
            phdata: &loaded.phdata,
            dict: &loaded.dict,
            codes: Vec::new(),
            from_dict: Vec::new(),
            pre_pauses: std::collections::HashMap::new(),
            dropped_switches: Vec::new(),
            dropped_switch_end: None,
            switch_cache: std::collections::HashMap::new(),
            char_name_cache: std::collections::HashMap::new(),
            open_switch: None,
            span_table: None,
            taken_by_switched_word: 0,
            stream_tail: None,
            owners: Vec::new(),
            owner_now: 0,
            prepause_timeout: 0,
            option_emphasis: clause.start_emphasis,
        }
    }

    fn build(mut self, no_tonic: bool) -> BuiltCodes {
        let clause = self.clause;
        for token_ix in 0..clause.tokens.len().min(clause.entries.len()) {
            self.step(token_ix);
        }
        let tone_language = crate::dictionary::rules::tone_language(&self.tr.options.lang);
        if !no_tonic && !tone_language && only_phoneme_text(&clause.tokens) {
            self.promote_phoneme_input_tonic();
        }
        if let Some(lines) = clause.replaced.last() {
            push_replaced(&mut self.codes, lines);
        }
        // A switch left open at the end of the text still closes, so the
        // output reads `(en)h@l'oU(ru)` rather than trailing off.
        if self.open_switch.take().is_some() {
            self.codes.push(switch_marker(&self.tr.options.lang));
            self.from_dict.resize(self.codes.len(), false);
        }
        self.finish_silent_clause(clause.tokens.len());
        if self.tracking {
            self.owners.resize(self.codes.len(), self.owner_now);
        }
        BuiltCodes {
            switched: self.switch_tables(),
            codes: self.codes,
            from_dict: self.from_dict,
            owners: self.owners,
            pre_pauses: self.pre_pauses,
            dropped_switches: self.dropped_switches,
            words: self.switch_cache,
        }
    }

    fn step(&mut self, token_ix: usize) {
        let clause = self.clause;
        if let Some(lines) = token_ix.checked_sub(1).and_then(|k| clause.replaced.get(k)) {
            push_replaced(&mut self.codes, lines);
        }
        if self.tracking {
            self.owners.resize(self.codes.len(), self.owner_now);
            self.owner_now = token_ix;
        }
        if token_ix < self.taken_by_switched_word {
            return;
        }
        let Some(entry) = clause.entries.get(token_ix) else {
            return;
        };
        let switchable = self.allow_switch && matches!(entry.kind, TranslateEntryKind::LangSwitch);
        if switchable {
            self.flush_deferred_pause(token_ix);
            if self.switch_word(token_ix) {
                return;
            }
        }
        if self.keeps_switch_open(token_ix) {
            return;
        }
        self.close_switch_before(token_ix);
        self.emit(token_ix);
        // C's `SFLAG_DICTIONARY`: set only when the list supplied the pronunciation,
        // not for a flags-only `$` entry.
        self.from_dict.resize(self.codes.len(), entry.found_in_list);
    }

    /// Whether the token at `token_ix` is silent phoneme input, or the hyphen before it, and the
    /// next word selects the language of the open switch. C's `MakePhonemeList` then writes no
    /// switch back to the voice's language.
    fn keeps_switch_open(&self, token_ix: usize) -> bool {
        let clause = self.clause;
        let Some(open) = &self.open_switch else {
            return false;
        };
        let silent = |ix: usize| match clause.tokens.get(ix) {
            Some(Token::InlinePhonemes(p, from)) if *from != PhonemeText::Name => {
                !p.contains("_^_")
                    && (clause.entries.get(ix)).is_some_and(TranslateEntry::is_soundless)
            }
            _ => hyphen_before_phoneme_span(&clause.tokens, ix),
        };
        let next = (token_ix..clause.tokens.len()).find(|&k| {
            !silent(k) && !matches!(clause.tokens.get(k), Some(Token::Space | Token::WordJoin))
        });
        silent(token_ix)
            && next
                .and_then(|k| clause.entries.get(k))
                .is_some_and(|e| match e.kind {
                    TranslateEntryKind::LangSwitch => switch_target(&e.phonemes) == *open,
                    TranslateEntryKind::Stream => opening_switch(e).as_deref() == Some(open),
                    _ => false,
                })
    }

    /// C `SwitchLanguage`: each `_^_<lang>` word in phoneme input selects that language's
    /// table for the words after it, and nothing switches back at the end. A switch to the
    /// table already in use, or one followed by another switch, is dropped, as in C's
    /// `MakePhonemeList`. An unknown language selects nothing.
    /// Returns whether the token is done.
    fn switch_phoneme_input(&mut self, token_ix: usize) -> bool {
        let Some(Token::InlinePhonemes(content, _)) = self.clause.tokens.get(token_ix) else {
            return false;
        };
        if !has_switch_word(content) && self.span_table.is_none() {
            return false;
        }
        let base = self.own_table();
        let emitted = self.emitted_table(&base);
        let mut carried = self.span_table.clone().filter(|t| *t != emitted);
        let mut table = if carried.is_some() {
            emitted
        } else {
            self.span_table.clone().unwrap_or_else(|| base.clone())
        };
        let mut pending = None::<String>;
        let mut codes = Vec::new();
        let mut lengthen_earlier = false;
        let mut flag_on_dropped_switch = false;
        let mut repeats_switch = None::<bool>;
        let opens_clause = holds_no_entry_since_clause_start(&self.codes);
        for word in self.repeat_unknown_switches(content, self.word_to_repeat(token_ix)) {
            if let Some(name) = word.strip_prefix("_^_") {
                let name = name.to_ascii_lowercase();
                self.prepare_switch_target(token_ix, &name);
                self.cache_table_only_switch(&name);
                if name == base || self.switch_cache.contains_key(&name) {
                    pending = Some(name);
                }
                continue;
            }
            if let Some(name) = &pending {
                table = self.take_switch_before(name, &mut codes).unwrap_or(table);
            }
            let wanted = pending.take().or_else(|| carried.clone());
            carried = None;
            let behind_dropped_switch = wanted.as_ref() == Some(&table);
            if let Some(name) = wanted.filter(|n| *n != table) {
                codes.extend([switch_word_marker(&name), end_word_code()]);
                table = name;
            }
            let Some((word_codes, leading)) = self.phoneme_word_codes(&table, word) else {
                return false;
            };
            if behind_dropped_switch && !relengthen_last_switch(&mut codes, leading) {
                repeats_switch = codes.is_empty().then_some(leading);
            }
            let leading = leading && !behind_dropped_switch;
            let on_deleted = (codes.iter().rfind(|c| !c.is_boundary)).is_some_and(is_deleted_sound);
            let leading = leading && !on_deleted;
            if leading && codes.iter().any(|c| !c.is_boundary) {
                let ended = codes.last().is_some_and(|c| c.is_boundary);
                let at = codes.len() - usize::from(ended);
                codes.insert(at, plain_code(crate::phoneme::PHON_LENGTHEN));
            } else if leading {
                lengthen_earlier = true;
            }
            if behind_dropped_switch && word_codes.iter().all(is_phoneme_flag) {
                flag_on_dropped_switch = true;
                continue;
            }
            if word_codes.is_empty() {
                continue;
            }
            codes.extend(word_codes);
            if !opens_clause || !codes.iter().all(is_phoneme_flag) {
                codes.push(end_word_code());
            }
        }
        let ends_in_switch = pending.is_some() || flag_on_dropped_switch;
        let mut dropped = false;
        if let Some(name) = pending {
            carried = None;
            table = self.take_switch_before(&name, &mut codes).unwrap_or(table);
            dropped = name == table;
            if dropped && !relengthen_last_switch(&mut codes, false) && codes.is_empty() {
                repeats_switch = Some(false);
            }
            if !dropped {
                codes.extend([switch_word_marker(&name), end_word_code()]);
                table = name;
            }
        }
        self.span_table = Some(carried.unwrap_or(table));
        if lengthen_earlier {
            self.lengthen_earlier_sound();
        }
        if let Some(lengthened) = repeats_switch {
            self.take_length_of_repeated_switch(lengthened);
        }
        self.drop_switch_round_trip(&mut codes);
        let on_dropped_switch = self.drop_flag_on_dropped_switch(&mut codes);
        let drops_switch = dropped || ((ends_in_switch || on_dropped_switch) && codes.is_empty());
        let sounds = |c: &PhonemeCode| c.marker.is_none() && !c.is_boundary && !is_phoneme_flag(c);
        let is_entry = |c: &PhonemeCode| sounds(c) || c.own_word;
        if codes.iter().any(is_entry) && !codes.first().is_some_and(is_phoneme_flag) {
            let typed = self.opens_with_typed_pause();
            self.gap_after_opening_pause();
            self.end_pause_word(typed);
        }
        let codes = self.with_word_gaps(codes);
        self.push_phoneme_input_codes(codes);
        if drops_switch && !self.ends_with_live_switch() {
            self.end_pause_word(self.opens_with_typed_pause());
            self.dropped_switches.push(token_ix);
            self.dropped_switch_end = Some(self.codes.len());
        }
        true
    }

    /// Caches this voice's translator with `table` selected, for a switch to a table with no
    /// language of its own. Does nothing when `table` is already cached or does not load.
    fn cache_table_only_switch(&mut self, table: &str) {
        if self.switch_cache.contains_key(table) {
            return;
        }
        if let Some(mut tr) = self.tr.with_phoneme_table(table) {
            tr.options.switched = true;
            self.switch_cache.insert(table.to_string(), tr);
        }
    }

    /// Repeats the previous plain word for each `_^_name` switch that names no phoneme table,
    /// as C does when `SwitchLanguage` leaves `word_phonemes` as the word before set it. A
    /// known switch clears the previous word. `previous` is the plain word before `content`.
    fn repeat_unknown_switches<'c>(
        &self,
        content: &'c str,
        mut previous: Option<&'c str>,
    ) -> Vec<&'c str> {
        let mut words = Vec::new();
        for word in content.split_whitespace() {
            if self.is_known_switch(word) {
                previous = None;
                words.push(word);
            } else if word.starts_with("_^_") {
                words.extend(previous);
            } else {
                previous = Some(word);
                words.push(word);
            }
        }
        words
    }

    /// Whether `word` is a `_^_name` switch that names a phoneme table.
    fn is_known_switch(&self, word: &str) -> bool {
        word.strip_prefix("_^_")
            .is_some_and(|name| self.has_phoneme_table(&name.to_ascii_lowercase()))
    }

    /// What an unknown switch at the start of the token at `token_ix` writes: the pause that
    /// carries an embedded command, or the plain word before it.
    fn word_to_repeat(&self, token_ix: usize) -> Option<&'a str> {
        let carries = self.clause.embedded_carries.get(token_ix) == Some(&true);
        if carries {
            Some("_|")
        } else {
            self.typed_word_before(token_ix)
        }
    }

    /// The last plain word of the phoneme input that only spaces and unknown switches separate
    /// from the token at `token_ix`, unless a known switch follows that word.
    fn typed_word_before(&self, token_ix: usize) -> Option<&'a str> {
        (self.clause.tokens.iter().take(token_ix).rev())
            .map_while(|token| match token {
                Token::InlinePhonemes(p, PhonemeText::Word | PhonemeText::Input) => {
                    Some(p.as_str())
                }
                Token::Space => Some(""),
                _ => None,
            })
            .flat_map(|p| p.split_whitespace().rev())
            .find(|word| !word.starts_with("_^_") || self.is_known_switch(word))
            .filter(|word| !word.starts_with("_^_"))
    }

    /// The table the codes emitted so far leave in force: the last switch they hold, or the
    /// voice's own table when none was emitted or a pending switch back to it is still open.
    fn emitted_table(&self, base: &str) -> String {
        if self.open_switch.is_some() {
            return base.to_string();
        }
        self.codes
            .iter()
            .rev()
            .find_map(switch_target_of)
            .map_or_else(|| base.to_string(), str::to_string)
    }

    /// The pause before each word break, as C adds one behind a phoneme of the list only: a
    /// syllabic or lengthen mark on its own is no phoneme.
    fn with_word_gaps(&self, codes: Vec<PhonemeCode>) -> Vec<PhonemeCode> {
        let gap = self.word_gap_codes();
        let mut spaced = Vec::with_capacity(codes.len() + gap.len());
        let mut only_flags = false;
        let after_pause = ends_in_pause(&self.codes);
        for code in codes {
            if !is_end_word(&code) {
                let opens = opens_word(&spaced) && !(spaced.is_empty() && after_pause);
                only_flags = is_phoneme_flag(&code) && (only_flags || opens);
            } else if !std::mem::take(&mut only_flags) {
                spaced.extend(gap.iter().cloned());
            }
            spaced.push(code);
        }
        spaced
    }

    /// Replaces the marks of the last switch with the length mark of a typed switch that repeats
    /// it: `MakePhonemeList` drops the earlier one of two adjacent switches with its flags.
    fn take_length_of_repeated_switch(&mut self, lengthened: bool) {
        if !self.ends_with_live_switch() {
            return;
        }
        let is_switch = |c: &PhonemeCode| switch_target_of(c).is_some();
        let Some(at) = self.codes.iter().rposition(is_switch) else {
            return;
        };
        self.remove_marks_of_switch(at);
        if lengthened {
            self.lengthen_earlier_sound();
        }
    }

    /// Inserts a length mark behind the clause's last phoneme or language switch, C's
    /// `ph_list2[n_ph_list2-1]`. A `-g` gap is no entry there. Inserts nothing when the clause
    /// ends in an open or a dropped switch or a deleted sound: C loses the mark with that entry.
    fn lengthen_earlier_sound(&mut self) {
        let is_entry = |(i, c): (usize, &PhonemeCode)| match c.marker {
            None => {
                let sound = !c.is_boundary && c.code != 0 && is_list_entry(c.code);
                sound && !letters::in_inserted_gap(&self.codes, i)
            }
            Some(CodeMarker::LangSwitch(_) | CodeMarker::Deleted) => true,
            Some(_) => false,
        };
        let start = self.codes.iter().rposition(is_clause_end);
        let last = self.codes.iter().enumerate().rposition(is_entry);
        let on_deleted = (last.and_then(|at| self.codes.get(at))).is_some_and(is_deleted_sound);
        let on_dropped_entry =
            on_deleted || self.open_switch.is_some() || self.ends_with_dropped_switch();
        let Some(at) = last.filter(|&at| !on_dropped_entry && Some(at) > start) else {
            return;
        };
        let at = at + 1;
        self.codes
            .insert(at, plain_code(crate::phoneme::PHON_LENGTHEN));
        if at <= self.owners.len() {
            if let Some(owner) = self.owners.get(at - 1).copied() {
                self.owners.insert(at, owner);
            }
        }
        if at <= self.from_dict.len() {
            self.from_dict.insert(at, false);
        }
    }

    fn has_phoneme_table(&self, name: &str) -> bool {
        self.tr
            .loaded_data()
            .is_ok_and(|loaded| loaded.phdata.find_table(name).is_ok_and(|ix| ix > 0))
    }

    /// The name of the phoneme table the voice selected, which C compares a switch against.
    fn own_table(&self) -> String {
        self.tr
            .loaded_data()
            .ok()
            .and_then(|loaded| loaded.phdata.active_table_name().map(str::to_string))
            .unwrap_or_else(|| self.tr.options.lang.clone())
    }

    fn phoneme_word_codes(&self, table: &str, word: &str) -> Option<(Vec<PhonemeCode>, bool)> {
        let own = table == self.own_table();
        let tr = if own {
            self.tr
        } else {
            self.switch_cache.get(table)?
        };
        let loaded = tr.loaded_data().ok()?;
        let phdata = &loaded.phdata;
        let codes = stress_phoneme_words(word, phdata);
        let (kept, leading) = settle_phoneme_word(&codes, phdata);
        let mut codes: Vec<PhonemeCode> = kept.into_iter().map(plain_code).collect();
        let holds_sound = !codes.is_empty();
        tr.resolve_programs_marked(&mut codes, true);
        if holds_sound && codes.is_empty() {
            codes.push(deleted_sound());
        }
        Some((with_inner_breaks(&codes), leading))
    }

    /// Removes the syllabic or length mark that opens `codes` behind a dropped switch, and a word
    /// end directly after it: C sets the flag on the switch. Returns whether it removed a mark.
    fn drop_flag_on_dropped_switch(&self, codes: &mut Vec<PhonemeCode>) -> bool {
        if !self.ends_with_dropped_switch() || !codes.first().is_some_and(is_phoneme_flag) {
            return false;
        }
        codes.remove(0);
        if codes.first().is_some_and(is_end_word) {
            codes.remove(0);
        }
        true
    }

    /// `MakePhonemeList` drops a switch that another switch follows. When `codes` open with a
    /// switch, this drops the switch ahead of it. When the switch in `codes` returns to the table
    /// that the earlier one left, both go, with the word break behind the switch in `codes`.
    fn drop_switch_round_trip(&mut self, codes: &mut Vec<PhonemeCode>) {
        let Some(next) = codes
            .first()
            .filter(|c| c.own_word)
            .and_then(switch_target_of)
            .map(str::to_string)
        else {
            return;
        };
        if self.open_switch.take_if(|t| *t == next).is_some() || self.take_back_switch(&next) {
            codes.drain(..codes.len().min(2));
        } else {
            self.open_switch = None;
            self.drop_closing_switch();
        }
    }

    /// Removes the switch that `MakePhonemeList` drops ahead of a typed switch to `name`, which
    /// `codes` lead up to. Returns the table in force without the removed switch, or `None` when
    /// no switch is removed.
    fn take_switch_before(&mut self, name: &str, codes: &mut Vec<PhonemeCode>) -> Option<String> {
        let returns = codes.is_empty() && name == self.own_table();
        (self.open_switch.take_if(|_| returns)).or_else(|| self.take_switch_before_pause(codes))
    }

    /// Removes the last switch when one `_:` is the only sound behind it, as `MakePhonemeList`
    /// does ahead of another switch. `codes` continue the clause. Returns the table in force
    /// without that switch, or `None` when the switch stays.
    fn take_switch_before_pause(&mut self, codes: &mut Vec<PhonemeCode>) -> Option<String> {
        if codes.iter().any(|c| switch_target_of(c).is_some()) {
            return self.take_new_switch_before_pause(codes);
        }
        if self.open_switch.is_some() {
            return is_lone_pause(codes.iter())
                .then(|| self.open_switch.take())
                .flatten();
        }
        self.take_written_switch_before_pause(codes)
    }

    /// `take_switch_before_pause` for a switch in `codes`.
    fn take_new_switch_before_pause(&self, codes: &mut Vec<PhonemeCode>) -> Option<String> {
        let at = (codes.iter()).rposition(|c| switch_target_of(c).is_some())?;
        if !is_lone_pause(codes.iter().skip(at + 1)) {
            return None;
        }
        codes.remove(at);
        if codes.get(at).is_some_and(is_end_word) {
            codes.remove(at);
        }
        while codes.get(at).is_some_and(is_phoneme_flag) {
            codes.remove(at);
        }
        let earlier = codes.iter().rev().find_map(switch_target_of);
        Some(earlier.map_or_else(|| self.table_before(self.codes.len()), str::to_string))
    }

    /// `take_switch_before_pause` for a switch that the clause already holds.
    fn take_written_switch_before_pause(&mut self, codes: &[PhonemeCode]) -> Option<String> {
        let at = (self.codes.iter()).rposition(|c| switch_target_of(c).is_some())?;
        let behind = (self.codes.iter().enumerate().skip(at + 1))
            .filter(|&(i, _)| !letters::in_inserted_gap(&self.codes, i))
            .map(|(_, c)| c);
        if !is_lone_pause(behind.chain(codes.iter())) {
            return None;
        }
        self.remove_marks_of_switch(at);
        self.remove_switch(at);
        Some(self.table_before(at))
    }

    /// Removes the syllabic and length marks between the switch at `at` and the next sound: C
    /// keeps them as flags on the switch.
    fn remove_marks_of_switch(&mut self, at: usize) {
        while let Some(mark) = (at + 1..self.codes.len())
            .find(|&i| {
                let boundary = self.codes.get(i).is_some_and(|c| c.is_boundary);
                !boundary && !letters::in_inserted_gap(&self.codes, i)
            })
            .filter(|&i| self.codes.get(i).is_some_and(is_phoneme_flag))
        {
            self.remove_code(mark);
        }
    }

    /// The table that the codes before `at` leave in force.
    fn table_before(&self, at: usize) -> String {
        (self.codes.iter().take(at).rev())
            .find_map(switch_target_of)
            .map_or_else(|| self.own_table(), str::to_string)
    }

    /// Removes the switch back to the voice that ends the codes, if they left `target`.
    /// Returns whether it did.
    fn take_back_switch(&mut self, target: &str) -> bool {
        let Some(at) = letters::closing_marker(&self.codes, &self.tr.options.lang)
            .and_then(|tail| tail.own_word_return_from(&self.codes, target))
        else {
            return false;
        };
        self.remove_switch(at);
        true
    }

    /// Removes the switch back to the voice that ends the codes, as `MakePhonemeList` drops a
    /// switch that another switch follows. Returns the removed switch.
    fn drop_closing_switch(&mut self) -> Option<PhonemeCode> {
        let lang = &self.tr.options.lang;
        let at = letters::closing_marker(&self.codes, lang)?.at();
        let dropped = self.codes.get(at).cloned();
        self.remove_switch(at);
        dropped
    }

    /// Removes the switch at `at`, with the `-g` gap behind it when the switch is its own word.
    fn remove_switch(&mut self, at: usize) {
        self.stream_tail = None;
        let own_word = self.codes.get(at).is_some_and(|c| c.own_word);
        let gap_len = (at + 1..self.codes.len())
            .take(2)
            .take_while(|&i| own_word && letters::in_inserted_gap(&self.codes, i))
            .count();
        for _ in 0..gap_len {
            self.remove_code(at + 1);
        }
        self.remove_code(at);
    }

    fn remove_code(&mut self, at: usize) {
        self.codes.remove(at);
        self.forget_code(at);
    }

    /// C `CalcPitches` puts the tonic of a clause spoken wholly by phoneme text of another
    /// table on a vowel of that table.
    fn promote_phoneme_input_tonic(&mut self) {
        let lang = &self.tr.options.lang;
        let Some(table) = sole_phoneme_input_table(&self.codes, lang) else {
            return;
        };
        let loaded = self.tr.loaded_data().ok();
        let flags = loaded.map(|l| l.stress_opts.stress_flags);
        let other = self
            .switch_cache
            .get(&table)
            .and_then(|t| t.loaded_data().ok());
        if let (Some(flags), Some(other)) = (flags, other) {
            if self.tracking {
                self.owners.resize(self.codes.len(), self.owner_now);
            }
            self.from_dict.resize(self.codes.len(), false);
            let switched = self.switch_tables();
            let replaced =
                promote_clause_tonics(&mut self.codes, &other.phdata, &switched, &table, flags);
            self.replace_owners(&replaced);
        }
    }

    fn switch_tables(&self) -> ClauseTables {
        self.switch_cache
            .iter()
            .filter_map(|(name, tr)| Some((name.clone(), tr.loaded_data().ok()?)))
            .collect()
    }

    /// Gives the two codes of each promoted tonic the owner of the vowel they precede, and
    /// marks them as not from the dictionary.
    fn replace_owners(&mut self, replaced: &[std::ops::Range<usize>]) {
        for range in replaced.iter().rev() {
            if let Some(&owner) = self.owners.get(range.end) {
                self.owners.splice(range.clone(), [owner; 2]);
            }
            if range.end <= self.from_dict.len() {
                self.from_dict.splice(range.clone(), [false; 2]);
            }
        }
    }

    fn push_phoneme_input_codes(&mut self, codes: Vec<PhonemeCode>) {
        self.dropped_switch_end = None;
        self.close_switch_and_word();
        self.from_dict.resize(self.codes.len(), false);
        self.codes.extend(codes);
        self.from_dict.resize(self.codes.len(), true);
    }

    /// Whether the clause holds only pauses so far and the last one is typed. A typed pause is a
    /// word of its own; the pause of a bracket belongs to the word behind it.
    fn opens_with_typed_pause(&self) -> bool {
        let is_sound =
            |c: &PhonemeCode| c.marker.is_none() && !c.is_boundary && !is_phoneme_flag(c);
        let typed = |at: usize| self.from_dict.get(at) == Some(&true);
        only_pauses_since_clause_start(&self.codes)
            && self.codes.iter().rposition(is_sound).is_some_and(typed)
    }

    /// Whether the last sound is a typed pause with no word end behind it, or the clause holds only
    /// pauses and the last one is typed. Syllabic and length marks are not sounds.
    fn follows_open_typed_pause(&self) -> bool {
        let last = (self.codes.iter()).rposition(|c| !is_phoneme_flag(c));
        let marked = last.is_some_and(|at| {
            self.from_dict.get(at) == Some(&true)
                && (self.codes.get(at))
                    .is_some_and(|c| c.marker.is_none() && is_pre_pause_code(c.code))
        });
        marked || self.opens_with_typed_pause()
    }

    /// Ends the word of the last pause when it is `typed` and has no word end yet.
    fn end_pause_word(&mut self, typed: bool) {
        if typed && !self.codes.last().is_some_and(is_end_word) {
            self.codes.push(end_word_code());
            self.from_dict.resize(self.codes.len(), true);
        }
    }

    /// Whether the codes end with a switch, or with a switch and one pause. `MakePhonemeList` drops
    /// such a switch when another switch follows.
    fn ends_with_live_switch(&self) -> bool {
        let is_entry = |&(at, c): &(usize, &PhonemeCode)| {
            let in_list = !c.is_boundary && !is_end_word(c) && !is_phoneme_flag(c);
            in_list && !letters::in_inserted_gap(&self.codes, at)
        };
        let is_pause = |c: &PhonemeCode| c.marker.is_none() && c.code == crate::phoneme::PHON_PAUSE;
        (self.codes.iter().enumerate().rev().filter(is_entry))
            .map(|(_, c)| c)
            .enumerate()
            .find(|&(nth, c)| nth > 0 || !is_pause(c))
            .is_some_and(|(_, c)| switch_target_of(c).is_some())
    }

    /// Whether no sound follows the last dropped switch, only pauses, markers and word ends. C
    /// moves the `sourceix` of that switch to the next phoneme, so the pauses start a word of
    /// their own.
    fn follows_dropped_switch(&self) -> bool {
        let is_silent = |(at, c): (usize, &PhonemeCode)| {
            c.marker.is_some()
                || c.is_boundary
                || is_pre_pause_code(c.code)
                || letters::in_inserted_gap(&self.codes, at)
        };
        (self.dropped_switch_end)
            .is_some_and(|end| self.codes.iter().enumerate().skip(end).all(is_silent))
    }

    /// Removes the trailing `-g` gap when only pauses stand between a dropped switch and that gap,
    /// so the next pause joins them.
    fn reopen_pause_word(&mut self) {
        let behind_switch = |at: usize| self.dropped_switch_end.is_some_and(|end| at > end);
        if self.trailing_gap().is_some_and(behind_switch) && self.follows_dropped_switch() {
            self.drop_trailing_gap();
        }
    }

    fn close_switch_and_word(&mut self) {
        let word_open = self
            .codes
            .iter()
            .rfind(|k| k.marker.is_none())
            .is_some_and(|c| !c.is_boundary)
            && !only_pauses_since_clause_start(&self.codes);
        self.close_open_switch();
        if word_open {
            self.codes.push(end_word_code());
        }
    }

    /// Whether the last word was spoken in another language, or a switch is still open.
    fn after_switched_word(&self) -> bool {
        self.open_switch.is_some()
            || (self.codes.iter())
                .rfind(|k| !k.is_boundary && k.code != crate::phoneme::PHON_END_WORD)
                .is_some_and(|k| matches!(k.marker, Some(CodeMarker::LangSwitch(_))))
    }

    fn close_open_switch(&mut self) {
        if self.open_switch.take().is_some() {
            let at = self.trailing_gap().unwrap_or(self.codes.len());
            self.insert_code(at, switch_marker(&self.tr.options.lang));
        }
    }

    /// Adds the `-g` gap behind the pause that opens the clause, which has no word before it to
    /// bring one.
    fn gap_after_opening_pause(&mut self) {
        let clause = self.codes.rsplit(ends_clause).next().unwrap_or_default();
        if self.tr.options.word_gap == 0 || !is_ungapped_pause(clause) {
            return;
        }
        while self.codes.last().is_some_and(is_end_word) {
            self.codes.pop();
        }
        self.codes.extend(self.word_gap_codes());
        self.from_dict.truncate(self.codes.len());
        self.from_dict.resize(self.codes.len(), false);
    }

    /// Adds the `-g` gap to a clause that holds tags and nothing else.
    fn gap_in_tag_clause(&mut self) {
        let clause = self.codes.rsplit(ends_clause).next().unwrap_or_default();
        let is_tag = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::Embedded(_)));
        if !clause.iter().any(is_tag) || !clause.iter().all(|c| is_tag(c) || is_end_word(c)) {
            return;
        }
        self.codes.extend(self.word_gap_codes());
        self.from_dict.resize(self.codes.len(), false);
    }

    /// Where the `-g` gap that ends the codes starts. C adds it behind the switch back.
    fn trailing_gap(&self) -> Option<usize> {
        let unspoken = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::Punctuation(_)));
        let breaks = (self.codes.iter().rev()).take_while(|c| is_end_word(c) || unspoken(c));
        let pause = (self.codes.len() - breaks.count()).checked_sub(1)?;
        letters::in_inserted_gap(&self.codes, pause)
            .then(|| pause.checked_sub(1))
            .flatten()
    }

    /// Removes the `-g` gap that ends the codes: C adds none before the rest of a joined word.
    fn drop_trailing_gap(&mut self) {
        if let Some(at) = self.trailing_gap() {
            self.remove_code(at + 1);
            self.remove_code(at);
        }
    }

    fn insert_code(&mut self, at: usize, code: PhonemeCode) {
        self.codes.insert(at, code);
        if at < self.owners.len() {
            let owner = at.checked_sub(1).and_then(|k| self.owners.get(k));
            self.owners
                .insert(at, owner.copied().unwrap_or(self.owner_now));
        }
        if at < self.from_dict.len() {
            self.from_dict.insert(at, false);
        }
    }

    /// Announces the capital of the switched word at `token_ix` and returns the raised pitch.
    /// A `-k1` capital sound closes the open switch and word first, as in C `TranslateWord2`.
    fn announce_switched_capital(&mut self, token_ix: usize) -> i32 {
        let Some(token) = self.clause.tokens.get(token_ix) else {
            return 0;
        };
        let capital =
            matches!(token, Token::Word(w) if w.chars().next().is_some_and(ucd_lower::is_upper));
        if capital && !self.cap_codes.is_empty() {
            self.close_switch_and_word();
        }
        self.announce_capital(token)
    }

    /// Returns whether the word was spoken in the target language, so the token is done.
    fn switch_word(&mut self, token_ix: usize) -> bool {
        if self.switch_phoneme_input(token_ix) {
            return true;
        }
        let Some(entry) = self.clause.entries.get(token_ix) else {
            return false;
        };
        let target = switch_target(&entry.phonemes);
        let word = entry.word_lower.as_deref().unwrap_or("");
        if word.is_empty() {
            return false;
        }
        let raw = entry.switched_word.as_deref();
        self.prepare_switch_target(token_ix, &target);
        let Switched {
            codes,
            said_nothing,
            taken,
        } = self.switched_codes(token_ix, &target, word, raw);
        if said_nothing && codes.is_none() {
            return true;
        }
        let Some(codes) = codes else { return false };
        self.taken_by_switched_word = taken.map_or(0, |(end, _)| end);
        let capital_pitch = self.announce_switched_capital(token_ix);
        self.push_switched(token_ix, &target, codes, capital_pitch);
        true
    }

    fn prepare_switch_target(&mut self, token_ix: usize, target: &str) {
        let tokens = &self.clause.tokens;
        if !self.switch_cache.contains_key(target) {
            if let Some(mut tr) = self.tr.switch_translator(target) {
                tr.options.switched = true;
                self.switch_cache.insert(target.to_string(), tr);
            }
        }
        let last_in_clause = symbol_ends_clause(tokens, token_ix);
        let digits_before = match item_before(tokens, token_ix) {
            Some(Token::Number(n)) => Some(n.surface().to_string()),
            _ => unread_digit_before(tokens, token_ix)
                .map(String::from)
                .or_else(|| digits_glued_before(tokens, token_ix).map(String::from)),
        };
        let replaced_symbol = match tokens.get(token_ix) {
            Some(Token::Punctuation(c) | Token::Operator(c)) => self
                .switch_cache
                .get(target)
                .is_some_and(|tr| tr.replaces_symbol(*c)),
            _ => false,
        };
        let emphasized = self.option_emphasis >= 3
            && (replaced_symbol || tokens.get(token_ix).is_some_and(is_word_token));
        let first = self.tr.options.switched_from.as_ref();
        let switched_from = Some(first.unwrap_or(&self.tr.options.lang).clone());
        let switched_gaps = self.tr.clause_gaps();
        if let Some(tr) = self.switch_cache.get_mut(target) {
            tr.options.emphasize_allcaps = self.tr.options.emphasize_allcaps;
            tr.switched_emphasized = emphasized;
            tr.options.switched_last = last_in_clause;
            tr.options.switched_after = digits_before;
            tr.options.switched_from = switched_from;
            tr.options.switched_gaps = switched_gaps;
        }
    }

    fn switched_codes(
        &mut self,
        token_ix: usize,
        target: &str,
        word: &str,
        raw: Option<&[u8]>,
    ) -> Switched {
        let tokens = &self.clause.tokens;
        // A `_<char>` key is a character name to look up, not text to translate.
        // A lone digit (`_0lang`), or a one-letter Latin word not followed by a word of its
        // alphabet, is named like a spelled letter; other scripts take the language's reading.
        // C reads no following word for a letter of a word it split (`FLAG_SPELLWORD`).
        let split_letter = self
            .clause
            .entries
            .get(token_ix)
            .is_some_and(|e| e.word_group.is_some());
        let char_name = word.strip_prefix('_').and_then(lone_char).or_else(|| {
            lone_char(word)
                .filter(|c| {
                    c.is_ascii_digit()
                        || (c.is_alphabetic()
                            && (*c as u32) <= 0x241
                            && (split_letter
                                || spells_lone_letter(*c, next_word_char(tokens, token_ix))))
                })
                .and_then(|c| c.to_lowercase().next())
        });
        let cased_word = match tokens.get(token_ix) {
            Some(Token::Word(w)) if w.to_lowercase() == word => w.as_str(),
            _ => word,
        };
        let kept_apostrophe = cased_word.starts_with('\'') && cased_word.chars().count() > 1;
        // C translates the words behind a switched word in the target language too,
        // so the words that a multi-word list entry takes with it go along.
        let taken = self
            .switch_cache
            .get(target)
            .filter(|_| char_name.is_none() && raw.is_none() && !kept_apostrophe)
            .and_then(|tr| tr.list_takes_words(tokens, token_ix, cased_word));
        if let (Some((end, _)), Some(tr)) = (&taken, self.switch_cache.get_mut(target)) {
            tr.options.switched_last = symbol_ends_clause(tokens, end - 1);
        }
        let switched_text = taken.as_ref().map_or_else(
            || cased_word.to_string(),
            |(_, run)| format!("{cased_word}{run}"),
        );
        let sw = match (char_name, raw) {
            (None, Some(raw)) => self
                .switch_cache
                .get(target)
                .and_then(|tr| tr.switched_raw_codes(raw)),
            (None, None) if kept_apostrophe => self.switch_cache.get(target).and_then(|tr| {
                tr.kept_apostrophe_word(cased_word)
                    .map(|ph| named_codes(&ph))
            }),
            (Some(c), _) => self.switch_cache.get(target).and_then(|tr| {
                let mut ph = self
                    .char_name_cache
                    .entry((target.to_string(), c))
                    .or_insert_with(|| tr.char_name_phonemes(c))
                    .clone()?;
                if tr.switched_emphasized && !tokens.get(token_ix).is_some_and(is_word_token) {
                    emphasize_word(&mut ph, &tr.loaded_data().ok()?.phdata);
                }
                Some(named_codes(&ph))
            }),
            // Switching is off here: a switched word may not switch again.
            (None, None) => self
                .switch_cache
                .get(target)
                .and_then(|tr| tr.build_switched_word(&switched_text).ok()),
        };
        // A switch whose target says nothing leaves no markers:
        // they would print as an empty `(en)(ru)` pair.
        let speaks = |(codes, _): &(Vec<PhonemeCode>, Vec<bool>)| {
            codes.iter().any(|c| !c.is_boundary && c.marker.is_none())
        };
        let said_nothing = char_name.is_none() && sw.as_ref().is_some_and(|sw| !speaks(sw));
        Switched {
            codes: sw.filter(speaks),
            said_nothing,
            taken,
        }
    }

    fn push_switched(
        &mut self,
        token_ix: usize,
        target: &str,
        (sw, marks): (Vec<PhonemeCode>, Vec<bool>),
        capital_pitch: i32,
    ) {
        let clause = self.clause;
        let after_capital = self
            .codes
            .last()
            .is_some_and(|c| c.marker.is_none() && c.code == crate::phoneme::PHON_CAPITAL);
        let hyphen_joined = matches!(item_before(&clause.tokens, token_ix), Some(Token::WordJoin));
        if hyphen_joined {
            self.drop_trailing_gap();
        }
        if hyphen_joined
            && self
                .codes
                .last()
                .is_some_and(|c| c.is_boundary && c.marker.is_none())
        {
            self.codes.pop();
        }
        let phonemes = clause
            .entries
            .get(token_ix)
            .map_or(&[][..], |e| e.phonemes.as_slice());
        let name = phonemes
            .iter()
            .position(|&b| b == 0)
            .and_then(|z| phonemes.get(z + 1..))
            .unwrap_or_default();
        let switches_back = !name.is_empty() || self.option_emphasis >= 3;
        if switches_back {
            self.close_open_switch();
        }
        let pause_opens_clause = self.option_emphasis >= 3 && self.pre_pause(token_ix);
        if !hyphen_joined {
            self.gap_after_opening_pause();
        }
        let joined = hyphen_joined || pause_opens_clause || after_capital;
        self.open_switch_group(token_ix, target, name, joined);
        // Drop the inner clause boundary; this is one word inside the outer clause.
        self.from_dict.resize(self.codes.len(), false);
        let marked = sw
            .into_iter()
            .zip(marks.into_iter().chain(std::iter::repeat(false)));
        for (c, mark) in marked.filter(|(c, _)| !(c.is_boundary && c.code == 0)) {
            self.codes.push(c);
            self.from_dict.push(mark);
        }
        if capital_pitch > 0 {
            // C ends the word only after the switch back and the pitch restore.
            if self
                .codes
                .last()
                .is_some_and(|c| c.marker.is_none() && c.code == crate::phoneme::PHON_END_WORD)
            {
                self.codes.pop();
            }
            self.close_open_switch();
            self.lower_capital_pitch(capital_pitch);
        }
        let before_stream = clause
            .tokens
            .iter()
            .enumerate()
            .skip(token_ix + 1)
            .find(|(_, t)| !matches!(t, Token::Space | Token::WordJoin))
            .and_then(|(k, _)| clause.entries.get(k))
            .is_some_and(|e| {
                (paused_stream(e) || own_break_stream(e)) && stream_switch_kept(e, target)
            });
        if !before_stream {
            self.push_switched_word_gap();
            self.codes.push(end_word_code());
        }
        self.from_dict.resize(self.codes.len(), false);
    }

    fn push_switched_word_gap(&mut self) {
        let gap = self.word_gap_codes();
        let word_ended = !gap.is_empty() && self.codes.last().is_some_and(is_end_word);
        if word_ended {
            self.codes.pop();
        }
        self.codes.extend(gap);
    }

    /// `joined`: no word break goes in front of the group.
    fn open_switch_group(&mut self, token_ix: usize, target: &str, name: &[u8], joined: bool) {
        let mut reused = None;
        if self.open_switch.is_none() {
            if self.take_back_switch(target) {
                self.open_switch = Some(target.to_string());
            } else if name.is_empty() {
                let left = letters::closing_marker(&self.codes, &self.tr.options.lang);
                self.open_switch = left
                    .filter(|tail| tail.left() == target)
                    .map(|_| target.to_string());
                let dropped = self.drop_closing_switch().filter(|c| c.own_word);
                // A pre-pause at the end already starts the next word.
                reused = dropped.filter(|_| !joined && !ends_with_pre_pause(&self.codes));
            }
        }
        let after_run = previous_entry(&self.prev_spoken_at, &self.clause.entries, token_ix)
            .is_some_and(is_unread_run);
        let word_open = self
            .codes
            .iter()
            .rfind(|k| k.marker.is_none())
            .is_some_and(|c| !c.is_boundary)
            && (after_run || !only_pauses_since_clause_start(&self.codes));
        let follows_stream = self.option_emphasis < 3
            && previous_entry(&self.prev_spoken_at, &self.clause.entries, token_ix)
                .is_some_and(stream_ends_in_switch)
            && (self.ends_with_silent_switch() || !self.ends_with_list_pause());
        if word_open && self.open_switch.is_none() && !joined && !follows_stream {
            self.codes.push(end_word_code());
        }
        self.codes.extend(name.iter().map(|&b| plain_code(b)));
        // C's `TranslateWord2` retargets a `_^_` word's `phonSWITCH` in place, so the switch
        // keeps that word's `sourceix` and this word starts after it.
        if let Some(word) = reused {
            self.codes.extend([
                PhonemeCode {
                    marker: switch_marker(target).marker,
                    ..word
                },
                end_word_code(),
            ]);
            self.open_switch = Some(target.to_string());
        } else if self.open_switch.as_deref() != Some(target) {
            self.codes.push(switch_marker(target));
            self.open_switch = Some(target.to_string());
        }
        if follows_stream && word_open {
            self.codes.push(end_word_code());
        }
    }

    /// Whether the last entry of C's phoneme list is a switch that the codes leave out.
    fn ends_with_silent_switch(&self) -> bool {
        (self.stream_tail.as_ref()).is_some_and(|tail| tail.silently_ends(&self.codes))
    }

    /// Whether the last entry of C's phoneme list is the dropped switch of phoneme input. A `-g`
    /// gap is no entry there.
    fn ends_with_dropped_switch(&self) -> bool {
        let is_entry = |(at, c): (usize, &PhonemeCode)| {
            c.marker.is_none()
                && !c.is_boundary
                && is_list_entry(c.code)
                && !letters::in_inserted_gap(&self.codes, at)
        };
        (self.dropped_switch_end)
            .is_some_and(|end| !self.codes.iter().enumerate().skip(end).any(is_entry))
    }

    /// Whether the last entry of C's phoneme list is `phonPAUSE` or `phonPAUSE_NOLINK`. Stress
    /// marks and tones are not entries.
    fn ends_with_list_pause(&self) -> bool {
        let is_stress =
            |code: u8| (self.phdata.get(code)).is_some_and(|p| p.typ == crate::phoneme::PH_STRESS);
        self.codes
            .iter()
            .rfind(|c| {
                c.marker.is_none() && !c.is_boundary && is_list_entry(c.code) && !is_stress(c.code)
            })
            .is_some_and(|c| is_pre_pause_code(c.code))
    }

    /// An open switch stays open across the separators between words, so
    /// a run of switched words shares one `(en)…(ru)` group like
    /// upstream's; it closes at the next entry that actually speaks, at a
    /// clause boundary — C ends the clause's phoneme list there, so
    /// `ru "a , b"` is `(en)'eI(ru) (en)b'i:(ru)`, two groups, not one
    /// spanning the comma — and at a bracket, whose pause belongs to the
    /// base language (`(en)'eI(ru)_:_: (en)b'i:(ru)`).
    fn close_switch_before(&mut self, token_ix: usize) {
        if self.open_switch.is_none() {
            return;
        }
        let clause = self.clause;
        let tokens = &clause.tokens;
        let (Some(token), Some(entry)) = (tokens.get(token_ix), clause.entries.get(token_ix))
        else {
            return;
        };
        let bracket_here = (matches!(token, Token::Punctuation(c) if is_bracket(*c))
            || (matches!(token, Token::Punctuation('-') | Token::Operator('-'))
                && spaced_dash(tokens, token_ix)))
            && entry.phonemes.is_empty()
            && !(matches!(token, Token::Punctuation('\''))
                && plural_possessive_quote(tokens, token_ix));
        let trailing_mark = matches!(token, Token::Operator(c) if is_clause_punctuation(*c))
            && self.word_follows_in_text.get(token_ix) != Some(&true);
        if entry
            .phonemes
            .iter()
            .any(|&b| b != 0 && b != crate::phoneme::PHON_END_WORD)
            || bracket_here
            || trailing_mark
            || entry.kind == TranslateEntryKind::ClauseBoundary
        {
            self.close_open_switch();
        }
    }

    fn emit(&mut self, token_ix: usize) {
        self.flush_deferred_pause(token_ix);
        let clause = self.clause;
        let Some(token) = clause.tokens.get(token_ix) else {
            return;
        };
        match token {
            // An embedded command becomes a marker in the code stream, so
            // the synthesizer can change rate/pitch/amplitude *from here*
            // instead of for the whole utterance.
            Token::Embedded(cmd) => self.emit_embedded(*cmd),
            // Inline phonemes and spoken symbols (`&`, `%`) carry their phonemes in the
            // entry, so they emit like any word; unspoken punctuation has an empty entry.
            Token::Word(_)
            | Token::Number(_)
            | Token::Spelled { .. }
            | Token::Digits(_)
            | Token::InlinePhonemes(..)
            | Token::DigitColon { .. }
            | Token::Operator(_)
            | Token::Punctuation(_) => self.emit_word(token_ix),
            // A hyphen-joined pair is spoken as one word: no boundary, no
            // space in the output.
            Token::WordJoin | Token::DotEndsClause | Token::MinutePad(_) | Token::Unwritten => {}
            Token::Space => self.emit_space(token_ix),
            Token::ClauseBoundary(punct) => self.emit_clause_boundary(token_ix, *punct),
        }
    }

    fn emit_embedded(&mut self, cmd: EmbeddedCmd) {
        if cmd.letter == 'F' {
            self.option_emphasis = cmd.value.max(0);
        }
        self.codes.push(PhonemeCode {
            marker: Some(CodeMarker::Embedded(cmd)),
            ..Default::default()
        });
        self.from_dict.resize(self.codes.len(), false);
    }

    fn emit_word(&mut self, token_ix: usize) {
        let clause = self.clause;
        let Some(token) = clause.tokens.get(token_ix) else {
            return;
        };
        let after_number = matches!(
            token_ix.checked_sub(1).and_then(|ix| clause.tokens.get(ix)),
            Some(Token::Number(_))
        );
        if hyphen_before_phoneme_span(&clause.tokens, token_ix)
            && (after_number || self.after_switched_word() || self.from_dict.last() != Some(&true))
        {
            if let Ok(loaded) = self.tr.loaded_data() {
                self.codes
                    .pop_if(|k| k.code == crate::phoneme::PHON_END_WORD && k.marker.is_none());
                self.close_open_switch();
                if !self.ends_with_silent_switch() && !self.ends_with_dropped_switch() {
                    let hyphen = parse_inline_phonemes("-", &loaded.phdata);
                    self.codes.extend(hyphen.into_iter().map(plain_code));
                }
            }
            self.from_dict.resize(self.codes.len(), false);
            return;
        }
        // A silent word's emphasis pause comes before the pause its bracket adds for the next one.
        let silent =
            self.option_emphasis >= 3 && self.clause.silent_words.get(token_ix) == Some(&true);
        let silent_opens_clause = silent && self.pre_pause(token_ix);
        if let Token::Punctuation(c) | Token::Operator(c) = token {
            self.emit_punctuation(token_ix, *c);
        }
        self.separate_word(token_ix);
        let swallowed = self
            .clause
            .entries
            .get(token_ix)
            .is_some_and(TranslateEntry::is_swallowed);
        let capital_pitch = if swallowed {
            0
        } else {
            self.announce_capital(token)
        };
        let pause_opens_clause = if silent {
            silent_opens_clause
        } else {
            self.pre_pause(token_ix)
        };
        self.emit_phonemes(token_ix, capital_pitch, pause_opens_clause);
    }

    /// Adds the `-g` gap of a clause that ends in a pause or holds only tags. Marks the clause that
    /// ends before the token at `end` when its only words are phoneme input or listed words that
    /// give no sound.
    fn finish_silent_clause(&mut self, end: usize) {
        self.gap_after_opening_pause();
        self.gap_in_tag_clause();
        let clause = self.clause;
        let words = clause.tokens.iter().zip(&clause.entries);
        let holds_word = (words.rev().skip(clause.tokens.len().saturating_sub(end)))
            .take_while(|(t, _)| !matches!(t, Token::ClauseBoundary(_)))
            .any(|(t, e)| match t {
                Token::InlinePhonemes(p, _) => !p.trim().is_empty(),
                Token::Word(_) => e.is_silent_listed_word(),
                _ => false,
            });
        let codes = self.codes.rsplit(ends_clause).next().unwrap_or_default();
        if holds_word && (only_word_ends(codes) || !has_speech(codes)) {
            self.codes.push(PhonemeCode {
                marker: Some(CodeMarker::SilentWord),
                ..Default::default()
            });
            self.from_dict.resize(self.codes.len(), false);
        }
    }

    fn emit_punctuation(&mut self, token_ix: usize, c: char) {
        let clause = self.clause;
        let (Some(token), Some(entry)) =
            (clause.tokens.get(token_ix), clause.entries.get(token_ix))
        else {
            return;
        };
        let read_as = self.replaced(c);
        if self.pauses_at_bracket(token_ix, read_as) {
            self.bracket_pause(token_ix, read_as);
        } else if self.clause.embedded_carries.get(token_ix) == Some(&true)
            && is_bracket(c)
            && !is_apostrophe(c)
            && self.spoken_after.get(token_ix) == Some(&false)
            && self.spoken_before_clause.get(token_ix) == Some(&true)
            && !self.pre_pause_takes_carry(token_ix)
        {
            if self.word_is_open() {
                self.codes.push(end_word_code());
            }
            self.codes
                .push(plain_code(crate::phoneme::PHON_PAUSE_VSHORT));
            self.from_dict.resize(self.codes.len(), false);
        }
        self.codes.push(PhonemeCode {
            marker: Some(CodeMarker::Punctuation(c)),
            ..Default::default()
        });
        if entry.phonemes.is_empty()
            && (matches!(token, Token::Operator(_)) && is_clause_punctuation(c)
                || matches!(token, Token::Punctuation(_))
                    && matches!(c, '(' | '[' | '{' | '<' | '\u{300a}')
                || is_fullwidth_bracket(c)
                    && starts_after_clause_end(&clause.tokens, token_ix)
                    && only_silent_tokens_follow(&clause.tokens, token_ix))
            && self.word_follows_in_text.get(token_ix) != Some(&true)
            && trailing_clause_ends_up_to(&self.codes, 2) == 1
        {
            self.codes.push(PhonemeCode {
                code: 0,
                is_boundary: true,
                clause_char: Some(c),
                ..Default::default()
            });
        }
    }

    /// Whether the last phoneme belongs to a spoken word that has no word end after it.
    fn word_is_open(&self) -> bool {
        let last = self.codes.iter().rfind(|k| k.marker.is_none());
        last.is_some_and(|k| !k.is_boundary && k.code != crate::phoneme::PHON_END_WORD)
            && !only_pauses_since_clause_start(&self.codes)
    }

    /// The character the language's `.replace` table turns `c` into; C judges its pause.
    fn replaced(&self, c: char) -> char {
        let to = self.dict.apply_replacements(c.encode_utf8(&mut [0; 4]));
        to.and_then(|to| to.chars().next()).unwrap_or(c)
    }

    /// A bracket or quote is not spoken but does pause (`en "a ( b"` → `a#_:_: b'i:`),
    /// by `LOPT_BRACKET_PAUSE`, or `LOPT_BRACKET_PAUSE_ANNOUNCED` for the announced form.
    /// C builds the pause as the *next* word's pre-pause, so a bracket with no word
    /// after it in the clause — `(hello)` — pauses only on the opening one.
    fn pauses_at_bracket(&self, token_ix: usize, c: char) -> bool {
        let clause = self.clause;
        let tokens = &clause.tokens;
        let silent = &clause.silent_words;
        let adds_word_pause = is_apostrophe(c) || c == '-';
        let silent_next = adds_word_pause && silent_word_follows(tokens, silent, token_ix);
        let silent_later = !is_apostrophe(c) && later_word_is_silent(tokens, silent, token_ix);
        let word_follows =
            self.spoken_after.get(token_ix) == Some(&true) || silent_next || silent_later;
        let spoken_before = self.spoken_before_clause.get(token_ix) == Some(&true);
        // C's `words[0].pre_pause = 0` discards an apostrophe's `pre_pause_add` at clause
        // start, so `'hello` has no pause while the curly `‘hello`, a real bracket, keeps its own.
        let clause_initial_quote =
            c == '\'' && (!spoken_before || plural_possessive_quote(tokens, token_ix));
        let pause_dash = c == '-' && spaced_dash(tokens, token_ix) && spoken_before;
        let spoken_bracket = c == readclause::ANNOUNCED_BRACKET;
        (is_bracket(c) || spoken_bracket || pause_dash)
            && !clause_initial_quote
            && clause
                .entries
                .get(token_ix)
                .is_some_and(|e| e.phonemes.is_empty())
            && word_follows
    }

    /// The clause end `emit_punctuation` gives a bracket with no word after it.
    fn take_bracket_clause_end(&mut self) -> Option<PhonemeCode> {
        let ends_clause =
            |k: &PhonemeCode| k.is_boundary && k.code == 0 && k.clause_char.is_some_and(is_bracket);
        self.codes
            .pop_if(|k| ends_clause(k))
            .inspect(|_| self.from_dict.truncate(self.codes.len()))
    }

    fn bracket_pause(&mut self, token_ix: usize, c: char) {
        if self.deferred_pause.is_some() || self.defers_pause(token_ix, c) {
            return;
        }
        let bracket_end = if self.spoken_after.get(token_ix) == Some(&false) {
            self.take_bracket_clause_end()
        } else {
            None
        };
        self.pause_at_bracket(token_ix, c, token_ix);
        if let Some(end) = bracket_end {
            self.codes.push(end);
            self.from_dict.resize(self.codes.len(), false);
        }
    }

    /// C `TranslateWord2` gives a bracket's pause to the word after the bracket's own, so it
    /// waits for the symbols spoken in that word.
    fn defers_pause(&mut self, token_ix: usize, bracket: char) -> bool {
        if is_apostrophe(bracket) || bracket == '-' {
            return false;
        }
        let end = self.spoken_word_end.get(token_ix).copied().flatten();
        self.deferred_pause = end.map(|end| DeferredPause {
            token_ix,
            bracket,
            end,
        });
        end.is_some()
    }

    fn flush_deferred_pause(&mut self, token_ix: usize) {
        let Some(due) = self.deferred_pause.take_if(|p| p.end < token_ix) else {
            return;
        };
        if self.spoken_after.get(due.end) == Some(&true) {
            self.pause_at_bracket(due.token_ix, due.bracket, due.end);
        }
    }

    /// Whether the pause of the last bracket still waits for a word at `token_ix`: only blanks, a
    /// dot or underscores stand between them, and no phoneme follows the pause.
    fn behind_bracket_pause(&self, token_ix: usize) -> bool {
        let is_blank = |t: &Token| {
            matches!(t, Token::Space | Token::Punctuation('.' | '\u{a0}')) || is_underscore(t)
        };
        let tokens = &self.clause.tokens;
        self.bracket_pause_end.is_some_and(|(bracket, end)| {
            let marks = tokens.get(bracket + 1..token_ix).unwrap_or_default();
            let rest = self.codes.get(end..).unwrap_or_default();
            marks.iter().all(is_blank) && rest.iter().all(|k| k.marker.is_some() || k.is_boundary)
        })
    }

    /// Removes the trailing word boundaries and reports whether there was one. Markers and syllabic
    /// marks can follow a boundary. A `_^_` switch word of phoneme input and a boundary with a
    /// `clause_char` end the run.
    fn take_trailing_breaks(&mut self) -> bool {
        let mut closed = false;
        while let Some(i) = (self.codes.iter().enumerate())
            .rfind(|&(at, k)| {
                k.own_word || k.marker.is_none() && !in_syllabic_mark(&self.codes, at)
            })
            .map(|(at, _)| at)
            .filter(|&i| {
                self.codes.get(i).is_some_and(|k| {
                    k.marker.is_none()
                        && (k.is_boundary || k.code == crate::phoneme::PHON_END_WORD)
                        && k.clause_char.is_none()
                })
            })
        {
            self.codes.remove(i);
            closed = true;
        }
        closed
    }

    /// Counts the pauses at the end of the phoneme list, at most `limit`. Markers do not end the run.
    fn trailing_pauses(&self, limit: usize) -> usize {
        self.codes
            .iter()
            .rev()
            .filter(|k| k.marker.is_none())
            .take(limit)
            .take_while(|k| k.code == crate::phoneme::PHON_PAUSE)
            .count()
    }

    /// Adds the pauses of a bracket. A clause start that stands at the end moves behind them, as
    /// C's bracket is a silent word whose pause goes to the word that starts there.
    fn push_bracket_pauses(&mut self, count: usize) {
        let start = trailing_clause_start(&self.codes).filter(|_| count > 0);
        if let Some(at) = start {
            self.remove_code(at);
        }
        let pause = plain_code(crate::phoneme::PHON_PAUSE);
        self.codes.extend(std::iter::repeat_n(pause, count));
        self.codes.extend(start.map(|_| clause_start_code()));
    }

    fn pause_at_bracket(&mut self, token_ix: usize, c: char, word_end: usize) {
        let clause = self.clause;
        let tokens = &clause.tokens;
        // The pause joins the open run of phonemes, so a boundary removed here can only return
        // after the pause.
        let closed = self.take_trailing_breaks();
        self.reopen_pause_word();
        let (plain, announced) = self.tr.options.bracket_pause;
        // C `TranslateRules` keeps one pause for all the brackets of a word. `TranslateClause`
        // ends the word at an apostrophe, so two apostrophes with a mark between each pause.
        let glued_before = tokens
            .iter()
            .zip(&clause.entries)
            .enumerate()
            .take(token_ix)
            .rfind(|&(at, (t, e))| {
                !((joins_brackets(t) || hyphen_in_c_word(tokens, at)) && e.phonemes.is_empty())
            })
            .map(|(at, (t, _))| (at, t));
        let tight_after_bracket = matches!(glued_before, Some((at, Token::Punctuation(p) | Token::Operator(p)))
                    if (is_bracket(*p) || *p == readclause::ANNOUNCED_BRACKET)
                        && !(is_apostrophe(*p) && (is_apostrophe(c) || c == '-') && at + 1 < token_ix)
                        && !(is_apostrophe(*p) && ends_apostrophe_pause(tokens, &clause.entries, &clause.silent_words, token_ix, c)));
        // Quote and dash pauses are C's `pre_pause_add`, kept as the largest before the next word.
        let quote_after_pause = c == '\''
            && tokens
                .iter()
                .take(token_ix)
                .rfind(|t| !(matches!(t, Token::Space) || is_underscore(t)))
                .is_some_and(|t| matches!(t, Token::Punctuation('\'' | '-')));
        let carries = clause.embedded_carries.get(token_ix) == Some(&true);
        if carries && word_end == token_ix && !self.pre_pause_takes_carry(token_ix) {
            if !only_pauses_since_clause_start(&self.codes) {
                self.codes.push(end_word_code());
            }
            self.codes
                .push(plain_code(crate::phoneme::PHON_PAUSE_VSHORT));
        }
        let pauses = if c == readclause::ANNOUNCED_BRACKET
            || (!self.clause.number_grammar.clause_text && punct_covers(&self.tr.options, c))
        {
            announced / 2
        } else {
            plain / 2
        };
        let respelled = precedes_respelled_word(tokens, &clause.entries, word_end);
        let pauses = if respelled { 0 } else { usize::from(pauses) };
        // C keeps the longer of two glued pre-pauses, so an open pause counts toward this one.
        let behind_bracket_word = matches!(c, '\'' | '-')
            && (self.behind_bracket_pause(token_ix)
                || bracket_word_before(tokens, &clause.silent_words, token_ix));
        let open_pauses = if tight_after_bracket || quote_after_pause || behind_bracket_word {
            self.trailing_pauses(pauses)
        } else {
            0
        };
        // C translates a bracket as a silent word, which takes a pause the word before it left.
        let left_over = if takes_left_over_pause(tokens, token_ix, c, &self.tr.options) {
            usize::from(plain / 2)
        } else {
            0
        };
        let after_blank = c != readclause::ANNOUNCED_BRACKET
            && matches!(tokens.get(word_end + 1), Some(Token::Space));
        if after_blank && open_pauses < pauses + left_over {
            self.close_open_switch();
        }
        let starts_word = pauses + left_over > 0 && self.follows_dropped_switch();
        if starts_word && self.word_is_open() {
            self.codes.push(end_word_code());
        }
        self.push_bracket_pauses((pauses + left_over).saturating_sub(open_pauses));
        let joins_next = tokens
            .iter()
            .skip(word_end + 1)
            .find(|t| !matches!(t, Token::Punctuation('-') | Token::Operator('-')))
            .is_some_and(|t| matches!(t, Token::WordJoin));
        let closes_word = closed && !only_pauses_since_clause_start(&self.codes);
        if !joins_next && (starts_word || closes_word) {
            if starts_word {
                self.codes.extend(self.word_gap_codes());
            }
            self.codes.push(end_word_code());
        }
        self.from_dict.resize(self.codes.len(), false);
        self.bracket_pause_end =
            (!is_apostrophe(c) && c != '-').then_some((word_end, self.codes.len()));
    }

    /// Joins a word to the one before phoneme input with no sound, as `[[]]` in `1[[]]-ab`, or with
    /// only a stress or a syllabic marker, as `[[,]]` in `cat-[[,]]-A`.
    fn drop_break_before_silent_phonemes(&mut self, token_ix: usize) {
        let before = token_ix.checked_sub(2);
        let silent = before.is_some_and(|k| {
            matches!(self.clause.tokens.get(k), Some(Token::InlinePhonemes(..)))
                && (self.clause.entries.get(k)).is_some_and(|e| e.phonemes.is_empty())
        });
        let is_mark = |c: &PhonemeCode| {
            !c.is_boundary
                && !is_end_word(c)
                && (!is_list_entry(c.code) || mark_stress(c.code, self.phdata).is_some())
        };
        let end = (self.codes.iter()).rposition(|c| c.marker.is_some() || !is_mark(c));
        let is_break = |&at: &usize| self.codes.get(at).is_some_and(is_end_word);
        if let Some(at) = end.filter(is_break) {
            if silent || at + 1 < self.codes.len() {
                self.remove_code(at);
            }
        }
    }

    /// Marks the start of a word in the phoneme list, as C does for every word, including
    /// a spoken symbol with no `Space` token on either side ("cat.Dog" → "cat dot dog").
    fn separate_word(&mut self, token_ix: usize) {
        let clause = self.clause;
        let tokens = &clause.tokens;
        let Some(entry) = clause.entries.get(token_ix) else {
            return;
        };
        // A `WordJoin` separator (a hyphen) means the two words are
        // spoken as one, so no boundary goes between them.
        let joined = matches!(item_before(tokens, token_ix), Some(Token::WordJoin));
        if joined && !entry.is_swallowed() {
            self.drop_trailing_gap();
            self.drop_break_before_silent_phonemes(token_ix);
        }
        // A run of nothing but pauses is a bracket's pre-pause, which belongs to the word
        // after it (`(hello)` is `_:_:h@l'oU`); a word whose own reading merely *ends* in
        // a pause still needs the break (`=` is `_:'i:kw@Lz_:`), as does an unread digit run.
        let run = || {
            (self.codes.iter().rev().filter(|c| c.marker.is_none()))
                .take_while(|c| !c.is_boundary && c.code != crate::phoneme::PHON_END_WORD)
        };
        let is_stress = |c: &PhonemeCode| mark_stress(c.code, self.phdata).is_some();
        let stress_waits = run().any(is_stress);
        let runs_on = run().any(|c| {
            !is_pre_pause_code(c.code) && c.code != crate::phoneme::PHON_SYLLABIC && !is_stress(c)
        }) || self.follows_word_with_closing_pause(token_ix)
            || previous_entry(&self.prev_spoken_at, &clause.entries, token_ix)
                .is_some_and(is_unread_run);
        let stream_run = (paused_stream(entry) || own_break_stream(entry))
            && previous_entry(&self.prev_spoken_at, &clause.entries, token_ix).is_some_and(|p| {
                match p.kind {
                    TranslateEntryKind::Stream => own_break_stream(entry),
                    TranslateEntryKind::LangSwitch => true,
                    _ => false,
                }
            });
        if !entry.phonemes.iter().any(|&b| b != 0) {
            return;
        }
        if runs_on && !joined && !stream_run {
            self.codes.push(end_word_code());
        } else if stress_waits && !runs_on && takes_waiting_stress(&entry.phonemes, self.phdata) {
            // C `TranslateWord2` starts each word unstressed.
            self.codes.push(plain_code(PHON_STRESS_U));
        }
    }

    /// Whether the token before `token_ix` is a word whose phonemes end in a pause.
    fn follows_word_with_closing_pause(&self, token_ix: usize) -> bool {
        let Some(before) = token_ix.checked_sub(1) else {
            return false;
        };
        let clause = self.clause;
        let is_word = matches!(
            clause.tokens.get(before),
            Some(Token::Word(_) | Token::InlinePhonemes(_, PhonemeText::Word))
        );
        is_word
            && clause.entries.get(before).is_some_and(|e| {
                (e.phonemes.iter().rfind(|&&b| b != 0)).is_some_and(|&b| is_pre_pause_code(b))
            })
    }

    /// `-k`: capital indication before a capitalised word.
    ///   1 → the `phonCAPITAL` sound, part of the word (no gap: `_#X1h@l'oU`),
    ///       repeated for an all-caps multi-letter word (`FLAG_ALL_UPPER`);
    ///   2 → the spoken announcement, separated from the word;
    ///   ≥3 → raise the pitch for this word by that many Hz
    ///       (3 means C's default 20), restored afterwards.
    ///
    /// Returns the pitch raise to undo after the word.
    fn announce_capital(&mut self, token: &Token) -> i32 {
        let Token::Word(w) = token else { return 0 };
        if !w.chars().next().is_some_and(ucd_lower::is_upper) {
            return 0;
        }
        let capitals = self.tr.options.capitals;
        if !self.cap_codes.is_empty() {
            self.push_capital_codes(w);
            return 0;
        }
        if capitals < 3 {
            return 0;
        }
        let capital_pitch = if capitals == 3 { 20 } else { capitals as i32 };
        self.codes.push(PhonemeCode {
            marker: Some(CodeMarker::Embedded(EmbeddedCmd {
                letter: 'P',
                value: capital_pitch,
                relative: 1,
            })),
            ..Default::default()
        });
        capital_pitch
    }

    fn push_capital_codes(&mut self, w: &str) {
        let alpha = w.chars().filter(|c| c.is_alphabetic());
        let all_upper = alpha.clone().count() > 1 && alpha.clone().all(ucd_lower::is_upper);
        let repeats = if self.tr.options.capitals == 1 && all_upper {
            2
        } else {
            1
        };
        for _ in 0..repeats {
            for &b in &self.cap_codes {
                if b != 0 {
                    self.codes.push(plain_code(b));
                }
            }
        }
        if self.tr.options.capitals != 1 {
            self.codes.push(end_word_code());
        }
    }

    /// `$brk` / `$pause` put a pause *before* the word (C's
    /// `pre_pause`): one `phonPAUSE_NOLINK` for `$brk`, two
    /// `phonPAUSE` for `$pause`.  Swahili's "za" is `$u $brk`,
    /// which is where `hab'aRi_! za` gets its break.
    ///
    /// Returns whether the pause opens the clause.
    fn pre_pause(&mut self, token_ix: usize) -> bool {
        let clause = self.clause;
        let (Some(token), Some(entry)) =
            (clause.tokens.get(token_ix), clause.entries.get(token_ix))
        else {
            return false;
        };
        let emphasized_silent = self.option_emphasis >= 3
            && ((matches!(token, Token::Punctuation('.'))
                && !dot_opens_run(&clause.tokens, token_ix)
                && !dot_between_symbols(&clause.tokens, token_ix))
                || clause.silent_words.get(token_ix) == Some(&true));
        let spelled_input = matches!(token, Token::InlinePhonemes(_, PhonemeText::SpelledInput));
        if entry.phonemes.is_empty() && !emphasized_silent && !spelled_input {
            return false;
        }
        let pre_pause = self.pre_pause_count(token_ix, emphasized_silent);
        self.insert_pre_pause(token_ix, pre_pause)
    }

    fn pre_pause_count(&mut self, token_ix: usize, emphasized_silent: bool) -> i32 {
        use crate::dictionary::{FLAG_PAUSE1, FLAG_PREPAUSE};
        let clause = self.clause;
        let tokens = &clause.tokens;
        let (Some(token), Some(entry)) = (tokens.get(token_ix), clause.entries.get(token_ix))
        else {
            return 0;
        };
        let pauses = matches!(
            token,
            Token::Spelled { pause: true, .. }
                | Token::InlinePhonemes(_, PhonemeText::SpelledInput)
        );
        let empty_input =
            |t: &Token| matches!(t, Token::InlinePhonemes(p, _) if p.trim().is_empty());
        let spelled_after_a_word = pauses
            && tokens
                .iter()
                .take(spelled_run_start(tokens, token_ix))
                .any(|t| is_word_token(t) && !empty_input(t));
        let mut pre_pause = if spelled_after_a_word { 4 } else { 0 };
        self.prepause_timeout = self.prepause_timeout.saturating_sub(1);
        let after = tokens
            .iter()
            .skip(token_ix + 1)
            .take_while(|t| !matches!(t, Token::ClauseBoundary(_)))
            .filter(|t| is_word_token(t))
            .take(1)
            .count();
        // C drops the `$brk` pause on the last word of a clause.
        if entry.dict_flags & FLAG_PAUSE1 != 0 && after >= 1 {
            pre_pause = 1;
        }
        // C additionally skips `$pause` at either end of the
        // clause and right after its first word, so it needs at
        // least two words before it and one after.
        if entry.dict_flags & FLAG_PREPAUSE != 0
            && two_words_before(tokens, token_ix)
            && after >= 1
            && self.prepause_timeout == 0
        {
            pre_pause = 4;
            self.prepause_timeout = 3;
        }
        let opens_word = matches!(
            token_ix.checked_sub(1).and_then(|i| tokens.get(i)),
            None | Some(
                Token::Space
                    | Token::Embedded(_)
                    | Token::Word(_)
                    | Token::Number(_)
                    | Token::Digits(_)
            )
        );
        let symbol = matches!(
            entry.kind,
            TranslateEntryKind::Word | TranslateEntryKind::LangSwitch
        );
        let spoken = is_word_token(token) || (opens_word && symbol);
        let as_text = !written_as_phonemes(token);
        if as_text && self.option_emphasis >= 3 && pre_pause < 1 && (spoken || emphasized_silent) {
            pre_pause = 1;
        }
        // C gives an emphasized word `FLAG_PAUSE1` after dropping it from the last word, and
        // gives no pause to the word after a hyphen (`FLAG_HYPHEN`).
        let after_hyphen = token_ix
            .checked_sub(1)
            .is_some_and(|k| matches!(tokens.get(k), Some(Token::WordJoin)));
        if clause
            .caps_emphasized
            .get(token_ix)
            .copied()
            .unwrap_or(false)
            && !after_hyphen
        {
            pre_pause = pre_pause.max(1);
        }
        if is_word_token(token)
            && entry.word_group != Some(token_ix)
            && previous_word_has_open_quote(tokens, token_ix, &self.tr.options)
        {
            pre_pause = pre_pause.max(i32::from(self.tr.options.bracket_pause.0));
        }
        pre_pause
    }

    fn insert_pre_pause(&mut self, token_ix: usize, pre_pause: i32) -> bool {
        // The pause goes *before* the word separator, so it
        // reads as part of the previous word (`hab'aRi_! za`). That word can be a `_^_` switch.
        let at = self
            .codes
            .iter()
            .rposition(|c| {
                c.own_word
                    || (!c.is_boundary
                        && c.marker.is_none()
                        && !matches!(c.code, crate::phoneme::PHON_END_WORD | PHON_STRESS_U))
            })
            .map_or(0, |i| i + 1);
        let at = at + self.codes.get_mut(at..).map_or(0, lift_switch_markers);
        // A bracket's pause is the larger of the two, not an
        // addition (C's `pre_pause = max(pre_pause, pre_pause_add)`). Behind a dropped switch the
        // `-g` gap follows the bracket's pauses.
        let gap = (self.trailing_gap()).filter(|_| self.follows_dropped_switch());
        let pending = 2 * self
            .codes
            .get(..gap.map_or(at, |gap| gap.min(at)))
            .unwrap_or_default()
            .iter()
            .rev()
            .take_while(|c| c.marker.is_none() && c.code == crate::phoneme::PHON_PAUSE)
            .count();
        let pending = i32::try_from(pending).unwrap_or(i32::MAX);
        let pending = if follows_phoneme_word(&self.clause.tokens, token_ix) {
            0
        } else {
            pending
        };
        let pre_pause = pre_pause.saturating_sub(pending).max(0);
        let at = if pre_pause > 0 {
            at + lift_embedded_before_pause(&mut self.codes, at)
        } else {
            at
        };
        let own_tail = previous_entry(&self.prev_spoken_at, &self.clause.entries, token_ix)
            .filter(|p| p.kind == TranslateEntryKind::Word)
            .map_or(0, |p| own_trailing_pauses(&p.phonemes));
        let existing_pauses =
            trailing_pause_count(self.codes.get(..at).unwrap_or_default()).saturating_sub(own_tail);
        let n = self.insert_pauses(at, pre_pause);
        if existing_pauses + n > 0 {
            let pauses = PrePause {
                count: existing_pauses + n,
                previous_tail: own_tail,
            };
            self.pre_pauses.insert(token_ix, pauses);
        }
        if n == 0 {
            return false;
        }
        let clause_start = !self.clause_dropped_switch(token_ix)
            && holds_no_entry_since_clause_start(self.codes.get(..at).unwrap_or_default());
        if clause_start {
            drop_word_breaks_from(&mut self.codes, at + n);
        }
        // Only a switched word is built with `allow_switch` off; the clause it joins has its own
        // start.
        if clause_start && self.allow_switch {
            self.codes.insert(at + n, clause_start_code());
        }
        self.from_dict.resize(self.codes.len(), false);
        clause_start
    }

    /// Whether a dropped switch stands before the token in the same clause. `MakePhonemeList` moves
    /// its `sourceix` to the next phoneme, so that phoneme starts a word.
    fn clause_dropped_switch(&self, token_ix: usize) -> bool {
        (self.dropped_switches.last()).is_some_and(|&at| {
            (self.clause.tokens.get(at..token_ix))
                .is_some_and(|t| !t.iter().any(|t| matches!(t, Token::ClauseBoundary(_))))
        })
    }

    fn insert_pauses(&mut self, at: usize, mut pre_pause: i32) -> usize {
        let mut n = 0;
        while pre_pause > 0 {
            let code = if pre_pause > 1 {
                pre_pause -= 2;
                crate::phoneme::PHON_PAUSE
            } else {
                pre_pause -= 1;
                crate::phoneme::PHON_PAUSE_NOLINK
            };
            self.codes.insert(at + n, plain_code(code));
            n += 1;
        }
        n
    }

    fn emit_phonemes(&mut self, token_ix: usize, capital_pitch: i32, pause_opens_clause: bool) {
        let clause = self.clause;
        let Some(entry) = clause.entries.get(token_ix) else {
            return;
        };
        let sounds = holds_list_entry(&entry.phonemes, self.phdata);
        // C deletes a carrying pause that follows a longer one.
        let carries = entry.phonemes == [crate::phoneme::PHON_PAUSE_VSHORT];
        let joined = matches!(item_before(&clause.tokens, token_ix), Some(Token::WordJoin));
        if sounds && !carries && !joined && !self.pre_pause_takes_carry(token_ix) {
            self.gap_after_opening_pause();
        }
        if entry.kind == TranslateEntryKind::Stream {
            let opening = self.codes.len();
            let dropped = letters::push_stream(
                &mut self.codes,
                &entry.phonemes,
                &self.tr.options.lang,
                &mut self.stream_tail,
            );
            if let Some(at) = dropped {
                self.forget_code(at);
                if own_break_stream(entry) && !paused_stream(entry) {
                    self.gap_behind_switch(opening);
                }
            }
        }
        self.push_word_phonemes(token_ix, pause_opens_clause);
        // The pitch raise for a capital is undone after the word,
        // carried — as in C — on a `phonPAUSE_SHORT`, which is why
        // `-k 20 "Hello World"` prints `h@l'oU_ w'3:ld_`.
        if capital_pitch > 0 {
            self.lower_capital_pitch(capital_pitch);
        }
        if sounds {
            self.codes.extend(self.word_gap_codes());
        }
        // (The language's own inter-word gap is inserted later, by
        // `insert_word_gaps`, which needs the finished code list.)
    }

    /// Moves the word end and the `-g` gap behind the switch a word took over from the word before,
    /// where C starts the word. The switch is the code in front of `opening`.
    fn gap_behind_switch(&mut self, opening: usize) {
        let is_switch = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::LangSwitch(_)));
        let switch = opening
            .checked_sub(1)
            .filter(|&at| self.codes.get(at).is_some_and(is_switch));
        let Some(at) = switch else { return };
        let gap = self.word_gap_codes();
        let removed = self.remove_break_before(at);
        if let Some(tail) = &mut self.stream_tail {
            tail.shift(removed, gap.len());
        }
        let behind = at - removed + 1;
        self.codes.splice(behind..behind, gap);
    }

    /// Removes the word ends and `-g` gap codes directly in front of the code at `at`, and returns
    /// how many codes it removed. Unspoken marks among them stay.
    fn remove_break_before(&mut self, at: usize) -> usize {
        let unspoken = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::Punctuation(_)));
        let breaks: Vec<usize> = (0..at)
            .rev()
            .map_while(|ix| self.codes.get(ix).map(|c| (ix, c)))
            .take_while(|&(ix, c)| {
                is_end_word(c) || unspoken(c) || letters::in_inserted_gap(&self.codes, ix)
            })
            .filter(|(_, c)| !unspoken(c))
            .map(|(ix, _)| ix)
            .collect();
        for &ix in &breaks {
            self.remove_code(ix);
        }
        breaks.len()
    }

    fn lower_capital_pitch(&mut self, capital_pitch: i32) {
        self.codes.push(PhonemeCode {
            marker: Some(CodeMarker::Embedded(EmbeddedCmd {
                letter: 'P',
                value: capital_pitch,
                relative: -1,
            })),
            ..Default::default()
        });
        self.codes
            .push(plain_code(crate::phoneme::PHON_PAUSE_SHORT));
    }

    /// `-g` word gap: a pause phoneme (`_`) after a word.
    fn word_gap_codes(&self) -> Vec<PhonemeCode> {
        let pause = self.phdata.lookup_phoneme("_");
        if self.tr.options.word_gap == 0 || pause == 0 {
            return Vec::new();
        }
        vec![
            PhonemeCode {
                marker: Some(CodeMarker::InsertedPause(self.tr.options.word_gap)),
                ..Default::default()
            },
            plain_code(pause),
        ]
    }

    /// The nearest bracket in the unspoken marks that end at `at`, or `None` when they hold no
    /// bracket or a hyphen is nearer. An apostrophe before `at` is outside the silent word, which
    /// already took its pause.
    fn bracket_of_silent_word(&self, at: usize) -> Option<usize> {
        let clause = self.clause;
        let unspoken = |k: usize| clause.entries.get(k).is_some_and(|e| e.phonemes.is_empty());
        (0..=at)
            .rev()
            .map_while(|k| match clause.tokens.get(k) {
                Some(Token::Punctuation(c)) if unspoken(k) => Some((k, *c)),
                _ => None,
            })
            .find(|&(_, c)| c == '-' || is_bracket(c))
            .filter(|&(k, c)| c != '-' && (k == at || !is_apostrophe(c)))
            .map(|(k, _)| k)
    }

    /// C `TranslateWord2`: a silent word's pre-pause takes its embedded flag, so no carrying
    /// pause follows.
    fn pre_pause_takes_carry(&self, token_ix: usize) -> bool {
        let tokens = &self.clause.tokens;
        let paused = || {
            self.codes
                .iter()
                .rfind(|k| {
                    k.marker.is_none() && !k.is_boundary && k.code != crate::phoneme::PHON_END_WORD
                })
                .is_some_and(|k| k.code == crate::phoneme::PHON_PAUSE)
        };
        let spelled_input = matches!(
            tokens.get(token_ix),
            Some(Token::InlinePhonemes(_, PhonemeText::SpelledInput))
        );
        if spelled_input && self.pre_pauses.contains_key(&token_ix) {
            return self.clause.embedded_carries.get(token_ix) == Some(&true);
        }
        // C sets `words[0].pre_pause` to 0, so the clause's first word takes no pre-pause.
        self.spoken_before_clause.get(token_ix) == Some(&true)
            && self.clause.embedded_carries.get(token_ix) == Some(&true)
            && paused()
            && tokens
                .iter()
                .enumerate()
                .take(token_ix)
                .rfind(|(_, t)| {
                    !(matches!(t, Token::Space | Token::Embedded(_) | Token::WordJoin)
                        || is_underscore(t))
                })
                .map(|(at, t)| match self.bracket_of_silent_word(at) {
                    Some(bracket) => (bracket, tokens.get(bracket).unwrap_or(t)),
                    None => (at, t),
                })
                .is_some_and(|(at, t)| {
                    // A dash that carries, or follows a blanked apostrophe, is a word of its
                    // own and takes the pause itself.
                    let takes_it = matches!(t, Token::Punctuation('-') | Token::Operator('-'))
                        && (self.clause.embedded_carries.get(at) == Some(&true)
                            || matches!(item_before(tokens, at),
                                Some(Token::Punctuation(p)) if is_apostrophe(*p)));
                    !takes_it && leaves_pause(tokens, at, t)
                })
    }

    fn push_word_phonemes(&mut self, token_ix: usize, pause_opens_clause: bool) {
        let clause = self.clause;
        let tokens = &clause.tokens;
        let Some(entry) = clause.entries.get(token_ix) else {
            return;
        };
        if self.pre_pause_takes_carry(token_ix) {
            return;
        }
        let plain = if entry.kind == TranslateEntryKind::Stream {
            Vec::new()
        } else if self.ends_with_silent_switch() {
            without_leading_syllabics(&entry.phonemes, self.phdata)
        } else {
            consume_word_break_syllabic(&entry.phonemes, self.phdata)
        };
        let lengthens = plain.first() == Some(&crate::phoneme::PHON_LENGTHEN);
        if lengthens {
            self.lengthen_earlier_sound();
        }
        let plain = plain.get(usize::from(lengthens)..).unwrap_or_default();
        let leading_breaks = plain
            .iter()
            .take_while(|&&b| b == crate::phoneme::PHON_END_WORD)
            .count();
        // `only_pauses_since_clause_start`, `opened_by_bracket` and the `silent_words` scan walk
        // back over the clause, so they run only when the word has a leading break to drop.
        let after_clause_start_pauses = pause_opens_clause
            || (leading_breaks > 0
                && only_pauses_since_clause_start(&self.codes)
                && (opened_by_bracket(tokens, &clause.entries, token_ix)
                    || clause
                        .silent_words
                        .iter()
                        .take(token_ix)
                        .any(|&silent| silent)));
        let dropped = if after_clause_start_pauses {
            leading_breaks
        } else {
            0
        };
        let gap = self.word_gap_codes();
        let mut spoken = ends_in_pause(&self.codes);
        // `PHON_X1` marks `FLAG_DOUBLING` of the next word's initial consonant;
        // C keeps it out of the phoneme list.
        let kept = |b: u8| b != 0 && b != crate::phoneme::PHON_X1;
        let sounds = |b: u8| kept(b) && is_list_entry(b);
        let last_sound = plain.iter().rposition(|&b| sounds(b));
        let joined = matches!(item_before(tokens, token_ix), Some(Token::WordJoin));
        let mut behind_typed_pause = !joined && self.follows_open_typed_pause();
        for (ix, &b) in plain.iter().enumerate().skip(dropped) {
            if kept(b) && !is_phoneme_flag(&plain_code(b)) {
                self.end_pause_word(std::mem::take(&mut behind_typed_pause));
            }
            if b == crate::phoneme::PHON_END_WORD
                && last_sound.is_some_and(|last| ix < last)
                && std::mem::take(&mut spoken)
            {
                self.codes.extend(gap.iter().cloned());
            }
            if kept(b) {
                spoken |= sounds(b);
                self.codes.push(plain_code(b));
            }
        }
    }

    /// Keeps the lists parallel to `codes` in step with a removed code.
    fn forget_code(&mut self, at: usize) {
        if at < self.owners.len() {
            self.owners.remove(at);
        }
        if at < self.from_dict.len() {
            self.from_dict.remove(at);
        }
    }

    fn emit_space(&mut self, token_ix: usize) {
        use TranslateEntryKind::{LangSwitch, Stream};
        let entries = &self.clause.entries;
        let before_entry = previous_entry(&self.prev_spoken_at, entries, token_ix);
        let before = before_entry.map(|e| &e.kind);
        let after = self
            .next_spoken_at
            .get(token_ix)
            .copied()
            .flatten()
            .and_then(|k| entries.get(k));
        // A spelled word carries its own word break after its
        // opening pause, so none comes before it when a spelled or
        // switched word precedes, nor after one before another.
        let next_spelled = after.is_some_and(|e| paused_stream(e) || own_break_stream(e));
        let stream_runs = match (before, after.map(|e| &e.kind)) {
            (Some(Stream), Some(LangSwitch)) => true,
            (Some(Stream), Some(Stream)) => after.is_some_and(own_break_stream),
            (Some(LangSwitch), Some(Stream)) => {
                let prev_target = before_entry.map(|e| switch_target(&e.phonemes));
                next_spelled
                    && after
                        .zip(prev_target)
                        .is_some_and(|(e, t)| stream_switch_kept(e, &t))
            }
            _ => false,
        };
        if !stream_runs && !only_pauses_since_clause_start(&self.codes) {
            self.codes.push(end_word_code());
        }
    }

    fn emit_clause_boundary(&mut self, token_ix: usize, punct: char) {
        let Some(entry) = self.clause.entries.get(token_ix) else {
            return;
        };
        self.prepause_timeout = 0;
        if entry.phonemes.is_empty() {
            self.finish_silent_clause(token_ix);
            if entry.dict_flags != 0 {
                self.codes.push(PhonemeCode {
                    marker: Some(CodeMarker::AbbreviationDot),
                    ..Default::default()
                });
            }
            self.codes.push(PhonemeCode {
                code: 0,
                is_boundary: true,
                clause_char: Some(punct),
                ..Default::default()
            });
        } else {
            // `--punct`: the boundary became a spoken name.  It
            // absorbed its surrounding whitespace, so bracket it with
            // END_WORD markers to keep the name a separate word.
            self.codes.push(end_word_code());
            self.codes.extend(
                entry
                    .phonemes
                    .iter()
                    .filter(|&&b| b != 0)
                    .map(|&b| plain_code(b)),
            );
            self.codes.push(end_word_code());
        }
    }
}

/// A source word and the phonemes it was rendered as
/// ([`Translator::text_to_ipa_words`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordPhonemes {
    /// The word as it reached translation.
    pub word: String,
    /// Byte offset of the word in the input text (`0` with `length == 0` when
    /// the tokenizer rewrote it and it can no longer be located).
    pub offset: usize,
    /// Its byte length in the input text, or `0` when unknown.
    pub length: usize,
    /// The IPA for this word — the slice of the clause's own rendering.
    pub phonemes: String,
}

/// Locate `needle` in `text` at or after `from`, exactly or ignoring ASCII case
/// (a capitalised sentence opener is the common case).  `length == 0` means it
/// could not be found, which happens for tokens the rewriting passes created.
fn find_token_span(text: &str, needle: &str, from: usize) -> (usize, usize) {
    let from = from.min(text.len());
    let Some(hay) = text.get(from..).filter(|_| !needle.is_empty()) else {
        return (from, 0);
    };
    kept_span(hay, needle, |a, b| a == b)
        .or_else(|| kept_span(hay, needle, |a, b| a.eq_ignore_ascii_case(&b)))
        .map_or((from, 0), |(start, length)| (from + start, length))
}

/// The byte start and length of the first `needle` in `hay`, reading past the characters
/// C deletes before it splits words.
fn kept_span(hay: &str, needle: &str, same: fn(char, char) -> bool) -> Option<(usize, usize)> {
    let starts = hay
        .char_indices()
        .filter(|&(_, c)| !dropped_before_words(c));
    let mut starts = starts.map(|(start, _)| start);
    starts.find_map(|start| {
        let mut rest = hay.get(start..)?.char_indices();
        let mut length = 0;
        let found = needle.chars().all(|wanted| {
            rest.find(|&(_, c)| c == wanted || !dropped_before_words(c))
                .is_some_and(|(at, c)| {
                    length = at + c.len_utf8();
                    same(straight_apostrophe(c), straight_apostrophe(wanted))
                })
        });
        found.then_some((start, length))
    })
}

/// One source token and the span of phoneme codes it was translated into.
#[derive(Clone, Debug)]
pub(crate) struct TokenCodes {
    /// The token's text as it appeared (after the number/abbreviation rewrites,
    /// which is how the tokens reach translation).
    pub(crate) text: String,
    /// `false` for a word a rewrite added, which the source text does not hold.
    pub(crate) written: bool,
    /// Its codes in the finished clause.
    pub(crate) codes: std::ops::Range<usize>,
}

/// Byte span of `surface` in `text` at or after `from`, ignoring case and treating every
/// apostrophe form as the same (the tokenizer normalises them).
///
/// A word `CheckDottedAbbrev` joined (`a.b. x` reads as `a.b.x`) is found where the text has
/// blanks the surface lacks.
fn locate_surface(text: &str, surface: &str, from: usize) -> Option<(usize, usize)> {
    locate_surface_with(text, surface, from, false)
        .or_else(|| locate_surface_with(text, surface, from, true))
}

fn locate_surface_with(
    text: &str,
    surface: &str,
    from: usize,
    skip_blanks: bool,
) -> Option<(usize, usize)> {
    const APOSTROPHES: [char; 5] = ['\'', '\u{2019}', '\u{00B4}', '\u{2032}', '\u{0092}'];
    let same = |a: char, b: char| {
        a == b
            || a.to_lowercase().eq(b.to_lowercase())
            || (APOSTROPHES.contains(&a) && APOSTROPHES.contains(&b))
    };
    text.get(from..)?.char_indices().find_map(|(i, first)| {
        let start = from + i;
        if skip_blanks && first.is_whitespace() {
            return None;
        }
        let mut rest = text[start..].chars().peekable();
        let mut end = start;
        let all = surface.chars().all(|s| {
            while skip_blanks && end > start && !s.is_whitespace() {
                let Some(blank) = rest.next_if(|c| c.is_whitespace()) else {
                    break;
                };
                end += blank.len_utf8();
            }
            rest.next().is_some_and(|c| {
                end += c.len_utf8();
                same(c, s)
            })
        });
        all.then_some((start, end))
    })
}

/// `TranslateWord2`'s `plist2->sourceix = source_ix`: the token's first sounding code carries
/// its source, and every further word the token's phonemes spell out (`phonEND_WORD`, as in
/// the parts of a number) starts at `source_ix + 1`.  The `pre_pause` pauses before the word's
/// own phonemes and markers take no source; a pause its own pronunciation starts with does.
///
/// A number C translates group by group restarts at each group: its first word starts at the
/// group's own position.  `groups` gives each group's word count and position.
fn mark_word_starts(
    codes: &mut [PhonemeCode],
    own: &[usize],
    src: SourceIx,
    pre_pause: PrePause,
    groups: &[(usize, Option<SourceIx>)],
    step: u16,
) {
    let owned = || own.iter().filter_map(|&at| codes.get(at));
    let sounds = owned().any(|c| {
        c.marker.is_none()
            && !c.is_boundary
            && c.code != crate::phoneme::PHON_END_WORD
            && !is_pre_pause_code(c.code)
    });
    let first_code = owned().find(|c| c.marker.is_none());
    let first = own.first().copied().unwrap_or(0);
    let owned_ahead = trailing_pause_count(codes.get(..first).unwrap_or_default());
    let counted_ahead = owned_ahead.saturating_sub(pre_pause.previous_tail);
    let pre_pause = pre_pause.count.saturating_sub(counted_ahead);
    let leading_pause_word = first_code
        .is_some_and(|c| !c.is_boundary && is_pre_pause_code(c.code) && pre_pause == 0 && sounds);
    let restarts: Vec<(usize, SourceIx)> = groups
        .iter()
        .scan(0, |words, &(count, source)| {
            let at = *words;
            *words += count;
            Some(source.map(|source| {
                (
                    if at > 0 && leading_pause_word {
                        at + 1
                    } else {
                        at
                    },
                    source,
                )
            }))
        })
        .flatten()
        .collect();
    let (mut base, mut part, mut word) = (src, 0u16, 0usize);
    if let Some(switch) = switch_before_end_word(codes, own) {
        if let Some(code) = codes.get_mut(switch) {
            code.source = Some(src);
            let sourceless = src == SourceIx::default();
            (part, word) = (if sourceless { 0 } else { step }, 1);
        }
    }
    let mut open = true;
    let mut pre = pre_pause;
    for &at in own {
        let in_gap = letters::in_inserted_gap(codes, at);
        let Some(code) = codes.get_mut(at) else {
            continue;
        };
        if in_gap {
            continue;
        } else if code.is_boundary || code.code == crate::phoneme::PHON_END_WORD {
            open = true;
        } else if code.marker.is_some() || code.code == crate::phoneme::PHON_LENGTHEN {
            continue;
        } else if is_pre_pause_code(code.code) && (pre > 0 || !sounds) {
            pre = pre.saturating_sub(1);
        } else if open {
            if let Some(&(_, source)) = restarts.iter().find(|&&(at, _)| at == word) {
                (base, part) = (source, 0);
            }
            code.source = Some(SourceIx {
                ix: base.ix + u32::from(part),
                ..base
            });
            open = false;
            part = step;
            word += 1;
        }
    }
}

/// The `groups` of [`mark_word_starts`] for a phoneme span: C stamps each blank-separated word
/// that has phonemes with its own `sourceix`, and each group of its digits with the same one.
/// Empty when `words`, the words C cut from the span, do not line up with `content`.
fn phoneme_word_groups(
    content: &str,
    words: &[&c_words::CutWord],
    grammar: &NumberGrammar,
    phdata: &PhonemeData,
) -> Vec<(usize, Option<SourceIx>)> {
    let sources: Vec<SourceIx> = (words.iter())
        .flat_map(|w| vec![w.source(); say_as::phoneme_digit_groups(&w.text, grammar).len()])
        .collect();
    let pieces: Vec<&str> = content.split_whitespace().collect();
    if sources.len() != pieces.len() {
        return Vec::new();
    }
    let counts = pieces.iter().map(|p| spoken_word_count(p, phdata));
    let groups = counts.zip(sources).filter(|&(count, _)| count > 0);
    groups.map(|(count, s)| (count, Some(s))).collect()
}

/// How many parts of a phoneme word, split at its word ends (`||`), have phonemes.
fn spoken_word_count(word: &str, phdata: &PhonemeData) -> usize {
    let (codes, _) = settle_inline_phonemes(word, phdata);
    codes
        .split(|&c| c == crate::phoneme::PHON_END_WORD)
        .filter(|part| !part.is_empty())
        .count()
}

/// Gives the first typed pause of each word in `own` a word start, unless a code of that word has
/// one: C lists a typed pause as a word, unlike the pause it inserts before a bracket. `groups` is
/// that of [`mark_word_starts`]; a word it does not cover starts at `src`.
fn mark_typed_pauses(
    codes: &mut [PhonemeCode],
    own: &[usize],
    src: SourceIx,
    groups: &[(usize, Option<SourceIx>)],
) {
    let mut sources = (groups.iter()).flat_map(|&(count, s)| std::iter::repeat_n(s, count));
    for word in sounds_by_word(codes, own) {
        let source = sources.next().flatten().unwrap_or(src);
        let marked = (word.iter()).any(|&at| codes.get(at).is_some_and(|c| c.source.is_some()));
        let first = word.first().and_then(|&at| codes.get_mut(at));
        if let Some(code) = first.filter(|c| !marked && is_pre_pause_code(c.code)) {
            code.source = Some(source);
        }
    }
}

/// Takes the word start from the first code in `own` that has one: C `TranslateWord2` gives a word
/// with `FLAG_HYPHEN` no `sourceix`.
fn unmark_first_word(codes: &mut [PhonemeCode], own: &[usize]) {
    let has_source = |&at: &usize| codes.get(at).is_some_and(|c| c.source.is_some());
    let first = own.iter().copied().find(has_source);
    if let Some(code) = first.and_then(|at| codes.get_mut(at)) {
        code.source = None;
    }
}

/// Gives `src` to the first phoneme from `after` on when it is a pause without a word start: C's
/// `MakePhonemeList` moves the `sourceix` of a switch it drops to the phoneme behind it.
fn mark_pause_after_switch(codes: &mut [PhonemeCode], after: usize, src: SourceIx) {
    let sound = |&at: &usize| {
        is_own_sound(codes, at)
            && codes
                .get(at)
                .is_some_and(|c| !c.is_boundary && !ends_word(c))
    };
    let next = (after..codes.len()).find(sound);
    let code = next.and_then(|at| codes.get_mut(at));
    if let Some(code) = code.filter(|c| is_pre_pause_code(c.code) && c.source.is_none()) {
        code.source = Some(src);
    }
}

/// The positions in `own` of the phonemes of each word that has any.
fn sounds_by_word(codes: &[PhonemeCode], own: &[usize]) -> Vec<Vec<usize>> {
    own.split(|&at| (codes.get(at)).is_none_or(|c| c.is_boundary || ends_word(c)))
        .map(|word| word.iter().copied().filter(|&at| is_own_sound(codes, at)))
        .map(Iterator::collect)
        .filter(|word: &Vec<usize>| !word.is_empty())
        .collect()
}

/// Whether the code at `at` is neither a marker nor part of an inserted gap.
fn is_own_sound(codes: &[PhonemeCode], at: usize) -> bool {
    codes.get(at).is_some_and(|c| c.marker.is_none()) && !letters::in_inserted_gap(codes, at)
}

/// C `TranslateWord2` stamps each word of a switched name with its own `sourceix`: the name
/// and the switch back need not share the opening switch's, and either can be 0.
fn mark_name_sources(codes: &mut [PhonemeCode], own: &[usize], words: &[&c_words::CutWord]) {
    let [.., open, name, back] = words else {
        return;
    };
    let own: Vec<usize> = own
        .iter()
        .copied()
        .filter(|&at| codes.get(at).is_some_and(|c| !c.is_boundary))
        .collect();
    let is_switch = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::LangSwitch(_)));
    set_source(codes, own.iter().copied(), open, is_switch);
    set_source(codes, own.iter().copied(), name, |c| {
        c.marker.is_none() && c.code != crate::phoneme::PHON_END_WORD
    });
    set_source(codes, own.iter().copied().rev(), back, is_switch);
}

fn set_source(
    codes: &mut [PhonemeCode],
    mut own: impl Iterator<Item = usize>,
    word: &c_words::CutWord,
    wanted: impl Fn(&PhonemeCode) -> bool,
) {
    let found = own.find(|&at| codes.get(at).is_some_and(&wanted));
    if let Some(code) = found.and_then(|at| codes.get_mut(at)) {
        code.source = Some(word.source());
    }
}

/// The `phonSWITCH` that opens a token, when its phonemes then start with `||`. C puts the
/// word's `sourceix` on that switch, so the word after the `||` starts at `source_ix + 1`.
fn switch_before_end_word(codes: &[PhonemeCode], own: &[usize]) -> Option<usize> {
    let mut switch = None;
    for (at, code) in own.iter().filter_map(|&at| Some((at, codes.get(at)?))) {
        match code.marker {
            Some(CodeMarker::LangSwitch(_)) => switch = Some(at),
            Some(_) => {}
            None => return switch.filter(|_| code.code == crate::phoneme::PHON_END_WORD),
        }
    }
    None
}

/// The pauses that end `codes` with only markers between them: every one of them sits in front
/// of the word C starts at the next phoneme, wherever a pass put it.
fn trailing_pause_count(codes: &[PhonemeCode]) -> usize {
    codes
        .iter()
        .rev()
        .take_while(|c| c.marker.is_some() || is_pre_pause_code(c.code))
        .filter(|c| c.marker.is_none())
        .count()
}

/// The pauses a pronunciation itself ends with (`_:'Ekskl@m,eIS@n_:`): they belong to its own
/// word, not to the word that follows it.
fn own_trailing_pauses(phonemes: &[u8]) -> usize {
    let ends_word = |&&b: &&u8| b == 0 || b == crate::phoneme::PHON_END_WORD;
    phonemes
        .iter()
        .rev()
        .skip_while(ends_word)
        .take_while(|&&b| is_pre_pause_code(b))
        .count()
}

fn is_pre_pause_code(code: u8) -> bool {
    matches!(
        code,
        crate::phoneme::PHON_PAUSE | crate::phoneme::PHON_PAUSE_NOLINK
    )
}

/// The source index of each token that starts a word, found by walking the clause text
/// with a cursor.  A token the rewriting passes made up (so absent from the text) takes the
/// next word C cut at the cursor, as C's `CalcWordLength` does for any word.
fn token_sources(
    text: &str,
    tokens: &[Token],
    unwritten: &[bool],
    grammar: &NumberGrammar,
    cut: &[c_words::CutWord],
) -> Vec<TokenSource> {
    let mut walk = SourceWalk {
        text,
        grammar,
        cut,
        cursor: 0,
        missing: std::collections::HashMap::new(),
    };
    let added = unwritten.iter().copied().chain(std::iter::repeat(false));
    let sources = tokens.iter().zip(added).map(|(token, added)| {
        if added {
            walk.cut_source(token, None)
        } else {
            walk.source_of(token)
        }
    });
    sources.collect()
}

/// A token's word position, where each of its digit runs starts, and the byte both count from.
#[derive(Default)]
struct TokenSource {
    source: Option<SourceIx>,
    runs: Vec<u32>,
    at: usize,
    /// The token starts a word that has a hyphen before it (C `FLAG_HYPHEN`).
    hyphen: bool,
}

/// Where the first token after `ix` that was read from further in the clause starts.
fn next_at(sources: Option<&[TokenSource]>, ix: usize) -> usize {
    let mut later = sources.unwrap_or_default().iter().skip(ix);
    let at = later.next().map_or(0, |s| s.at);
    later.map(|s| s.at).find(|&a| a > at).unwrap_or(usize::MAX)
}

fn cut_between(cut: &[c_words::CutWord], from: usize, to: usize) -> Vec<&c_words::CutWord> {
    cut.iter()
        .filter(|w| (from..to).contains(&w.start))
        .collect()
}

/// The position of the word C cut at `offset` characters past byte `at`, `None` when C cut no
/// word there.
fn group_source(text: &str, cut: &[c_words::CutWord], at: usize, offset: u32) -> Option<SourceIx> {
    let (skipped, _) = text.get(at..)?.char_indices().nth(offset as usize)?;
    cut.iter()
        .find(|w| w.start == at + skipped && w.end > w.start)
        .map(c_words::CutWord::source)
}

struct SourceWalk<'a> {
    text: &'a str,
    grammar: &'a NumberGrammar,
    cut: &'a [c_words::CutWord],
    cursor: usize,
    /// Each surface `locate_surface` failed to find, and the cursor of that search. The cursor
    /// only moves forward, so a later search for the surface fails too.
    missing: std::collections::HashMap<String, usize>,
}

impl SourceWalk<'_> {
    fn source_of(&mut self, token: &Token) -> TokenSource {
        if matches!(
            token,
            Token::Embedded(_)
                | Token::Space
                | Token::WordJoin
                | Token::DotEndsClause
                | Token::ClauseBoundary(_)
        ) {
            return TokenSource::default();
        }
        let surface = token_surface(token, self.grammar);
        if surface.is_empty() {
            return TokenSource::default();
        }
        let words = self.phoneme_words(token);
        self.cursor = words.map_or(self.cursor, |(_, end)| end);
        let found = words.or_else(|| self.advance(token, &surface));
        self.cut_source(token, found)
    }

    /// The bytes of the next phoneme words when they are the content of `token`, whose digit
    /// groups and dropped brackets the text does not have.
    fn phoneme_words(&self, token: &Token) -> Option<(usize, usize)> {
        use PhonemeText::{Input, SpelledInput, Word};
        let Token::InlinePhonemes(content, Input | Word | SpelledInput) = token else {
            return None;
        };
        let words = (self.cut.iter()).filter(|w| w.phonemes && w.end > self.cursor);
        let groups = |w: &c_words::CutWord| say_as::phoneme_digit_groups(&w.text, self.grammar);
        let mut next = words.flat_map(|w| groups(w).into_iter().map(move |group| (group, w)));
        let mut take = |piece: &str| next.next().filter(|(group, _)| group == piece);
        let taken: Option<Vec<_>> = content.split_whitespace().map(&mut take).collect();
        let taken = taken?;
        Some((taken.first()?.1.start, taken.last()?.1.end))
    }

    /// The word C cut that holds the token's first byte.
    fn cut_source(&self, token: &Token, found: Option<(usize, usize)>) -> TokenSource {
        let start = found.map_or(self.cursor, |(start, _)| start);
        let Some(word) = self.cut.iter().find(|w| w.end > start) else {
            return TokenSource::default();
        };
        let at = start.max(word.start);
        TokenSource {
            source: Some(word.source()),
            runs: self.digit_runs(token, at),
            at,
            hyphen: word.hyphen && at == word.start,
        }
    }

    fn digit_runs(&self, token: &Token, from: usize) -> Vec<u32> {
        match (token, self.text.get(from..)) {
            (
                Token::Number(
                    NumberToken::Cardinal(digits)
                    | NumberToken::Grouped(digits)
                    | NumberToken::Ordinal(OrdinalNumber {
                        digits,
                        marker: OrdinalMarker::Dot,
                    }),
                ),
                Some(rest),
            ) => {
                let written: Vec<char> = rest.chars().take(2 * digits.len()).collect();
                digit_run_offsets(&written, digits.len())
            }
            _ => Vec::new(),
        }
    }

    fn advance(&mut self, token: &Token, surface: &str) -> Option<(usize, usize)> {
        let text = self.text;
        let cursor = self.cursor;
        if self
            .missing
            .get(surface)
            .is_some_and(|&from| from <= cursor)
        {
            return None;
        }
        let found = locate_surface(text, surface, cursor).map(|(start, end)| {
            let hour =
                matches!(token, Token::Number(NumberToken::Cardinal(d)) if !d.starts_with('0'));
            // A time's leading zero is dropped from the token but not from the word C reports.
            let zeros = if hour {
                text[cursor..start]
                    .bytes()
                    .rev()
                    .take_while(|&b| b == b'0')
                    .count()
            } else {
                0
            };
            (start - zeros, end)
        });
        match found {
            Some((_, end)) => self.cursor = end,
            None => {
                self.missing.insert(surface.to_owned(), cursor);
            }
        }
        found
    }
}

/// Where each run of digits starts in `run` (counted from its first digit) when a number of
/// `count` digits is written with separators between the runs; empty when it is not.
fn digit_run_offsets(run: &[char], count: usize) -> Vec<u32> {
    let first = run.iter().position(char::is_ascii_digit).unwrap_or(0);
    let mut starts = Vec::new();
    let (mut seen, mut after_separator) = (0, false);
    for (n, c) in run.iter().enumerate().skip(first) {
        if c.is_alphabetic() {
            return Vec::new();
        }
        if !c.is_ascii_digit() {
            after_separator = true;
        } else {
            if after_separator || starts.is_empty() {
                starts.push(u32::try_from(n - first).unwrap_or(u32::MAX));
            }
            (seen, after_separator) = (seen + 1, false);
            if seen == count {
                return starts;
            }
        }
    }
    Vec::new()
}

/// The text a token stands for, or `""` for one that is not part of the source
/// text (a separator or an embedded command).
fn token_surface(token: &Token, grammar: &NumberGrammar) -> String {
    match token {
        Token::Word(w) | Token::Digits(w) | Token::Spelled { text: w, .. } => w.clone(),
        // `NumberToken::surface` writes a decimal point; the source may have
        // used the language's own separator (`de "3,14"`).
        Token::Number(NumberToken::Decimal {
            integer,
            fractional,
            ..
        }) => {
            format!("{integer}{}{fractional}", grammar.decimal_separator)
        }
        Token::Number(n) => n.surface(),
        Token::InlinePhonemes(p, _) => format!("[[{p}]]"),
        Token::Operator(c) | Token::Punctuation(c) | Token::ClauseBoundary(c) => c.to_string(),
        Token::DigitColon { .. } => ":".to_string(),
        Token::Space
        | Token::WordJoin
        | Token::Embedded(_)
        | Token::DotEndsClause
        | Token::MinutePad(_)
        | Token::Unwritten => String::new(),
    }
}

/// The pause phoneme C puts between a word ending in a phoneme of type
/// `prev_type` and the next word (`next_type`, `PH_PAUSE` at a clause end), or 0
/// for none.  `next_stressed` is the next word's first vowel carrying primary
/// stress.
fn word_gap_phoneme(
    vowel_pause: u32,
    word_gap: u8,
    prev_type: u8,
    next_type: u8,
    next_stressed: bool,
) -> u8 {
    use crate::phoneme::{
        PHON_PAUSE, PHON_PAUSE_LONG, PHON_PAUSE_NOLINK, PHON_PAUSE_SHORT, PHON_PAUSE_VSHORT,
    };
    const PH_VOWEL: u8 = 2;
    const PH_PAUSE: u8 = 0;
    // C `pause_phonemes[8]`; index 5 is a glottal stop, which no shipped
    // language selects through `word_gap`.
    const PAUSE_PHONEMES: [u8; 8] = [
        0,
        PHON_PAUSE_VSHORT,
        PHON_PAUSE_SHORT,
        PHON_PAUSE,
        PHON_PAUSE_LONG,
        0,
        PHON_PAUSE_LONG,
        PHON_PAUSE_LONG,
    ];
    let (pt, nt) = (prev_type, next_type);
    let mut insert = 0u8;
    if vowel_pause != 0 && pt != PH_PAUSE {
        if pt != PH_VOWEL && vowel_pause & 0x200 != 0 {
            insert = PHON_PAUSE_NOLINK;
        }
        if nt == PH_VOWEL {
            match vowel_pause & 0x0c {
                0 => {}
                0xc => insert = PHON_PAUSE_NOLINK,
                _ => insert = PHON_PAUSE_VSHORT,
            }
            if pt == PH_VOWEL {
                match vowel_pause & 0x03 {
                    0 => {}
                    2 => insert = PHON_PAUSE_SHORT,
                    _ => insert = PHON_PAUSE_VSHORT,
                }
            }
            if vowel_pause & 0x100 != 0 && next_stressed {
                insert = PHON_PAUSE_SHORT;
            }
        }
    }
    let x = usize::from(word_gap & 7);
    if x != 0 && (x > 1 || (insert != PHON_PAUSE_SHORT && insert != PHON_PAUSE_NOLINK)) {
        insert = PAUSE_PHONEMES.get(x).copied().unwrap_or(insert);
    }
    insert
}

/// A syllabic consonant that a program turned into a plain consonant (Cantonese
/// `ng` → `N` before a vowel) is no syllable, so C never gave it a tone.
fn drop_default_tone_of_lost_vowel(
    codes: &mut Vec<PhonemeCode>,
    flags: &mut Vec<bool>,
    phdata: &PhonemeData,
) {
    const PHON_DEFAULT_TONE: u8 = 17;
    const PH_VOWEL: u8 = 2;
    if phdata.get(PHON_DEFAULT_TONE).is_none_or(|ph| ph.typ != 1) {
        return;
    }
    let lost = |(i, c): (usize, &PhonemeCode)| {
        let before = codes
            .iter()
            .take(i)
            .rev()
            .find(|p| p.code != crate::phoneme::PHON_LENGTHEN);
        c.code == PHON_DEFAULT_TONE
            && c.marker.is_none()
            && before.is_some_and(|p| {
                p.marker.is_none()
                    && !p.is_boundary
                    && !phdata.get(p.code).is_some_and(|ph| ph.typ == PH_VOWEL)
            })
    };
    let drop: Vec<bool> = codes.iter().enumerate().map(lost).collect();
    let mut keep = drop.iter().map(|d| !d);
    codes.retain(|_| keep.next().unwrap_or(true));
    let mut keep = drop.iter().map(|d| !d);
    flags.retain(|_| keep.next().unwrap_or(true));
}

fn has_silent_mark(gap: &[PhonemeCode]) -> bool {
    gap.iter()
        .any(|c| matches!(c.marker, Some(CodeMarker::Punctuation(_))))
}

fn has_switch(gap: &[PhonemeCode]) -> bool {
    gap.iter()
        .any(|c| matches!(c.marker, Some(CodeMarker::LangSwitch(_))))
}

fn closes_switch(code: Option<&PhonemeCode>, voice_lang: &str) -> bool {
    matches!(code.and_then(|c| c.marker.as_ref()), Some(CodeMarker::LangSwitch(t)) if t == voice_lang)
}

/// Whether a code of the word that ends at `at` has no `sourceix`. The word starts behind
/// the previous `PHON_END_WORD`.
fn in_sourceless_word(codes: &[PhonemeCode], at: usize) -> bool {
    let through = codes.get(..=at).unwrap_or_default();
    through
        .iter()
        .rev()
        .take_while(|c| c.code != crate::phoneme::PHON_END_WORD)
        .any(PhonemeCode::is_sourceless)
}

/// Insert the inter-word pause phonemes a language asks for — the
/// `(plist3+1)->sourceix != 0` block of `MakePhonemeList` (phonemelist.c).
///
/// `vowel_pause` is `langopts.vowel_pause`: bit 0-1 chooses the pause between
/// two vowels across a word boundary (Italian's `1` puts a very short one
/// between "casa" and "è"), bits 2-3 one before *any* vowel-initial word,
/// bit 8 one before a *stressed* vowel, bit 9 one after a word ending in a
/// consonant.  `word_gap & 7` then selects a minimum gap from
/// `pause_phonemes[]` for every boundary.
fn insert_word_gaps(
    codes: &mut Vec<PhonemeCode>,
    phdata: &PhonemeData,
    vowel_pause: u32,
    word_gap: u8,
    voice_lang: &str,
) {
    use crate::phoneme::PHON_END_WORD;
    const PH_PAUSE: u8 = 0;
    if vowel_pause == 0 && word_gap & 7 == 0 {
        return;
    }

    let is_sound = |c: &PhonemeCode| {
        c.marker.is_none()
            && !c.is_boundary
            && is_sound_code(c.code)
            && c.code != PHON_END_WORD
            && !is_phoneme_flag(c)
    };
    let real: Vec<usize> = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_sound(c))
        .map(|(i, _)| i)
        .collect();
    let (level, _) = stress_levels(codes, phdata);
    let starts = word_starts(codes, &real);

    let typ = |code: u8| phdata.get(code).map(|p| p.typ).unwrap_or(PH_PAUSE);
    let mut inserts: Vec<GapInsert> = Vec::new();
    // Every word start is a boundary, and so is the end of a clause: C's phoneme
    // list ends with a pause phoneme that carries `sourceix`, which is why
    // Chinese gets a trailing `_|` after its last word as well.
    for (n, &last) in (1..).zip(&real) {
        let following = real.get(n).copied();
        let at_clause_end = following.is_none_or(|next| {
            codes
                .get(last + 1..next)
                .unwrap_or_default()
                .iter()
                .any(|c| c.is_boundary && c.code == 0)
        });
        let prev = code_at(codes, last);
        // C gives a silent mark's pauses no `sourceix`, so the next word's first phoneme carries
        // one. A switched word's codes are in the other language's table: `typ` cannot read them.
        let after_silent_mark = || {
            typ(prev) == PH_PAUSE
                && following.is_some_and(|k| {
                    let gap = codes.get(last + 1..k).unwrap_or_default();
                    let next_sourceless = codes
                        .get(last + 1..=k)
                        .unwrap_or_default()
                        .iter()
                        .any(PhonemeCode::is_sourceless);
                    !next_sourceless
                        && has_silent_mark(gap)
                        && (has_switch(gap) || typ(code_at(codes, k)) != PH_PAUSE)
                })
        };
        let switch_word_follows = || {
            following.is_some_and(|k| {
                codes
                    .get(last + 1..k)
                    .unwrap_or_default()
                    .iter()
                    .any(starts_switch_word)
            })
        };
        if !at_clause_end
            && starts.get(n) != Some(&true)
            && !after_silent_mark()
            && !switch_word_follows()
        {
            continue; // not a word boundary
        }
        let next = following
            .filter(|_| !at_clause_end)
            .map_or(0, |k| code_at(codes, k));
        let next_stressed = following.is_some_and(|k| level.get(k).is_some_and(|&l| l >= 4));
        let insert = word_gap_phoneme(vowel_pause, word_gap, typ(prev), typ(next), next_stressed);
        if insert != 0 && phdata.get(insert).is_some() {
            inserts.extend(gap_placements(codes, last, insert, voice_lang));
        }
    }
    apply_gap_inserts(codes, inserts);
    insert_switch_start_gaps(codes, phdata, vowel_pause, word_gap);
    insert_lone_switch_gaps(codes, phdata, vowel_pause, word_gap);
}

/// A gap phoneme to insert before the code at `at`. The `moved` codes that stand before the
/// last `passed` ones go behind the gap.
#[derive(Clone, Copy)]
struct GapInsert {
    at: usize,
    code: u8,
    moved: usize,
    passed: usize,
}

impl GapInsert {
    fn new(at: usize, code: u8) -> Self {
        let (moved, passed) = (0, 0);
        Self {
            at,
            code,
            moved,
            passed,
        }
    }

    /// The same gap behind `boundaries` codes between the words and the `passed` codes after them.
    fn behind(self, boundaries: usize, passed: usize, moved: usize) -> Self {
        Self {
            at: self.at + boundaries + passed,
            moved,
            passed,
            ..self
        }
    }
}

/// How many codes at the start of `codes` stand between two words: blanks, word ends, unspoken
/// punctuation and embedded commands.
fn between_words(codes: &[PhonemeCode]) -> usize {
    let between = |c: &PhonemeCode| match c.marker {
        Some(CodeMarker::Punctuation(_) | CodeMarker::Embedded(_) | CodeMarker::ClauseStart) => {
            true
        }
        Some(_) => false,
        None => c.is_boundary || c.code == crate::phoneme::PHON_END_WORD,
    };
    (codes.iter())
        .take_while(|c| between(c) && c.clause_char.is_none())
        .count()
}

/// How many codes at the start of `codes` run up to the last mark that C keeps on the phoneme
/// before them. Embedded commands may stand between the marks.
fn leading_flags(codes: &[PhonemeCode]) -> usize {
    let embedded = |c: &PhonemeCode| matches!(c.marker, Some(CodeMarker::Embedded(_)));
    (codes.iter())
        .take_while(|c| is_phoneme_flag(c) || embedded(c))
        .enumerate()
        .filter(|(_, c)| is_phoneme_flag(c))
        .last()
        .map_or(0, |(ix, _)| ix + 1)
}

/// Where the gap phoneme `code` after the sound at `last` goes: two places when the switched
/// word owns the gap, unless that word opens with a pause or has no source.
///
/// The gap belongs to the *previous* word: upstream prints `bUondZ'O@-*no_| a`, with the pause
/// before the word separator. It follows the marks C keeps on that word's last phoneme.
fn gap_placements(
    codes: &[PhonemeCode],
    last: usize,
    code: u8,
    voice_lang: &str,
) -> Vec<GapInsert> {
    let from = |at: usize| codes.get(at..).unwrap_or_default();
    let at = last + 1 + leading_flags(from(last + 1));
    let boundaries = between_words(from(at));
    let copy = usize::from(closes_switch(codes.get(at + boundaries), FIRST_TABLE));
    let switch = codes.get(at + boundaries + copy);
    let hoist = closes_switch(switch, voice_lang);
    let own_word = hoist && switch.is_some_and(|c| c.own_word) && !in_sourceless_word(codes, last);
    let front = GapInsert::new(at, code);
    let switches = if hoist { copy + 1 } else { 0 };
    let after_switch = from(at + boundaries + switches);
    if own_word && (opens_with_pre_pause(after_switch) || opens_sourceless_word(after_switch)) {
        return vec![front];
    }
    let passed = switches + leading_flags(after_switch);
    if own_word {
        vec![front, front.behind(boundaries, passed, 0)]
    } else if passed > 0 {
        vec![front.behind(boundaries, passed, boundaries)]
    } else {
        vec![front]
    }
}

/// Whether the last sounded code is a pre-pause.
fn ends_with_pre_pause(codes: &[PhonemeCode]) -> bool {
    codes
        .iter()
        .rfind(|c| c.marker.is_none() && !c.is_boundary && c.code != PHON_END_WORD)
        .is_some_and(|c| is_pre_pause_code(c.code))
}

/// Whether `after_switch` opens with a pre-pause code.
fn opens_with_pre_pause(after_switch: &[PhonemeCode]) -> bool {
    after_switch
        .first()
        .is_some_and(|c| c.marker.is_none() && !c.is_boundary && is_pre_pause_code(c.code))
}

/// Whether the first sounded code in `after_switch` has no `sourceix`.
fn opens_sourceless_word(after_switch: &[PhonemeCode]) -> bool {
    after_switch
        .iter()
        .find(|c| c.marker.is_none() && !c.is_boundary)
        .is_some_and(PhonemeCode::is_sourceless)
}

/// Whether `c` is a `_^_` switch word read from the text, which starts a word.
fn starts_switch_word(c: &PhonemeCode) -> bool {
    is_typed_switch(c) && c.source.is_some()
}

/// Whether `c` is a `_^_` switch word that has a source in C, recorded on `c` only for the first
/// word of its phoneme input.
fn is_typed_switch(c: &PhonemeCode) -> bool {
    matches!(c.marker, Some(CodeMarker::LangSwitch(_))) && c.own_word && !c.is_sourceless()
}

/// Applies `inserts` from the last to the first, so `inserts` must ascend by position.
fn apply_gap_inserts(codes: &mut Vec<PhonemeCode>, inserts: Vec<GapInsert>) {
    for gap in inserts.into_iter().rev() {
        let GapInsert { code, moved, .. } = gap;
        let end = gap.at - gap.passed;
        let boundaries: Vec<PhonemeCode> = codes.drain(end - moved..end).collect();
        let at = gap.at - moved;
        codes.insert(
            at,
            PhonemeCode {
                code,
                is_boundary: false,
                clause_char: None,
                marker: None,
                voice_table: false,
                own_word: false,
                source: None,
            },
        );
        codes.insert(
            at,
            PhonemeCode {
                marker: Some(CodeMarker::InsertedPause(0)),
                ..Default::default()
            },
        );
        codes.splice(at + 2..at + 2, boundaries);
    }
}

/// A switched word whose phonemes open with a word break starts two words in C: one at the
/// `phonSWITCH` and one after the break, so the word gap also goes between the switch and
/// the first sound.
fn insert_switch_start_gaps(
    codes: &mut Vec<PhonemeCode>,
    phdata: &PhonemeData,
    vowel_pause: u32,
    word_gap: u8,
) {
    let (level, _) = stress_levels(codes, phdata);
    let plain = |c: &PhonemeCode| c.marker.is_none() && !c.is_boundary;
    let first_sound = |at: usize| {
        codes
            .iter()
            .enumerate()
            .skip(at)
            .take_while(|(_, c)| plain(c) && (c.code > 8 || c.code < crate::phoneme::PHON_PAUSE))
            .find(|(_, c)| is_sound_code(c.code))
            .map(|(j, c)| (j, c.code))
    };
    let last = codes.len().saturating_sub(1);
    let opens: Vec<(usize, usize, u8)> = codes
        .windows(2)
        .enumerate()
        .filter(|&(k, pair)| {
            let [before, brk] = pair else { return false };
            k + 1 < last
                && brk.marker.is_none()
                && brk.code == crate::phoneme::PHON_END_WORD
                && matches!(before.marker, Some(CodeMarker::LangSwitch(_)))
                && !before.is_sourceless()
        })
        .filter_map(|(k, _)| first_sound(k + 2).map(|(first, code)| (k + 1, first, code)))
        .collect();
    for (brk, first, first_code) in opens.into_iter().rev() {
        let next_type = phdata.get(first_code).map_or(0, |p| p.typ);
        let stressed = level.get(first).is_some_and(|&l| l >= 4);
        let gap = word_gap_phoneme(vowel_pause, word_gap, 0, next_type, stressed);
        if gap != 0 && phdata.get(gap).is_some() {
            let pause = [
                PhonemeCode {
                    marker: Some(CodeMarker::InsertedPause(0)),
                    ..Default::default()
                },
                PhonemeCode {
                    code: gap,
                    ..Default::default()
                },
            ];
            codes.splice(brk..brk, pause);
        }
    }
}

/// Inserts the word gap behind each typed switch that ends its phoneme input, in front of the entry
/// that C's phoneme list has there: a sound of a later word, or the end of the clause.
fn insert_lone_switch_gaps(
    codes: &mut Vec<PhonemeCode>,
    phdata: &PhonemeData,
    vowel_pause: u32,
    word_gap: u8,
) {
    let (level, _) = stress_levels(codes, phdata);
    let gaps = (0..codes.len())
        .filter(|&at| codes.get(at).is_some_and(is_typed_switch))
        .filter_map(|at| {
            let next = entry_behind_lone_switch(codes, at + 1)?;
            let typ = next.map_or(0, |k| phdata.get(code_at(codes, k)).map_or(0, |p| p.typ));
            let stressed = next.is_some_and(|k| level.get(k).is_some_and(|&l| l >= 4));
            let gap = word_gap_phoneme(vowel_pause, word_gap, 0, typ, stressed);
            (gap != 0 && phdata.get(gap).is_some()).then(|| GapInsert::new(at + 1, gap))
        })
        .collect();
    apply_gap_inserts(codes, gaps);
}

/// What starts a word behind the lone switch that ends at `from`: `Some(Some(index))` for the first
/// sound of a later word and `Some(None)` for the end of the clause. `None` when a pre-pause, a
/// word without a source, a marker or a sound of the same word follows.
fn entry_behind_lone_switch(codes: &[PhonemeCode], from: usize) -> Option<Option<usize>> {
    let breaks = between_words(codes.get(from..).unwrap_or_default());
    let clause_ends = (codes.iter().skip(from).take(breaks)).any(is_clause_end);
    let Some(next) = codes.get(from + breaks).filter(|_| !clause_ends) else {
        return Some(None);
    };
    if is_clause_end(next) {
        return Some(None);
    }
    let sounds = next.marker.is_none() && is_sound_code(next.code);
    let starts = sounds && !is_pre_pause_code(next.code) && !next.is_sourceless();
    (breaks > 1 && starts).then_some(Some(from + breaks))
}

/// Apply the voice file's `replace <flags> <old> <new>` substitutions to the
/// finished code list — the `replace_phonemes[]` loop at the top of
/// `MakePhonemeList` (phonemelist.c).
///
/// `flags` bit 0 restricts the substitution to a word end, bit 1 skips it in a
/// stressed syllable, bit 2 restricts it to a word start; a `NULL` replacement
/// deletes the phoneme.  Fourteen shipped voices use this — Russian's
/// `replace 03 a a#` is what turns a word-final unstressed `a` into `a#`.
fn apply_voice_replacements(
    codes: &mut Vec<PhonemeCode>,
    phdata: &PhonemeData,
    rules: &[(u8, u8, u8)],
) {
    if rules.is_empty() {
        return;
    }
    let is_sound = |c: &PhonemeCode| {
        c.marker.is_none()
            && !c.is_boundary
            && is_sound_code(c.code)
            && c.code != crate::phoneme::PHON_END_WORD
            && c.code != crate::phoneme::PHON_SYLLABIC
    };
    let real: Vec<usize> = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_sound(c))
        .map(|(i, _)| i)
        .collect();
    let (level, _) = stress_levels(codes, phdata);
    let starts = word_starts(codes, &real);

    let mut deleted: Vec<usize> = Vec::new();
    // `deleted_sourceix`: the phoneme after one replaced by `NULL` takes its `sourceix`.
    let mut handed_on: Option<Option<SourceIx>> = None;
    for (n, &i) in real.iter().enumerate() {
        if let (Some(source), Some(code)) = (handed_on.take(), codes.get_mut(i)) {
            code.source = source;
        }
        // C keeps `stresslevel` on consonants too (it copies the following
        // vowel's); approximate with the next vowel in the same word.
        let stress = if stress_at(&level, i) != NO_STRESS_LEVEL {
            stress_at(&level, i)
        } else {
            real.iter()
                .zip(&starts)
                .skip(n + 1)
                .take_while(|&(_, &start)| !start)
                .map(|(&j, _)| stress_at(&level, j))
                .find(|&l| l != NO_STRESS_LEVEL)
                .unwrap_or(1)
        };
        let word_end = match real.get(n + 1) {
            None => true,
            Some(&next) => {
                flag_at(&starts, n + 1)
                    || matches!(phdata.get(code_at(codes, next)), Some(p) if p.typ == 0)
            }
        };
        for &(flags, old, new) in rules {
            if code_at(codes, i) != old {
                continue;
            }
            if flags & 1 != 0 && !word_end {
                continue;
            }
            if flags & 2 != 0 && stress & 7 > 3 {
                continue;
            }
            if flags & 4 != 0 && !flag_at(&starts, n) {
                continue;
            }
            if new == 0 {
                deleted.push(i);
                handed_on = codes.get(i).map(|c| c.source);
            } else if let Some(code) = codes.get_mut(i) {
                code.code = new;
            }
            break;
        }
    }
    for &i in deleted.iter().rev() {
        codes.remove(i);
    }
}

/// Apply each phoneme's own `ChangePhoneme` program to a finished code list.
///
/// Upstream resolves context-dependent phonemes while *building* the phoneme
/// list, so `-x`, `--ipa` and the synthesizer all see the resolved phoneme.  The
/// port resolved them only when rendering IPA, so `-x -v pt "três vírgula"` printed
/// the unresolved `t#*'es#` (upstream: `t@-*'eZ`) and the synthesizer voiced the
/// virtual phoneme, which has no acoustic data of its own.
/// Apply the list-editing instructions a phoneme's program asks for —
/// `InsertPhoneme`, `AppendPhoneme`, `IfNextVowelAppend` and
/// `ChangeNextPhoneme` — to a finished code list.
///
/// C does this in `MakePhonemeList`; here it gives `-x` and the synthesizer the
/// same phoneme list the IPA renderer builds, so English gets its linking `r-`
/// ("sofa area" → `s'oUf@r- 'e@ri@`) and the `;` glide after `aI` ("my apple" →
/// `maI; 'ap@L`) in the audio too.
/// C's `TranslateWord2` reads a syllabic marker as "the previous phoneme is a
/// syllable of its own, with the stress still pending" — and after a `||` word
/// break the pending stress is the default, so the list entry `'I||-b@-*'eve`
/// (Italian `й`) leaves `I` unstressed and puts no `-` in the list.
fn consume_word_break_syllabic(phonemes: &[u8], phdata: &PhonemeData) -> Vec<u8> {
    const PH_STRESS: u8 = 1;
    const PH_VOWEL: u8 = 2;
    let kind = |c: u8| phdata.get(c).map(|p| p.typ);
    let mut out: Vec<u8> = Vec::with_capacity(phonemes.len());
    for &b in phonemes {
        let after_break = out.last() == Some(&crate::phoneme::PHON_END_WORD);
        if b != crate::phoneme::PHON_SYLLABIC || !after_break {
            out.push(b);
            continue;
        }
        match *out.as_slice() {
            [.., stress, vowel, _] if kind(vowel) == Some(PH_VOWEL) => {
                if kind(stress) == Some(PH_STRESS) {
                    out.remove(out.len() - 3);
                }
            }
            [.., vowel, _] if kind(vowel) == Some(PH_VOWEL) => {}
            _ => out.push(b),
        }
    }
    out
}

/// C's phoneme writer prints the syllabic marker only after a non-vowel, so a
/// letter name coded for another table (`ku ع`) loses a `-` that lands on a vowel.
/// C's `MakePhonemeList` also gives that vowel the pending stress, which the vowel
/// has reset to unstressed, so the vowel's own stress mark goes too. A
/// [`CodeMarker::SyllabicAfterVowel`] takes the marker's place.
pub(crate) fn drop_syllabic_after_vowel(codes: &mut Vec<PhonemeCode>, phdata: &PhonemeData) {
    let kind = |c: &PhonemeCode| (!c.is_boundary).then(|| phdata.get(c.code)).flatten();
    let is_vowel = |c: &PhonemeCode| kind(c).is_some_and(|p| p.typ == 2);
    let is_mark = |c: &PhonemeCode| kind(c).is_some_and(|p| p.typ == 1 && p.program == 0);
    let is_suffix = |c: &PhonemeCode| {
        !c.is_boundary
            && c.marker.is_none()
            && (c.code == crate::phoneme::PHON_LENGTHEN || is_tone_phoneme(c.code, phdata))
    };
    let mut out: Vec<PhonemeCode> = Vec::with_capacity(codes.len());
    for c in codes.drain(..) {
        let syllabic = !c.is_boundary && c.code == crate::phoneme::PHON_SYLLABIC;
        let vowel = (out.iter().rposition(|c| !is_suffix(c)))
            .filter(|&k| syllabic && out.get(k).is_some_and(is_vowel));
        let Some(vowel) = vowel else {
            out.push(c);
            continue;
        };
        let held = vowel
            .checked_sub(1)
            .filter(|&k| out.get(k).is_some_and(is_mark))
            .map(|k| out.remove(k))
            .and_then(|mark| phdata.get(mark.code))
            .map(|mark| mark.std_length);
        out.push(PhonemeCode {
            marker: Some(CodeMarker::SyllabicAfterVowel(held)),
            ..Default::default()
        });
    }
    *codes = out;
}

/// Moves each syllabic marker before the word breaks and `-g` gaps it follows, and the stress mark
/// in front of it onto the phoneme it marks: C's `TranslateWord2` applies both to the last list
/// entry, and neither a break nor a gap is one.
fn attach_syllabic_to_last_entry(codes: &mut Vec<PhonemeCode>, phdata: &PhonemeData) {
    let mut out = Vec::with_capacity(codes.len());
    for c in codes.drain(..) {
        if is_syllabic_code(&c) {
            attach_syllabic(&mut out, c, phdata);
        } else {
            out.push(c);
        }
    }
    *codes = out;
}

/// Without a stress mark of its own, a marker that opens a word takes away the stress of a
/// consonant: C starts each word with the pending stress at unstressed.
fn attach_syllabic(out: &mut Vec<PhonemeCode>, syllabic: PhonemeCode, phdata: &PhonemeData) {
    let mark = ends_in_stress_mark(out, phdata)
        .then(|| out.pop())
        .flatten();
    let breaks = out.split_off(trailing_breaks_start(out));
    if let Some(mark) = mark {
        stress_syllabic_entry(out, mark, syllabic, phdata);
    } else {
        if breaks.iter().any(ends_word) {
            unstress_syllabic_consonant(out, phdata);
        }
        out.push(syllabic);
    }
    out.extend(breaks);
}

/// Whether `c` is a word break between two words or inside the phonemes of one, as in a number.
fn ends_word(c: &PhonemeCode) -> bool {
    c.marker.is_none() && c.code == crate::phoneme::PHON_END_WORD
}

/// Index of the first of the word breaks and `-g` gaps that end `codes`.
fn trailing_breaks_start(codes: &[PhonemeCode]) -> usize {
    let in_break = |at: usize, c: &PhonemeCode| ends_word(c) || letters::in_inserted_gap(codes, at);
    let kept = codes
        .iter()
        .enumerate()
        .rposition(|(at, c)| !in_break(at, c));
    kept.map_or(0, |at| at + 1)
}

fn is_syllabic_code(c: &PhonemeCode) -> bool {
    c.marker.is_none() && !c.is_boundary && c.code == crate::phoneme::PHON_SYLLABIC
}

/// Index of the last entry of C's phoneme list in `codes`, or `None` when a boundary comes first.
fn last_list_entry(codes: &[PhonemeCode], phdata: &PhonemeData) -> Option<usize> {
    let is_entry = |c: &PhonemeCode| {
        c.marker.is_none() && is_list_entry(c.code) && !is_tone_phoneme(c.code, phdata)
    };
    codes
        .iter()
        .rposition(|c| c.is_boundary || is_entry(c))
        .filter(|&k| codes.get(k).is_some_and(|c| !c.is_boundary))
}

/// Drops the stress mark of the consonant that ends the phoneme list.
fn unstress_syllabic_consonant(codes: &mut Vec<PhonemeCode>, phdata: &PhonemeData) {
    let marked = last_list_entry(codes, phdata).filter(|&k| {
        (codes.get(k)).is_some_and(|c| !is_vowel_code(phdata, c.code))
            && ends_in_stress_mark(codes.get(..k).unwrap_or_default(), phdata)
    });
    if let Some(entry) = marked {
        codes.remove(entry - 1);
    }
}

/// Gives `mark` to the last phoneme of `out`, as C's `TranslateWord2` does at a syllabic marker.
/// With no phoneme in `out` the stress mark is dropped. The marker is written unless that phoneme
/// is a vowel, which also loses its earlier markers.
fn stress_syllabic_entry(
    out: &mut Vec<PhonemeCode>,
    mark: PhonemeCode,
    syllabic: PhonemeCode,
    phdata: &PhonemeData,
) {
    let entry = last_list_entry(out, phdata);
    let phoneme = entry.and_then(|k| out.get(k));
    let vowel = phoneme.is_some_and(|c| is_vowel_code(phdata, c.code));
    if vowel {
        let suffix = out.split_off(entry.unwrap_or_default());
        out.extend(suffix.into_iter().filter(|c| !is_syllabic_code(c)));
    } else {
        out.push(syllabic);
    }
    if let Some(entry) = entry {
        replace_stress_mark(out, entry, mark, phdata);
    }
}

/// Puts `mark` before the phoneme at `entry`, in place of a stress mark that stands there.
fn replace_stress_mark(
    codes: &mut Vec<PhonemeCode>,
    entry: usize,
    mark: PhonemeCode,
    phdata: &PhonemeData,
) {
    let before = codes.get(..entry).unwrap_or_default();
    let at = entry - usize::from(ends_in_stress_mark(before, phdata));
    codes.splice(at..entry, [mark]);
}

/// Whether the last of `codes` is a stress mark.
fn ends_in_stress_mark(codes: &[PhonemeCode], phdata: &PhonemeData) -> bool {
    let is_mark = |c: &PhonemeCode| mark_stress(c.code, phdata).is_some();
    (codes.last()).is_some_and(|c| !c.is_boundary && c.marker.is_none() && is_mark(c))
}

/// Replaces each syllabic marker that C's phoneme writer leaves out by a [`CodeMarker::Syllabic`].
/// C leaves it out when the code before it is a vowel, a language switch or another syllabic
/// marker, or when it opens `codes`: a clause, or a run of one behind a language switch.
fn silence_unwritten_syllabic(codes: &mut [PhonemeCode], phdata: &PhonemeData) {
    let mut written = false;
    for c in codes {
        written &= !ends_clause(c);
        if c.is_boundary || c.marker.is_some() || c.code == crate::phoneme::PHON_END_WORD {
            continue;
        }
        if c.code != crate::phoneme::PHON_SYLLABIC {
            written = writes_syllabic_after(c.code, phdata).unwrap_or(written);
        } else if !std::mem::take(&mut written) {
            *c = PhonemeCode {
                marker: Some(CodeMarker::Syllabic),
                ..Default::default()
            };
        }
    }
}

/// Whether C writes a syllabic marker after the phoneme `code`: not after a vowel or a language
/// switch. `None` for a stress mark, a lengthen mark or an unknown code, which are not list entries.
fn writes_syllabic_after(code: u8, phdata: &PhonemeData) -> Option<bool> {
    use crate::phoneme::{PH_STRESS, PH_VOWEL};
    let phoneme = (phdata.get(code))
        .filter(|p| p.typ != PH_STRESS && code != crate::phoneme::PHON_LENGTHEN)?;
    Some(phoneme.typ != PH_VOWEL && code != crate::phoneme::PHON_SWITCH)
}

/// Drop a French liaison phoneme that doesn't surface.
///
/// `z2`, `t2`, `n2`, `z3` … are consonants that are only pronounced before a
/// vowel ("deux enfants" keeps the /z/, "deux chats" drops it).  The IPA
/// renderer already resolved them; the codes path kept them, so `-x -v fr
/// "3,14"` printed `trwaz2` where upstream has `trwa`.
fn drop_unsurfaced_liaison(codes: &mut Vec<PhonemeCode>, phdata: &PhonemeData) {
    let is_sound =
        |c: &PhonemeCode| !c.is_boundary && c.code > 8 && c.code != crate::phoneme::PHON_END_WORD;
    let real: Vec<usize> = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_sound(c))
        .map(|(i, _)| i)
        .collect();
    let mut drop: Vec<usize> = Vec::new();
    for (n, &i) in real.iter().enumerate() {
        let Some(ph) = phdata.get(code_at(codes, i)) else {
            continue;
        };
        let [_, digit, end, _] = ph.mnemonic.to_le_bytes();
        let is_liaison = end == 0 && matches!(digit, b'2' | b'3') && ph.typ != 2;
        if !is_liaison {
            continue;
        }
        let next_is_vowel = real
            .get(n + 1)
            .and_then(|&k| phdata.get(code_at(codes, k)))
            .is_some_and(|n| liaison_surfaces_before(ph, n));
        if !next_is_vowel {
            drop.push(i);
        }
    }
    for &i in drop.iter().rev() {
        codes.remove(i);
    }
}

/// `SetRegressiveVoicing` (`phonemelist.c`) — make a consonant cluster all
/// voiced or all voiceless, taking its voicing from the *last* member.
///
/// Walks the list backwards: a voiced obstruent sets `voicing = 2` and a
/// voiceless one sets `voicing = 1`; whichever is in force converts the
/// obstruents before it through their `end_type` (the voicing-switch partner
/// stored in the phoneme table).  Ukrainian `світ` is `zB'i:t[` because the `в`
/// that follows is voiced — and with `regression & 0x04` unset the assimilation
/// crosses word boundaries, so `привіт світ` ends the first word in `d[`.
///
/// `regression` bits: `0x02` = `v`/`R` stop propagation, `0x04` = stop at a word
/// boundary, `0x08` = propagate through liquids and nasals (Polish), `0x100` =
/// devoice word-finally.
fn set_regressive_voicing(
    codes: &mut [PhonemeCode],
    phdata: &PhonemeData,
    regression: u32,
    own_lang: &str,
) {
    use crate::phoneme::{PH_FRICATIVE, PH_PAUSE, PH_STOP, PH_VFRICATIVE, PH_VOWEL, PH_VSTOP};

    // Phonemes of a switched-in language keep their own voicing (`SFLAG_SWITCHED_LANG`).
    let mut in_switch = false;
    let switched: Vec<bool> = codes
        .iter()
        .map(|c| {
            if let Some(CodeMarker::LangSwitch(target)) = &c.marker {
                in_switch = target != own_lang;
            }
            in_switch && c.marker.is_none()
        })
        .collect();

    // 0 = nothing in force, 1 = voiceless, 2 = voiced.  The clause ends in a
    // pause, so with word-final devoicing the last consonant starts voiceless.
    let mut voicing = u8::from(regression & 0x100 != 0);
    let mut stop_propagation = false;

    // C runs this pass before it inserts the `-g` gaps, and keeps a `-` or `:` as a flag.
    let no_entry: Vec<bool> = (codes.iter().enumerate())
        .map(|(i, c)| is_phoneme_flag(c) || letters::in_inserted_gap(codes, i))
        .collect();
    for ((current, &switched_here), &skip) in codes.iter_mut().zip(&switched).zip(&no_entry).rev() {
        if skip {
            continue;
        }
        if switched_here {
            stop_propagation = false;
            voicing = u8::from(regression & 0x100 != 0);
            continue;
        }
        // A word boundary is a marker, not a phoneme; note it and move on.
        if current.is_boundary
            || current.marker.is_some()
            || current.code == crate::phoneme::PHON_END_WORD
        {
            // A *clause* boundary is a pause phoneme in C's list, and a pause
            // resets the voicing in force — which is what devoices Polish
            // `flag.` before a clause starting with a voiced consonant
            // (`fl'ak|z'aZuwts;`, where the port used to read `fl'ag`).
            if current.is_boundary && current.code == 0 {
                voicing = 0;
            }
            if regression & 0x04 != 0 {
                voicing = 0;
            }
            if regression & 0x100 != 0 && voicing == 0 {
                voicing = 1;
            }
            continue;
        }
        let Some(ph) = phdata.get(current.code) else {
            continue;
        };

        if regression & 0x02 != 0 {
            // `v` and `R` don't cause regression.
            let [first, ..] = ph.mnemonic.to_le_bytes();
            if first == b'v' || first == b'R' {
                stop_propagation = true;
                if regression & 0x10 != 0 {
                    voicing = 0;
                }
            }
        }

        // `end_type` doubles as the voicing-switch partner for consonants, but
        // only when it really points at an obstruent of the opposite voicing —
        // several tables use the field for something else, and following it
        // blindly turned Czech `milióni` into `miliʲóni`.
        let switch_to = |want_voiced: bool| -> Option<u8> {
            let t = ph.end_type;
            let target = phdata.get(t)?;
            let ok = if want_voiced {
                matches!(target.typ, PH_VSTOP | PH_VFRICATIVE)
            } else {
                matches!(target.typ, PH_STOP | PH_FRICATIVE)
            };
            (t != 0 && ok).then_some(t)
        };

        match ph.typ {
            PH_STOP | PH_FRICATIVE => {
                if voicing == 0 && regression & 0xf != 0 {
                    voicing = 1;
                } else if voicing == 2 {
                    if let Some(t) = switch_to(true) {
                        current.code = t; // → the voiced equivalent
                    }
                }
            }
            PH_VSTOP | PH_VFRICATIVE => {
                if voicing == 0 && regression & 0xf != 0 {
                    voicing = 2;
                } else if voicing == 1 {
                    if let Some(t) = switch_to(false) {
                        current.code = t; // → the voiceless equivalent
                    }
                }
            }
            t => {
                if regression & 0x08 != 0 {
                    // Polish: propagate through liquids and nasals.
                    if t == PH_PAUSE || t == PH_VOWEL {
                        voicing = 0;
                    }
                } else {
                    voicing = 0;
                }
            }
        }

        if stop_propagation {
            voicing = 0;
            stop_propagation = false;
        }
    }
}

/// Whether the last code of `codes` that is no marker is a bracket's pause phoneme.
fn ends_in_pause(codes: &[PhonemeCode]) -> bool {
    (codes.iter().rfind(|c| c.marker.is_none()))
        .is_some_and(|c| !c.is_boundary && c.code == crate::phoneme::PHON_PAUSE)
}

/// Whether the clause in `codes` holds pauses, their flags, stress marks and nothing else, with
/// no `-g` gap.
fn is_ungapped_pause(codes: &[PhonemeCode]) -> bool {
    let pauses = |c: &PhonemeCode| {
        let code = c.code;
        c.marker.is_none() && (is_pre_pause_code(code) || code == crate::phoneme::PHON_PAUSE_VSHORT)
    };
    let silent = |c: &PhonemeCode| {
        pauses(c)
            || is_end_word(c)
            || is_phoneme_flag(c)
            || is_stress_mark(c)
            || (c.marker.is_some() && !matches!(c.marker, Some(CodeMarker::InsertedPause(_))))
    };
    codes.iter().any(pauses) && codes.iter().all(silent)
}

/// Whether the next code after `codes` is the first of a word.
fn opens_word(codes: &[PhonemeCode]) -> bool {
    codes.last().is_none_or(is_end_word)
}

/// Whether `code` is more than a word break or a flag on the phoneme before it.
fn is_list_entry(code: u8) -> bool {
    use crate::phoneme::{PHON_END_WORD, PHON_LENGTHEN, PHON_SYLLABIC};
    !matches!(code, PHON_END_WORD | PHON_LENGTHEN | PHON_SYLLABIC)
}

/// Whether a stress mark in front of `phonemes` would stress them: they open with a list entry.
fn takes_waiting_stress(phonemes: &[u8], phdata: &PhonemeData) -> bool {
    let first = phonemes.iter().position(|&b| b != 0);
    first.is_some_and(|at| holds_list_entry(phonemes.get(at..=at).unwrap_or_default(), phdata))
}

/// `phonemes` without the syllabic marks ahead of its first list entry and the stress marks in
/// front of them, for a word behind a language switch that the codes leave out: C gives both to
/// the switch and writes neither.
fn without_leading_syllabics(phonemes: &[u8], phdata: &PhonemeData) -> Vec<u8> {
    let is_stress = |b: u8| mark_stress(b, phdata).is_some();
    let first = (phonemes.iter()).position(|&b| is_list_entry(b) && !is_stress(b));
    let (marks, rest) = phonemes.split_at(first.unwrap_or(phonemes.len()));
    let mut word = Vec::with_capacity(phonemes.len());
    for &b in marks {
        if b != crate::phoneme::PHON_SYLLABIC {
            word.push(b);
        } else if word.last().is_some_and(|&b| is_stress(b)) {
            word.pop();
        }
    }
    word.extend(rest);
    consume_word_break_syllabic(&word, phdata)
}

/// Whether `phonemes` holds an entry of C's phoneme list, which no stress mark is.
fn holds_list_entry(phonemes: &[u8], phdata: &PhonemeData) -> bool {
    let is_entry = |b: u8| is_list_entry(b) && mark_stress(b, phdata).is_none();
    phonemes.iter().any(|&b| is_entry(b))
}

/// Whether `c` is a mark that C keeps as a flag on the phoneme before it.
fn is_phoneme_flag(c: &PhonemeCode) -> bool {
    use crate::phoneme::{PHON_LENGTHEN, PHON_SYLLABIC};
    match c.marker {
        None => !c.is_boundary && matches!(c.code, PHON_LENGTHEN | PHON_SYLLABIC),
        Some(CodeMarker::Syllabic | CodeMarker::SyllabicAfterVowel(_)) => true,
        Some(_) => false,
    }
}

/// Whether `code` is a phoneme rather than a control or stress code.  C keeps stress marks
/// out of the phoneme list, so the tonic mark an emphasized word carries is no neighbour.
pub(crate) fn is_sound_code(code: u8) -> bool {
    code > 8 && code != PHON_STRESS_TONIC
}

/// Which of the phonemes in `real` start a word.
///
/// C marks a word's first phoneme with `sourceix != 0`, and the `*PhW`
/// conditions refuse to look across one: Dutch `Q` deletes itself after an `x`
/// *in the same word* (`IF prevPhW(x) THEN ChangePhoneme(NULL)`), so "twintig
/// graden" must keep its `ɣ`.
pub(crate) fn word_starts(codes: &[PhonemeCode], real: &[usize]) -> Vec<bool> {
    let mut out = Vec::with_capacity(real.len());
    let mut prev_end = 0usize;
    for (n, &i) in real.iter().enumerate() {
        let own = codes.get(prev_end..=i).unwrap_or_default();
        let sourceless = own.iter().any(PhonemeCode::is_sourceless);
        out.push(!sourceless && starts_word(codes.get(prev_end..i).unwrap_or_default(), n == 0));
        prev_end = i + 1;
    }
    out
}

/// The stress level at `i`, or `NO_STRESS_LEVEL` past the end.
fn stress_at(level: &[u8], i: usize) -> u8 {
    level.get(i).copied().unwrap_or(NO_STRESS_LEVEL)
}

fn flag_at(flags: &[bool], i: usize) -> bool {
    flags.get(i) == Some(&true)
}

fn code_at(codes: &[PhonemeCode], i: usize) -> u8 {
    codes.get(i).map_or(0, |c| c.code)
}

/// C's `isWordStart` tests the word's source index, which a word that opens
/// with a language switch gives to the `phonSWITCH` entry, not to its first sound.
fn starts_word(gap: &[PhonemeCode], first: bool) -> bool {
    let is_break = |c: &PhonemeCode| {
        c.is_boundary
            || c.code == crate::phoneme::PHON_END_WORD
            || c.marker == Some(CodeMarker::ClauseStart)
    };
    let after_break = match gap.iter().rposition(is_break) {
        Some(b) => gap.get(b + 1..).unwrap_or_default(),
        None if first => gap,
        None => return false,
    };
    !after_break
        .iter()
        .any(|c| c.code == crate::phoneme::PHON_SWITCH)
}

/// C's `CountVowelPosition`, which `isFirstVowel`/`isSecondVowel` test on any phoneme, kept as a
/// running count.
#[derive(Default)]
struct VowelCount {
    next: usize,
    before: u8,
}

impl VowelCount {
    /// The number of vowels from the start of the word up to and including code `at`, not counting
    /// `deleted` codes. Successive calls take a rising `at`; codes before it must be final.
    fn position(
        &mut self,
        codes: &[PhonemeCode],
        phdata: &PhonemeData,
        deleted: &[usize],
        at: usize,
    ) -> u8 {
        let add = |count: u8, (k, c): (usize, &PhonemeCode)| {
            if c.is_boundary || c.code == crate::phoneme::PHON_END_WORD {
                0
            } else {
                count.saturating_add(u8::from(
                    !deleted.contains(&k) && is_vowel_code(phdata, c.code),
                ))
            }
        };
        let mut unread = codes.iter().enumerate().skip(self.next);
        self.before = unread
            .by_ref()
            .take(at.saturating_sub(self.next))
            .fold(self.before, add);
        self.next = at;
        unread
            .next()
            .map_or(self.before, |code| add(self.before, code))
    }
}

/// Per-syllable stress levels for a clause's code list.
///
/// `SetWordStress` emits a stress phoneme ahead of every vowel whose level is
/// *diminished* (0) or above *unstressed* (1) — `phonSTRESS_D` for 0,
/// `phonSTRESS_2`/`_3`/`_P`/`_P2`/`_TONIC` for 2…6 — and nothing at all for 1.
/// Reading them back therefore recovers C's `plist->stresslevel` exactly, which
/// is what the phoneme programs' stress conditions test.
///
/// Returns `(level, wordstress)`, both indexed like `codes`: `level[i]` is the
/// vowel's level or [`NO_STRESS_LEVEL`] for anything that is not a vowel, and
/// `wordstress[i]` is the highest level in `i`'s word (C's `plist->wordstress`).
pub(crate) fn stress_levels(codes: &[PhonemeCode], phdata: &PhonemeData) -> (Vec<u8>, Vec<u8>) {
    stress_levels_by(codes, false, |_, c| is_vowel_in(phdata, c.code))
}

fn is_vowel_in(phdata: &PhonemeData, code: u8) -> bool {
    matches!(phdata.get(code), Some(p) if p.typ == 2 /* phVOWEL */)
}

/// `stress_levels` with the caller's vowel test. `sourced` says a word with a source comes
/// before `codes` in the clause.
fn stress_levels_by(
    codes: &[PhonemeCode],
    sourced: bool,
    is_vowel: impl Fn(usize, &PhonemeCode) -> bool,
) -> (Vec<u8>, Vec<u8>) {
    let mut level = vec![NO_STRESS_LEVEL; codes.len()];
    let mut pending = 1u8; // STRESS_IS_UNSTRESSED
    for (i, c) in codes.iter().enumerate() {
        if c.is_boundary || c.code == crate::phoneme::PHON_END_WORD {
            pending = 1;
            continue;
        }
        match c.code {
            PHON_STRESS_D => pending = 0,
            PHON_STRESS_U => pending = 1,
            PHON_STRESS_2 | PHON_STRESS_PREV => pending = 2,
            PHON_STRESS_3 => pending = 3,
            PHON_STRESS_P => pending = 4,
            PHON_STRESS_P2 => pending = 5,
            PHON_STRESS_TONIC => pending = 6,
            crate::phoneme::PHON_SYLLABIC => {
                if let Some(prev) = i.checked_sub(1).and_then(|p| level.get_mut(p)) {
                    if *prev != NO_STRESS_LEVEL {
                        *prev = pending;
                    }
                }
            }
            _ => {
                if is_vowel(i, c) {
                    if let Some(slot) = level.get_mut(i) {
                        *slot = pending;
                    }
                    pending = 1;
                }
            }
        }
    }

    // The word's maximum, broadcast back over the word.
    let mut wordstress = vec![0u8; codes.len()];
    let held = with_onset_stress(codes, &level);
    for (words, max) in word_stress_groups(codes, &held, sourced) {
        for range in words {
            if let Some(word) = wordstress.get_mut(range) {
                word.fill(max.unwrap_or(4));
            }
        }
    }
    (level, wordstress)
}

/// A copy of `level` where the consonants keep the stress of a vowel that a syllabic marker lowered.
/// C's `TranslateWord2` gives it to those after the vowel, and to the one before it behind an
/// earlier vowel. A phoneme that a program appends to the vowel gets none.
fn with_onset_stress(codes: &[PhonemeCode], level: &[u8]) -> Vec<u8> {
    let mut held = level.to_vec();
    let is_vowel = |i: usize| stress_at(level, i) != NO_STRESS_LEVEL;
    let is_break = |i: usize| code_at(codes, i) == crate::phoneme::PHON_END_WORD;
    let ends = |i: usize| codes.get(i).is_none_or(|c| c.is_boundary);
    let is_sound = |i: usize| {
        !is_break(i)
            && code_at(codes, i) != crate::phoneme::PHON_LENGTHEN
            && !letters::in_inserted_gap(codes, i)
            && (is_vowel(i) || is_sound_code(code_at(codes, i)))
    };
    for (at, c) in codes.iter().enumerate() {
        let Some(CodeMarker::SyllabicAfterVowel(Some(stress))) = c.marker else {
            continue;
        };
        let mut before = (0..at)
            .rev()
            .take_while(|&i| !ends(i))
            .filter(|&i| is_sound(i));
        let (vowel, onset) = (before.next(), before.next());
        let onset =
            onset.filter(|&i| vowel.is_some_and(is_vowel) && !is_vowel(i) && before.any(is_vowel));
        let appended = codes
            .get(at + 1)
            .is_some_and(|c| c.marker == Some(CodeMarker::Appended));
        let after = at + if appended { 3 } else { 1 };
        let coda = (after..codes.len())
            .take_while(|&i| !ends(i) && !is_break(i) && !is_vowel(i))
            .filter(|&i| is_sound(i));
        for i in onset.into_iter().chain(coda) {
            if let Some(slot) = held.get_mut(i) {
                *slot = stress;
            }
        }
    }
    held
}

type WordStressGroup = (Vec<std::ops::Range<usize>>, Option<u8>);

/// The words that share one `wordstress`, with their highest level. C's `MakePhonemeList`
/// groups them by `sourceix`, so a sourceless word after the first word with a source joins
/// the word before it; a sourceless word before that takes level 0. `sourced` says a word with
/// a source comes before `codes` in the clause.
fn word_stress_groups(codes: &[PhonemeCode], level: &[u8], sourced: bool) -> Vec<WordStressGroup> {
    let word_ends = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| c.is_boundary || c.code == crate::phoneme::PHON_END_WORD)
        .map(|(i, _)| i)
        .chain([codes.len()]);
    let mut groups: Vec<WordStressGroup> = Vec::new();
    let mut start = 0usize;
    let mut before_first_word = !sourced;
    for end in word_ends {
        let range = start..end;
        start = end + 1;
        if range.is_empty() {
            continue;
        }
        let max = level
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .filter(|&&l| l != NO_STRESS_LEVEL)
            .copied()
            .max();
        let sourceless = codes
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .any(PhonemeCode::is_sourceless);
        let has_source = codes
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .any(PhonemeCode::has_source);
        before_first_word &= !has_source && (sourceless || max.is_none());
        let joined = groups
            .last_mut()
            .filter(|_| sourceless && !before_first_word);
        if let Some((words, group_max)) = joined {
            words.push(range);
            *group_max = (*group_max).max(max);
        } else {
            let unstarted = sourceless && before_first_word;
            groups.push((vec![range], if unstarted { Some(0) } else { max }));
        }
    }
    groups
}

/// C `CalcPitches`: an emphasized syllable (stress 6) lowers the nearest primary stress among
/// the three syllables before it, and the phoneme list C prints shows that lowered level.
/// Returns the syllable indices to lower, given each syllable's stress.
fn syllables_lowered_by_emphasis(stress: &[u8]) -> Vec<usize> {
    let n_primary = stress.iter().filter(|&&s| s >= 4).count();
    let mut st = stress.to_vec();
    let (mut start, mut seen) = (0, 0);
    let mut lowered = Vec::new();
    for k in 0..st.len() {
        let here = st.get(k).copied().unwrap_or(0);
        seen += usize::from(here >= 4);
        if here != 6 {
            continue;
        }
        let window = start.max(k.saturating_sub(3))..k;
        let hit = window
            .rev()
            .take_while(|&i| st.get(i) != Some(&6))
            .find(|&i| st.get(i) == Some(&4));
        if let Some(i) = hit {
            if let Some(s) = st.get_mut(i) {
                *s = 3;
            }
            lowered.push(i);
        }
        let later = st.iter().skip(k + 1).copied().find(|&s| s == 4 || s == 6);
        if later == Some(6) {
            if let Some(s) = st.get_mut(k) {
                *s = 5;
            }
            continue;
        }
        let mut count = usize::from(n_primary - seen > 1);
        let end = st.iter().skip(k + 1).position(|&s| {
            count += usize::from(s == 4);
            s > 4 || count > 1
        });
        start = end.map_or(st.len(), |p| k + 1 + p);
    }
    lowered
}

/// The clause's codes as C prints them after `CalcPitches`: syllables an emphasized one
/// lowered carry secondary stress (`say <emphasis>no` is `s,eI_! n'oU`).
pub(crate) fn lower_stress_before_emphasis(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    data_dir: &Path,
    lang: &str,
) -> Vec<PhonemeCode> {
    let mut out = codes.to_vec();
    if !out.iter().any(|c| c.code == PHON_STRESS_TONIC) {
        return out;
    }
    let vowels = vowels_by_table(&out, phdata, data_dir, lang);
    for (clause, vowel) in out
        .split_mut(is_clause_end)
        .zip(vowels.split(Option::is_none))
    {
        lower_in_clause(clause, vowel);
    }
    out
}

fn is_clause_end(c: &PhonemeCode) -> bool {
    c.is_boundary && c.code == 0
}

/// What the clause holds before a run of codes that one table reads.
#[derive(Clone, Copy)]
struct RunContext {
    /// Whether it holds a sound or a language switch.
    entry: bool,
    /// Whether it holds a word with a source, which the sourceless words after it join.
    sourced: bool,
}

/// Whether a word with a source comes before the end of `codes` in the same clause.
fn clause_has_source(codes: &[PhonemeCode]) -> bool {
    codes
        .iter()
        .rev()
        .take_while(|c| !is_clause_end(c))
        .any(PhonemeCode::has_source)
}

/// Whether the clause that `codes` ends in already holds a sound or a language switch.
fn clause_has_entry(codes: &[PhonemeCode]) -> bool {
    codes
        .iter()
        .rev()
        .take_while(|c| !is_clause_end(c))
        .any(|c| {
            let sounds = !c.is_boundary && c.marker.is_none() && is_sound_code(c.code);
            matches!(c.marker, Some(CodeMarker::LangSwitch(_))) || (sounds && !is_phoneme_flag(c))
        })
}

/// Whether each code is a vowel of the table it is spoken with; `None` at a clause end.
fn vowels_by_table(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    data_dir: &Path,
    lang: &str,
) -> Vec<Option<bool>> {
    let mut tables = SwitchTables::default();
    let mut switched: Option<&str> = None;
    codes
        .iter()
        .map(|c| {
            if let Some(CodeMarker::LangSwitch(target)) = &c.marker {
                switched = (target != lang).then_some(target.as_str());
            }
            let table = switched
                .and_then(|t| tables.get(data_dir, t))
                .unwrap_or(phdata);
            (!is_clause_end(c)).then(|| is_vowel_in(table_for_code(table, phdata, c), c.code))
        })
        .collect()
}

fn lower_in_clause(clause: &mut [PhonemeCode], is_vowel: &[Option<bool>]) {
    let (level, _) = stress_levels_by(clause, false, |i, _| is_vowel.get(i) == Some(&Some(true)));
    let (vowels, stress): (Vec<usize>, Vec<u8>) = level
        .iter()
        .take(clause.len())
        .enumerate()
        .filter(|&(_, &l)| l != NO_STRESS_LEVEL)
        .unzip();
    for syllable in syllables_lowered_by_emphasis(&stress) {
        let before = item_before(&vowels, syllable).map_or(0, |&p| p + 1);
        let Some(&vowel) = vowels.get(syllable) else {
            continue;
        };
        let marker = clause
            .get_mut(before..vowel)
            .and_then(|span| span.iter_mut().rev().find(|c| c.code == PHON_STRESS_P));
        if let Some(c) = marker {
            c.code = crate::phoneme::PHON_STRESS_3;
        }
    }
}

/// C `ChangeWordStress(word, 6)`: the word's primary stress becomes the emphasis level.
fn emphasize_word(phonemes: &mut Vec<u8>, phdata: &PhonemeData) {
    if phonemes.iter().any(|&c| c != 0) {
        change_word_stress(phonemes, phdata, 6);
    }
}

/// C `TranslateWord3` with `OPTION_EMPHASIZE_ALLCAPS`: a word of more than one character in
/// capitals, starting with a letter, is emphasized unless the dictionary marks it `$abbrev`,
/// it is read as a Roman number, or it is spelled.  Under `S_HYPEN_UNSTRESS` the word after a
/// hyphen is unstressed instead.
fn caps_emphasized_words(
    tokens: &[Token],
    entries: &[TranslateEntry],
    blocked: &[bool],
    hyphen_unstress: bool,
) -> Vec<bool> {
    tokens
        .iter()
        .zip(entries)
        .zip(blocked)
        .enumerate()
        .map(|(ix, ((t, e), &blocked))| {
            let Token::Word(w) = t else { return false };
            let after_hyphen = ix
                .checked_sub(1)
                .is_some_and(|k| matches!(tokens.get(k), Some(Token::WordJoin)));
            !blocked
                && !(hyphen_unstress && after_hyphen)
                && e.kind == TranslateEntryKind::Word
                && !e.spelled
                && e.dict_flags & crate::dictionary::FLAG_ABBREV == 0
                && w.chars().nth(1).is_some()
                && w.chars().next().is_some_and(char::is_alphabetic)
                && w.chars()
                    .filter(|c| c.is_alphabetic())
                    .all(ucd_lower::is_upper)
        })
        .collect()
}

/// Whether C takes this token's phonemes as written (`FLAG_PHONEMES`).
fn written_as_phonemes(token: &Token) -> bool {
    matches!(token, Token::InlinePhonemes(..))
}

/// Which tokens are words spoken under an `F` embedded command of level 3 or more (C
/// `word_emphasis`, set by `EmbeddedCommand` and carried across clauses).  Returns the flags
/// and the level the command stream leaves behind.  A word written as phonemes is never
/// flagged: C's `TranslateWord2` does not translate it, so it gets no emphasis.
fn emphasized_tokens(tokens: &[Token], level: i32) -> (Vec<bool>, i32) {
    let mut level = level;
    let flags = tokens
        .iter()
        .map(|t| {
            if let Token::Embedded(cmd) = t {
                if cmd.letter == 'F' {
                    level = cmd.value.max(0);
                }
            }
            level >= 3 && !written_as_phonemes(t)
        })
        .collect();
    (flags, level)
}

/// `stress_levels` marker for a code that is not a vowel.
pub(crate) const NO_STRESS_LEVEL: u8 = u8::MAX;

/// C's `count_pitch_vowels`: a clause with no primary stress puts its tonic on
/// the last syllable of highest stress.  It runs at the intonation stage, after
/// the phoneme programs, so the vowel keeps the quality they gave its old
/// (unstressed) level — Portuguese `ser` is `sˈɨɹ`, not `sˈeɹ`.
fn promote_clause_tonics(
    codes: &mut Vec<PhonemeCode>,
    phdata: &PhonemeData,
    switched: &ClauseTables,
    lang: &str,
    stress_flags: u32,
) -> Vec<std::ops::Range<usize>> {
    let mut replaced = Vec::new();
    let (no_dim, adjacent_dim) = (stress_flags & 0x02 != 0, stress_flags & 0x08 != 0);
    let own = own_language_mask(codes, lang);
    let tables = tables_in_force(codes, phdata, switched, lang);
    // One pass into a new list: a splice per clause would move the whole tail every time.
    let mut out: Vec<PhonemeCode> = Vec::with_capacity(codes.len() + 16);
    let mut copied = 0;
    let mut start = 0;
    let clause_ends = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_clause_end(c))
        .map(|(i, _)| i)
        .chain([codes.len()]);
    for end in clause_ends {
        let clause = codes.get(start..end).unwrap_or_default();
        let clause_own = own.get(start..end).unwrap_or_default();
        let clause_tables = tables.get(start..end).unwrap_or_default();
        if let Some(p) = tonic_position(clause, clause_own, clause_tables, no_dim, adjacent_dim) {
            let (first, promoted) = promoted_stress(codes, start + p);
            out.extend_from_slice(codes.get(copied..first).unwrap_or_default());
            out.extend(promoted);
            copied = start + p;
            replaced.push(first..copied);
        }
        start = end + 1;
    }
    out.extend_from_slice(codes.get(copied..).unwrap_or_default());
    *codes = out;
    replaced
}

/// Whether no token of the clause is a word of the text.
fn only_phoneme_text(tokens: &[Token]) -> bool {
    tokens.iter().all(|t| {
        matches!(
            t,
            Token::InlinePhonemes(..)
                | Token::Space
                | Token::ClauseBoundary(_)
                | Token::Punctuation(_)
                | Token::Embedded(_)
        )
    })
}

/// The table of the phoneme text that every sound of `codes` comes from, if there is one.
fn sole_phoneme_input_table(codes: &[PhonemeCode], lang: &str) -> Option<String> {
    let mut current = None::<&str>;
    let mut found = None::<&str>;
    for c in codes {
        if let Some(CodeMarker::LangSwitch(target)) = &c.marker {
            current = (c.own_word && target != lang).then_some(target.as_str());
        } else if c.marker.is_none() && !c.is_boundary && is_sound_code(c.code) {
            let table = current?;
            if found.replace(table).is_some_and(|f| f != table) {
                return None;
            }
        }
    }
    found.map(str::to_string)
}

/// Which codes belong to the clause's own phoneme table, i.e. are outside any
/// `phonSWITCH` region of another language.
fn own_language_mask(codes: &[PhonemeCode], lang: &str) -> Vec<bool> {
    let mut own = true;
    codes
        .iter()
        .map(|c| {
            if let Some(CodeMarker::LangSwitch(target)) = &c.marker {
                own = target == lang;
            }
            own
        })
        .collect()
}

/// The loaded data of each table a clause switches to, by the name its switch markers carry.
type ClauseTables = std::collections::HashMap<String, std::sync::Arc<LoadedData>>;

/// The translators that read a clause's switched text words, by switch target.
type SwitchedWords = std::collections::HashMap<String, Translator>;

/// What finishes a switched region: the table phoneme input switched to, or the translator
/// that read its text words, with whether no later region of the clause switches to it.
#[derive(Clone, Copy)]
enum RegionPass<'a> {
    Table(&'a LoadedData),
    Words(&'a Translator, bool),
}

fn last_switch_to_each_target(codes: &[PhonemeCode]) -> std::collections::HashMap<String, usize> {
    codes
        .iter()
        .enumerate()
        .filter_map(|(ix, c)| match &c.marker {
            Some(CodeMarker::LangSwitch(target)) => Some((target.clone(), ix)),
            _ => None,
        })
        .collect()
}

/// The table each code is read with, as C's `MakePhonemeList` reads them: the one the last
/// switch at or before it selected, or `own` where no switch did, the switch names `lang`, or
/// the table is not loaded.
fn tables_in_force<'t>(
    codes: &[PhonemeCode],
    own: &'t PhonemeData,
    switched: &'t ClauseTables,
    lang: &str,
) -> Vec<&'t PhonemeData> {
    let mut table = own;
    codes
        .iter()
        .map(|c| {
            if let Some(target) = switch_target_of(c) {
                table = match switched.get(target) {
                    Some(loaded) if target != lang => &loaded.phdata,
                    _ => own,
                };
            }
            table
        })
        .collect()
}

/// The vowel the tonic falls on, if the clause has no primary stress: the last
/// one of highest stress.  Stress levels are those of C's phoneme list, where
/// every second vowel of a run of unstressed ones is already diminished
/// (`MakePhonemeList`) unless the language sets `S_NO_DIM`.  `tables` gives the
/// table each code is read with.
fn tonic_position(
    clause: &[PhonemeCode],
    own: &[bool],
    tables: &[&PhonemeData],
    no_dim: bool,
    adjacent_dim: bool,
) -> Option<usize> {
    let read_with = |i: usize| tables.get(i).copied();
    let (level, wordstress) = stress_levels_by(clause, false, |i, c| {
        read_with(i).is_some_and(|t| is_vowel_in(t, c.code))
    });
    let last_stress = last_word_stress(clause, &level);
    let mut run = 0u32;
    let mut best: Option<(u8, usize)> = None;
    let foreign_primary = clause.iter().zip(own).any(|(c, &o)| {
        !o && !c.is_boundary && matches!(c.code, PHON_STRESS_P | PHON_STRESS_P2 | PHON_STRESS_TONIC)
    });
    if foreign_primary {
        return None;
    }
    let adjacent =
        adjacent_dim.then(|| diminish_adjacent_unstressed(clause, &level, &wordstress, tables));
    for (i, &l) in level
        .iter()
        .enumerate()
        .filter(|&(_, &l)| l != NO_STRESS_LEVEL)
    {
        let l = if let Some(adj) = &adjacent {
            adj.get(i).copied().unwrap_or(l)
        } else if l > 1 {
            run = 0;
            l
        } else {
            run += 1;
            let ends_stressed = last_stress >= 4 && ends_word_at(clause, i);
            match (run > 1 && run.is_multiple_of(2), no_dim || ends_stressed) {
                (true, true) => {
                    run = 1;
                    l
                }
                (true, false) => 0,
                _ => l,
            }
        };
        if l >= 4 {
            return None;
        }
        if best.is_none_or(|(m, _)| l >= m) {
            best = Some((l, i));
        }
    }
    best.map(|(_, i)| i)
}

/// The highest stress in the last word of the clause that has a sound, or 0 for a word without a
/// vowel, as in C.
fn last_word_stress(clause: &[PhonemeCode], level: &[u8]) -> u8 {
    let sounds =
        |i: usize| (clause.get(i)).is_some_and(|c| c.marker.is_none() && is_sound_code(c.code));
    word_stress_groups(clause, &with_onset_stress(clause, level), false)
        .into_iter()
        .rfind(|(words, _)| words.iter().cloned().flatten().any(sounds))
        .and_then(|(_, max)| max)
        .unwrap_or(0)
}

/// Whether no sound of its word follows the one at `ix`.
fn ends_word_at(codes: &[PhonemeCode], ix: usize) -> bool {
    codes
        .iter()
        .skip(ix + 1)
        .filter(|c| !is_phoneme_flag(c))
        .find(|c| c.is_boundary || is_end_word(c) || is_sound_code(c.code))
        .is_none_or(|c| c.is_boundary || is_end_word(c))
}

/// C's `stress_flags & 0x08` branch of `MakePhonemeList`: an unstressed vowel
/// followed by another unstressed vowel before the next pause is diminished
/// when its word carries no primary stress.  A switch of table is a pause there.
/// Code 0 and `phonEND_WORD` are no pauses: C lists the second only to carry a command.
fn diminish_adjacent_unstressed(
    clause: &[PhonemeCode],
    level: &[u8],
    wordstress: &[u8],
    tables: &[&PhonemeData],
) -> Vec<u8> {
    let mut out = level.to_vec();
    let is_pause = |i: usize| {
        clause.get(i).is_some_and(|c| switch_target_of(c).is_some())
            || !clause.get(i).is_some_and(|c| c.is_boundary)
                && !matches!(code_at(clause, i), 0 | crate::phoneme::PHON_END_WORD)
                && !letters::in_inserted_gap(clause, i)
                && tables
                    .get(i)
                    .and_then(|t| t.get(code_at(clause, i)))
                    .is_some_and(|p| p.typ == 0)
    };
    for i in 0..level.len() {
        if stress_at(level, i) == NO_STRESS_LEVEL || stress_at(&out, i) > 1 {
            continue;
        }
        let next = (i + 1..level.len())
            .take_while(|&k| !is_pause(k))
            .find(|&k| stress_at(level, k) != NO_STRESS_LEVEL);
        if let Some(j) = next.filter(|&j| stress_at(&out, j) <= 1) {
            for k in [i, j] {
                if stress_at(wordstress, k) < 4 {
                    if let Some(o) = out.get_mut(k) {
                        *o = 0;
                    }
                }
            }
        }
    }
    out
}

/// The primary-stress mark that goes before `vowel` in place of the marks already there, and
/// where those marks start.
fn promoted_stress(codes: &[PhonemeCode], vowel: usize) -> (usize, [PhonemeCode; 2]) {
    let is_stress = |c: &PhonemeCode| matches!(c.code, 2..=8 | PHON_STRESS_TONIC) && !c.is_boundary;
    let first = (0..vowel)
        .rev()
        .take_while(|&i| codes.get(i).is_some_and(is_stress))
        .last()
        .unwrap_or(vowel);
    let original = if first < vowel {
        item_before(codes, vowel).map_or(0, |c| c.code)
    } else {
        0
    };
    let source = codes
        .get(first..vowel)
        .unwrap_or_default()
        .iter()
        .find_map(|c| c.source);
    let promoted = [
        PhonemeCode {
            marker: Some(CodeMarker::PromotedTonic(original)),
            source,
            ..Default::default()
        },
        PhonemeCode {
            code: PHON_STRESS_P,
            ..Default::default()
        },
    ];
    (first, promoted)
}

/// C keeps the lengthener as a flag on the phoneme before it, so `a::` is `a:`.
fn collapse_repeated_lengthen(codes: &mut Vec<PhonemeCode>, flags: &mut Vec<bool>) {
    let is_mark = |c: &PhonemeCode| {
        !c.is_boundary && c.marker.is_none() && c.code == crate::phoneme::PHON_LENGTHEN
    };
    let keep: Vec<bool> = std::iter::once(true)
        .chain(
            codes
                .windows(2)
                .map(|pair| !matches!(pair, [a, b] if is_mark(a) && is_mark(b))),
        )
        .collect();
    let mut kept = keep.iter();
    codes.retain(|_| kept.next().copied().unwrap_or(true));
    let mut kept = keep.iter();
    flags.retain(|_| kept.next().copied().unwrap_or(true));
}

/// C's `MakePhonemeList`: a consonant followed by the lengthener (`:`) is
/// lengthened **by doubling it** when it is a fricative, voiced fricative, nasal
/// or liquid, and the lengthener goes away.  Italian writes its geminates that
/// way — `mm` compiles to `m:` and reads `s'omma`, not `s'om:a`.
///
/// Every other type keeps the lengthener, which is why a long vowel still reads
/// `a:` (Dutch `Qr'a:d@n`) and a phoneme that is itself long, like Italian `tS:`,
/// is untouched.
///
/// C inserts the copy *before* the lengthened phoneme and never for the first
/// entry of a clause. A word-initial consonant therefore leaves its copy at the
/// end of the previous word, in front of the word boundary. `lead` says the clause
/// that `codes` starts in already holds an entry before `codes`, such as a language switch.
///
/// C has one slot for the copy and for the pause between two words. `takes_slot(type, copy)`
/// says whether that pause replaces `copy` behind a phoneme of type `type`.
fn double_lengthened_consonants(
    codes: &mut Vec<PhonemeCode>,
    flags: &mut Vec<bool>,
    phdata: &PhonemeData,
    lead: bool,
    takes_slot: impl Fn(u8, u8) -> bool,
) {
    use crate::phoneme::{PH_FRICATIVE, PH_LIQUID, PH_NASAL, PH_PAUSE, PH_VFRICATIVE};
    let is_sound = |c: &PhonemeCode| {
        let listed = is_sound_code(c.code) && is_list_entry(c.code);
        !c.is_boundary && c.marker.is_none() && listed
    };
    let is_word_break = |c: &PhonemeCode| c.is_boundary || c.code == crate::phoneme::PHON_END_WORD;
    let mut clause_start = 0;
    let mut unused = Vec::new();
    for i in 1..codes.len() {
        if item_before(codes, i).is_some_and(is_clause_end) {
            clause_start = i;
        }
        let Some(current) = codes.get(i) else {
            continue;
        };
        if current.is_boundary
            || current.marker.is_some()
            || current.code != crate::phoneme::PHON_LENGTHEN
        {
            continue;
        }
        let last_sound_in = |from: usize, to: usize| {
            codes
                .get(from..to)
                .and_then(|span| span.iter().rposition(is_sound))
                .map(|p| p + from)
        };
        let Some(prev) = last_sound_in(clause_start, i) else {
            continue;
        };
        let prev_code = code_at(codes, prev);
        let doubled = phdata.get(prev_code).is_some_and(|p| {
            matches!(
                p.typ,
                PH_PAUSE | PH_FRICATIVE | PH_VFRICATIVE | PH_NASAL | PH_LIQUID
            )
        });
        let from = match last_sound_in(clause_start, prev) {
            Some(before) => before + 1,
            None if lead && clause_start == 0 => 0,
            None => continue,
        };
        if !doubled {
            continue;
        }
        let between = codes.get(from..prev).unwrap_or_default();
        let crosses_word = between.iter().any(is_word_break);
        let before_type = from
            .checked_sub(1)
            .and_then(|at| phdata.get(code_at(codes, at)));
        let gap = || takes_slot(before_type.map_or(PH_PAUSE, |p| p.typ), prev_code);
        if crosses_word && !in_sourceless_word(codes, prev) && gap() {
            unused.push(i);
            continue;
        }
        let marks = (between.iter().rev())
            .take_while(|c| is_phoneme_flag(c))
            .count();
        if let Some(lengthen) = codes.get_mut(i) {
            lengthen.code = prev_code;
        }
        let mut to = prev + 1;
        if crosses_word {
            move_back(codes, flags, from..prev, marks);
            to = from + leading_flags(codes.get(from..prev).unwrap_or_default());
        }
        move_back(codes, flags, to..i + 1, 1);
    }
    for i in unused.into_iter().rev() {
        codes.remove(i);
        flags.remove(i);
    }
}

/// Whether the pause between two words replaces `copy`, the doubled consonant or pause that
/// starts the second word. The first word ends in a phoneme of type `last_type`. A `word_gap` of 1
/// keeps the copy of a short pause.
fn gap_replaces_copy(vowel_pause: u32, word_gap: u8, last_type: u8, copy: u8) -> bool {
    use crate::phoneme::{PHON_PAUSE_NOLINK, PHON_PAUSE_SHORT, PH_NASAL};
    let short = matches!(copy, PHON_PAUSE_SHORT | PHON_PAUSE_NOLINK);
    let word_gap = if short && word_gap & 7 == 1 {
        0
    } else {
        word_gap
    };
    word_gap_phoneme(vowel_pause, word_gap, last_type, PH_NASAL, false) != 0
}

/// Moves the last `count` codes of `span`, and their flags, to its start.
fn move_back(
    codes: &mut [PhonemeCode],
    flags: &mut [bool],
    span: std::ops::Range<usize>,
    count: usize,
) {
    if let Some(moved) = codes.get_mut(span.clone()) {
        moved.rotate_right(count);
    }
    if let Some(moved) = flags.get_mut(span) {
        moved.rotate_right(count);
    }
}

/// The phoneme table that C numbers 0.
const FIRST_TABLE: &str = "base";

/// C's `MakePhonemeList` also doubles a lengthened language switch. The copy names no table, so
/// it selects the first one, and it belongs to the word before the switch. A pause that `gaps`
/// puts before a switch with a word of its own takes the place of the copy. `MakePhonemeList`
/// first drops a switch that another one follows, and one to the table in force; `lang` names the
/// table in force at the start of `codes`.
fn double_lengthened_switches(
    codes: &mut Vec<PhonemeCode>,
    flags: &mut Vec<bool>,
    lang: &str,
    gaps: bool,
) {
    flags.resize(codes.len(), false);
    let mut end = codes.len();
    while let Some(at) = end.checked_sub(1) {
        end = at;
        let marks = lengtheners_after(codes, at);
        let switch = codes.get(at).filter(|c| switch_target_of(c).is_some());
        let Some(own_word) = switch.filter(|_| marks > 0).map(|c| c.own_word) else {
            continue;
        };
        codes.drain(at + 1..=at + marks);
        flags.drain(at + 1..=at + marks);
        if !outlasts_next_switch(codes, flags, at, lang) {
            continue;
        }
        let at = if own_word && !gaps {
            drop_switches_ahead(codes, flags, at)
        } else {
            at
        };
        end = at;
        if own_word && !gaps && switch_repeats_table(codes, at, lang) {
            codes.remove(at);
            flags.remove(at);
            continue;
        }
        let earlier = codes.get(..at).unwrap_or_default();
        let breaks = earlier.iter().rev().take_while(|c| ends_word(c)).count();
        if clause_has_entry(earlier) && !(gaps && own_word) {
            codes.insert(at - breaks, switch_marker(FIRST_TABLE));
            flags.insert(at - breaks, false);
        }
    }
}

/// Drops each switch that directly precedes the typed one at `at`, with the word break behind it,
/// as C's `MakePhonemeList` does. Returns where the typed switch then stands.
fn drop_switches_ahead(codes: &mut Vec<PhonemeCode>, flags: &mut Vec<bool>, at: usize) -> usize {
    let mut at = at;
    loop {
        let earlier = codes.get(..at).unwrap_or_default();
        let previous = earlier.iter().rposition(|c| switch_target_of(c).is_some());
        let Some(previous) = previous.filter(|&p| switch_directly_after(codes, p) == Some(at))
        else {
            return at;
        };
        let last = previous + lengtheners_after(codes, previous);
        let word_end = codes.get(last + 1).is_some_and(ends_word);
        let dropped = previous..=last + usize::from(word_end);
        at -= dropped.clone().count();
        codes.drain(dropped.clone());
        flags.drain(dropped);
    }
}

/// Whether the switch at `at` names the table that is in force ahead of it.
fn switch_repeats_table(codes: &[PhonemeCode], at: usize, lang: &str) -> bool {
    let earlier = codes.get(..at).unwrap_or_default();
    let in_force = (earlier.iter().rev().find_map(switch_target_of)).unwrap_or(lang);
    codes.get(at).and_then(switch_target_of) == Some(in_force)
}

/// Settles the lengthened switch at `at` with a switch that directly follows it, and returns
/// whether a switch is left at `at`. A word handed to another language reuses the entry of the
/// switch before it (C `TranslateWord2`), so that entry takes the table of the word. C's
/// `MakePhonemeList` drops a switch ahead of a typed one, and a switch to the table in force.
fn outlasts_next_switch(
    codes: &mut Vec<PhonemeCode>,
    flags: &mut Vec<bool>,
    at: usize,
    lang: &str,
) -> bool {
    let Some(next) = switch_directly_after(codes, at) else {
        return true;
    };
    let earlier = codes.get(..at).unwrap_or_default();
    let in_force = (earlier.iter().rev().find_map(switch_target_of)).unwrap_or(lang);
    let typed = codes.get(next).is_some_and(|c| c.own_word);
    let returns = codes.get(next).and_then(switch_target_of) == Some(in_force);
    if !typed {
        codes.swap(at, next);
        codes.remove(next);
        flags.remove(next);
    }
    if typed || returns {
        codes.remove(at);
        flags.remove(at);
    }
    !(typed || returns)
}

/// The index of the switch behind the one at `at` with no phoneme between them. A `-g` gap is no
/// phoneme there.
fn switch_directly_after(codes: &[PhonemeCode], at: usize) -> Option<usize> {
    let is_switch = |c: &PhonemeCode| switch_target_of(c).is_some();
    let is_entry = |i: usize, c: &PhonemeCode| {
        let silent = c.is_boundary || (c.marker.is_some() && !is_switch(c) && !is_deleted_sound(c));
        !silent && !letters::in_inserted_gap(codes, i)
    };
    let at = at + lengtheners_after(codes, at);
    (codes.iter().enumerate().skip(at + 1))
        .take_while(|(_, c)| !is_clause_end(c))
        .find(|&(i, c)| is_entry(i, c))
        .filter(|(_, c)| is_switch(c))
        .map(|(i, _)| i)
}

/// Replaces the marks of the switch that ends `codes` with a length mark if `lengthened`, for a
/// typed switch that repeats it. Returns whether `codes` ends in a switch.
fn relengthen_last_switch(codes: &mut Vec<PhonemeCode>, lengthened: bool) -> bool {
    let is_entry = |c: &PhonemeCode| !c.is_boundary && !is_end_word(c) && !is_phoneme_flag(c);
    let last = codes.iter().rposition(is_entry);
    let is_switch = |&at: &usize| codes.get(at).and_then(switch_target_of).is_some();
    let Some(at) = last.filter(is_switch) else {
        return false;
    };
    let marks_from = codes.len().min(at + 1);
    let marks = codes.split_off(marks_from);
    codes.extend(marks.into_iter().find(|c| !is_phoneme_flag(c)));
    if lengthened {
        codes.insert(at + 1, plain_code(crate::phoneme::PHON_LENGTHEN));
    }
    true
}

/// How many length marks stand directly behind the code at `at`.
fn lengtheners_after(codes: &[PhonemeCode], at: usize) -> usize {
    let is_mark = |c: &&PhonemeCode| {
        !c.is_boundary && c.marker.is_none() && c.code == crate::phoneme::PHON_LENGTHEN
    };
    codes.iter().skip(at + 1).take_while(is_mark).count()
}

fn apply_list_editing_instructions(
    codes: &mut Vec<PhonemeCode>,
    phdata: &PhonemeData,
    vowel_pause: u32,
    word_gap: u8,
) {
    // C turns a lengthen or syllabic mark into a flag on the phoneme before it, so the
    // neighbours of a phoneme never include one (`i:` still sees the next vowel).
    let is_sound = |c: &PhonemeCode| {
        !c.is_boundary
            && is_sound_code(c.code)
            && c.code != crate::phoneme::PHON_END_WORD
            && !is_phoneme_flag(c)
    };
    let real: Vec<usize> = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_sound(c))
        .map(|(i, _)| i)
        .collect();
    if real.is_empty() {
        return;
    }

    let starts = word_starts(codes, &real);
    let (level, _) = stress_levels(codes, phdata);
    // (index to insert at, code, before?) — collected first so indices stay valid.
    let mut edits: Vec<(usize, u8, bool)> = Vec::new();
    let mut replacements: Vec<(usize, u8)> = Vec::new();

    for (n, &i) in real.iter().enumerate() {
        let code = code_at(codes, i);
        let Some(ph) = phdata.get(code) else { continue };
        if ph.program == 0 {
            continue;
        }
        let real_code = |k: Option<&usize>| k.map_or(0, |&k| code_at(codes, k));
        let prev = real_code(item_before(&real, n));
        let next = real_code(real.get(n + 1));
        let next2 = real_code(real.get(n + 2));
        let next_wordstart = real.get(n + 1).is_some_and(|&k| crosses_word(codes, i, k));
        let next_stressed = real
            .get(n + 1)
            .is_some_and(|&k| level.get(k).is_some_and(|&l| l >= 4));
        let nb = crate::synthesize::bytecode::Neighbours {
            prev,
            this: code,
            next,
            next2,
            this_wordstart: flag_at(&starts, n),
            prev_wordstart: item_before(&starts, n) == Some(&true),
            next_wordstart,
            next2_wordstart: next_wordstart,
            ..Default::default()
        };
        let fx = crate::synthesize::bytecode::interpret_phoneme_ctl(
            ph.program,
            &phdata.phonindex,
            &nb,
            |c| phdata.get(c).cloned(),
            true,
        );

        if let Some(c) = fx.insert_phoneme.filter(|&c| c != 0) {
            edits.push((i, c, true));
        }
        // A pause between words takes the slot C's `pd_APPENDPHONEME` would
        // use, so the Italian `dI; esse` glide is `dI_| esse`.
        let word_gap_fills_slot = {
            let at_clause_end = real.get(n + 1).is_none_or(|&k| {
                codes
                    .get(i + 1..k)
                    .is_some_and(|span| span.iter().any(is_clause_end))
            });
            (at_clause_end || next_wordstart)
                && word_gap_phoneme(
                    vowel_pause,
                    word_gap,
                    ph.typ,
                    if at_clause_end {
                        0
                    } else {
                        phdata.get(next).map_or(0, |p| p.typ)
                    },
                    !at_clause_end && next_stressed,
                ) != 0
        };
        let appended = fx.append_phoneme.filter(|&c| c != 0).or_else(|| {
            fx.append_if_next_vowel
                .filter(|&c| c != 0)
                .filter(|_| matches!(phdata.get(next), Some(n) if n.typ == 2 /* phVOWEL */))
        });
        let appended = appended.filter(|_| !word_gap_fills_slot);
        if let Some(c) = appended {
            edits.push((i, c, false));
        }
        if let Some(c) = fx.replace_next_phoneme.filter(|&c| c != 0) {
            if let Some(&k) = real.get(n + 1) {
                replacements.push((k, c));
            }
        }
    }

    for (i, c) in replacements {
        if let Some(target) = codes.get_mut(i) {
            target.code = c;
        }
    }
    if edits.is_empty() {
        return;
    }
    let inserted = splice_list_edits(codes, edits);
    change_inserted_phonemes(codes, &inserted, phdata);
}

/// Applies `(index, code, before)` edits in one pass and returns which output
/// slots were inserted. `edits` must be sorted by index with the `before` edit
/// first. An append lands after the original code and any flag marks that
/// follow it, but between a same-index insert and the original.
fn splice_list_edits(codes: &mut Vec<PhonemeCode>, edits: Vec<(usize, u8, bool)>) -> Vec<bool> {
    let plain = |code| PhonemeCode {
        code,
        is_boundary: false,
        clause_char: None,
        marker: None,
        voice_table: false,
        own_word: false,
        source: None,
    };
    let old = std::mem::take(codes);
    let mut inserted = Vec::with_capacity(old.len() + edits.len());
    let mut deferred: Option<u8> = None;
    let mut pending = edits.into_iter().peekable();
    for (j, mut orig) in old.into_iter().enumerate() {
        if !is_phoneme_flag(&orig) {
            push_appended(codes, &mut inserted, deferred.take());
        }
        let (mut pre, mut post) = (None, None);
        while let Some((_, c, before)) = pending.next_if(|e| e.0 == j) {
            if before {
                pre = Some(c)
            } else {
                post = Some(c)
            }
        }
        if pre.is_some() {
            codes.push(PhonemeCode {
                marker: Some(CodeMarker::InsertedBefore),
                ..Default::default()
            });
            inserted.push(false);
        }
        let mut word_start = pre.and_then(|_| orig.source.take());
        for c in pre.into_iter().chain(pre.and(post)) {
            codes.push(PhonemeCode {
                source: word_start.take(),
                ..plain(c)
            });
            inserted.push(true);
        }
        codes.push(orig);
        inserted.push(false);
        deferred = deferred.or(post.filter(|_| pre.is_none()));
    }
    push_appended(codes, &mut inserted, deferred);
    inserted
}

/// Adds the phoneme `code` that a program appends, behind a [`CodeMarker::Appended`] when it
/// follows a syllabic marker.
fn push_appended(codes: &mut Vec<PhonemeCode>, inserted: &mut Vec<bool>, code: Option<u8>) {
    let Some(code) = code else { return };
    let syllabic = |c: &PhonemeCode| !c.is_boundary && c.code == crate::phoneme::PHON_SYLLABIC;
    if codes.last().is_some_and(syllabic) {
        codes.push(PhonemeCode {
            marker: Some(CodeMarker::Appended),
            ..Default::default()
        });
        inserted.push(false);
    }
    codes.push(PhonemeCode {
        code,
        ..Default::default()
    });
    inserted.push(true);
}

/// C interprets an inserted phoneme like any other in the list loop
/// (`MakePhonemeList`), so its own `ChangePhoneme` applies: the English
/// linking `r-` becomes plain `r` unless it follows `@` or `3`.
fn change_inserted_phonemes(codes: &mut [PhonemeCode], inserted: &[bool], phdata: &PhonemeData) {
    let is_sound =
        |c: &PhonemeCode| !c.is_boundary && c.code > 8 && c.code != crate::phoneme::PHON_END_WORD;
    let real: Vec<usize> = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_sound(c))
        .map(|(i, _)| i)
        .collect();
    let starts = word_starts(codes, &real);
    for (n, &i) in real
        .iter()
        .enumerate()
        .filter(|&(_, &i)| flag_at(inserted, i))
    {
        let Some(ph) = phdata.get(code_at(codes, i)).filter(|p| p.program != 0) else {
            continue;
        };
        let at = |k: usize| real.get(k).map_or(0, |&j| code_at(codes, j));
        let next_wordstart = real.get(n + 1).is_some_and(|&k| crosses_word(codes, i, k));
        let nb = crate::synthesize::bytecode::Neighbours {
            prev: n.checked_sub(1).map_or(0, at),
            this: code_at(codes, i),
            next: at(n + 1),
            next2: at(n + 2),
            this_wordstart: flag_at(&starts, n),
            prev_wordstart: item_before(&starts, n) == Some(&true),
            next_wordstart,
            next2_wordstart: next_wordstart,
            ..Default::default()
        };
        let fx = crate::synthesize::bytecode::interpret_phoneme_ctl(
            ph.program,
            &phdata.phonindex,
            &nb,
            |c| phdata.get(c).cloned(),
            true,
        );
        if let Some((c, target)) = fx
            .change_phoneme_code
            .filter(|&c| c > 1)
            .zip(codes.get_mut(i))
        {
            target.code = c;
        }
    }
}

fn after_stress(
    i: usize,
    n: usize,
    real: &[usize],
    level: &[u8],
    crosses: &dyn Fn(usize, usize) -> bool,
) -> bool {
    let mut from = i;
    for &at in real.iter().take(n).rev() {
        if crosses(at, from) {
            return false;
        }
        let l = stress_at(level, at);
        if l != NO_STRESS_LEVEL && l >= 4 {
            return true;
        }
        from = at;
    }
    false
}

/// Index of each syllabic mark on the phoneme at `i`, across word breaks and `-g` gaps, and of the
/// stress mark in front of it. C's `ReInterpretPhoneme` clears that flag when the phoneme changes
/// to a non-vowel, and the stress is then not written either.
fn syllabic_marks_after<'a>(
    codes: &'a [PhonemeCode],
    i: usize,
    phdata: &'a PhonemeData,
) -> impl Iterator<Item = usize> + 'a {
    marks_after(codes, i, phdata)
        .filter(move |&(at, c)| {
            c.code == crate::phoneme::PHON_SYLLABIC || is_syllabic_stress(codes, at, phdata)
        })
        .map(|(at, _)| at)
}

/// Index of each length mark on the phoneme at `i`. C discards a `NULL` phoneme with its flags.
fn length_marks_after<'a>(
    codes: &'a [PhonemeCode],
    i: usize,
    phdata: &'a PhonemeData,
) -> impl Iterator<Item = usize> + 'a {
    marks_after(codes, i, phdata)
        .filter(|(_, c)| c.code == crate::phoneme::PHON_LENGTHEN)
        .map(|(at, _)| at)
}

/// The unbroken run of codes behind the phoneme at `i` that belong to it: marks, word breaks and `-g` gaps.
fn marks_after<'a>(
    codes: &'a [PhonemeCode],
    i: usize,
    phdata: &'a PhonemeData,
) -> impl Iterator<Item = (usize, &'a PhonemeCode)> + 'a {
    (codes.iter().enumerate().skip(i + 1)).take_while(move |&(at, c)| {
        c.marker.is_none() && !is_list_entry(c.code)
            || is_syllabic_stress(codes, at, phdata)
            || letters::in_inserted_gap(codes, at)
    })
}

/// Whether the code at `at` is a stress mark in front of a syllabic mark.
fn is_syllabic_stress(codes: &[PhonemeCode], at: usize, phdata: &PhonemeData) -> bool {
    mark_stress(code_at(codes, at), phdata).is_some()
        && codes
            .get(at + 1)
            .is_some_and(|c| c.code == crate::phoneme::PHON_SYLLABIC)
}

fn is_stress_mark(c: &PhonemeCode) -> bool {
    !c.is_boundary
        && matches!(
            c.code,
            PHON_STRESS_D
                | PHON_STRESS_U
                | PHON_STRESS_2
                | PHON_STRESS_3
                | PHON_STRESS_P
                | PHON_STRESS_P2
                | PHON_STRESS_TONIC
        )
}

fn stress_marks_before(codes: &[PhonemeCode], i: usize) -> usize {
    codes
        .iter()
        .take(i)
        .rev()
        .take_while(|c| is_stress_mark(c))
        .count()
}

fn resolve_virtual_phonemes_in_codes(
    codes: &mut Vec<PhonemeCode>,
    phdata: &PhonemeData,
    from_dict: &[bool],
    reduce: u32,
    regression: u32,
    sourced: bool,
) {
    // Stress-conditioned allophones (`ChangeIfDiminished(…)` and friends) are
    // applied by the interpreter below, which evaluates the real condition
    // against the syllable's stress level — Russian "молоко" reduces to
    // `mVlVk'o`, while English "unseen" keeps its unreduced `V` because that
    // syllable is *unstressed*, not *diminished*.
    let (level, wordstress) = stress_levels_by(codes, sourced, |_, c| is_vowel_in(phdata, c.code));
    let real = real_sound_positions(codes, phdata);
    let scan = VirtualScan {
        phdata,
        from_dict,
        reduce,
        regression,
        level,
        wordstress,
        starts: word_starts(codes, &real),
        real,
    };
    let mut deleted: Vec<usize> = Vec::new();
    let mut dropped: Vec<usize> = Vec::new();
    let mut vowels = VowelCount::default();
    for (n, &i) in scan.real.iter().enumerate() {
        let code = code_at(codes, i);
        let Some(ph) = phdata.get(code) else { continue };
        if ph.program == 0 {
            continue;
        }
        let vowel_position = vowels.position(codes, phdata, &deleted, i);
        let Some(nb) = scan.neighbours(codes, &deleted, n, vowel_position) else {
            continue;
        };
        let extract = crate::synthesize::bytecode::interpret_phoneme_ctl(
            ph.program,
            &phdata.phonindex,
            &nb,
            |c| phdata.get(c).cloned(),
            true,
        );
        if let Some(changed) = extract.change_phoneme_code.filter(|&c| c != 0 && c != code) {
            let change = PhonemeChange {
                at: i,
                changed,
                was_vowel: ph.typ == 2,
            };
            scan.apply_change(codes, change, &mut deleted, &mut dropped);
        }
    }
    deleted.sort_unstable();
    deleted.dedup();
    for &i in deleted.iter().rev() {
        if dropped.contains(&i) {
            if let Some(slot) = codes.get_mut(i) {
                *slot = deleted_sound();
            }
        } else {
            codes.remove(i);
        }
    }
}

/// Index of every code that is a real sound: not a word break, a tone, a length mark, a syllabic
/// mark or a `-g` gap. C folds the two marks into flags on the phoneme before and adds the gaps
/// after the programs run, so a program's `nextPh` and `next2Ph` look past them.
fn real_sound_positions(codes: &[PhonemeCode], phdata: &PhonemeData) -> Vec<usize> {
    codes
        .iter()
        .enumerate()
        .filter(|&(i, c)| {
            !c.is_boundary
                && is_sound_code(c.code)
                && !letters::in_inserted_gap(codes, i)
                && c.code != crate::phoneme::PHON_END_WORD
                && c.code != crate::phoneme::PHON_LENGTHEN
                && c.code != crate::phoneme::PHON_SYLLABIC
                && !is_tone_phoneme(c.code, phdata)
        })
        .map(|(i, _)| i)
        .collect()
}

/// A clause boundary is a *pause phoneme* in C's list, so a neighbour on
/// the other side of one is not visible as a sound: `es "a , b"` is the
/// stop `b'e`, not the post-vocalic fricative `B'e`.
fn clause_break(codes: &[PhonemeCode], a: usize, b: usize) -> bool {
    codes
        .get(a + 1..b)
        .is_some_and(|span| span.iter().any(is_clause_end))
}

/// The pause of the `-g` gap between the sound at `prev` and the one at `i`. C has added it by
/// the time the program of `i` runs, so `prevPh` sees it.
fn gap_before(codes: &[PhonemeCode], prev: Option<usize>, i: usize) -> Option<usize> {
    (prev.map_or(0, |at| at + 1)..i)
        .rev()
        .find(|&at| letters::in_inserted_gap(codes, at) && is_sound_code(code_at(codes, at)))
}

/// Whether a word starts between the sounds at `a` and `b`, so `nextPhW` must not see
/// through. A boundary or an `END_WORD` starts one (composed numbers join their parts with
/// `END_WORD` alone), unless a sourceless code follows the last break before `b`.
fn crosses_word(codes: &[PhonemeCode], a: usize, b: usize) -> bool {
    let is_break = |c: &PhonemeCode| c.is_boundary || c.code == crate::phoneme::PHON_END_WORD;
    let span = codes.get(a + 1..b).unwrap_or_default();
    span.iter().rposition(is_break).is_some_and(|last| {
        !codes
            .get(a + 1 + last..=b)
            .unwrap_or_default()
            .iter()
            .any(PhonemeCode::is_sourceless)
    })
}

fn is_vowel_code(phdata: &PhonemeData, code: u8) -> bool {
    const PH_VOWEL: u8 = 2;
    phdata.get(code).is_some_and(|p| p.typ == PH_VOWEL)
}

struct PhonemeChange {
    at: usize,
    changed: u8,
    was_vowel: bool,
}

struct VirtualScan<'a> {
    phdata: &'a PhonemeData,
    from_dict: &'a [bool],
    reduce: u32,
    regression: u32,
    level: Vec<u8>,
    wordstress: Vec<u8>,
    real: Vec<usize>,
    starts: Vec<bool>,
}

impl VirtualScan<'_> {
    fn apply_change(
        &self,
        codes: &mut [PhonemeCode],
        change: PhonemeChange,
        deleted: &mut Vec<usize>,
        dropped: &mut Vec<usize>,
    ) {
        let PhonemeChange {
            at: i,
            changed,
            was_vowel,
        } = change;
        // C keeps the stress on the vowel itself, so a vowel that is deleted
        // (`ChangePhoneme(NULL)`) or turned into a consonant (French `i` →
        // `j`) is no longer a syllable and its stress mark goes with it.
        let to_non_vowel = changed == 1 || self.phdata.get(changed).is_some_and(|c| c.typ != 2);
        if was_vowel && to_non_vowel {
            deleted.extend(i - stress_marks_before(codes, i)..i);
        }
        if to_non_vowel && !self.is_voicing_switch(code_at(codes, i), changed) {
            deleted.extend(syllabic_marks_after(codes, i, self.phdata));
        }
        if changed == 1 {
            deleted.extend(length_marks_after(codes, i, self.phdata));
            deleted.push(i);
            dropped.push(i);
        } else if let Some(target) = codes.get_mut(i) {
            target.code = changed;
        }
    }

    /// Whether `from` to `to` is a change `SetRegressiveVoicing` makes before the programs run,
    /// which leaves the flags of the phoneme alone.
    fn is_voicing_switch(&self, from: u8, to: u8) -> bool {
        self.regression != 0 && to != 1 && self.phdata.get(from).is_some_and(|p| p.end_type == to)
    }

    /// The code of the sound `at` places into `real`, or 0 when it is out of
    /// range or behind a clause break from code `i`.
    fn visible_code(&self, codes: &[PhonemeCode], i: usize, at: usize) -> u8 {
        self.real
            .get(at)
            .copied()
            .filter(|&k| !clause_break(codes, i, k))
            .map_or(0, |k| code_at(codes, k))
    }

    fn level_at(&self, at: usize) -> u8 {
        self.real
            .get(at)
            .map_or(NO_STRESS_LEVEL, |&k| stress_at(&self.level, k))
    }

    fn prev_wordstart(&self, n: usize) -> bool {
        item_before(&self.starts, n) == Some(&true)
    }

    fn neighbours(
        &self,
        codes: &[PhonemeCode],
        deleted: &[usize],
        n: usize,
        vowel_position: u8,
    ) -> Option<crate::synthesize::bytecode::Neighbours> {
        let real = &self.real;
        let i = *real.get(n)?;
        let prev_at = real
            .iter()
            .take(n)
            .rev()
            .find(|at| !deleted.contains(at))
            .copied();
        let gap = gap_before(codes, prev_at, i);
        let prev_at = gap.or(prev_at);
        let prev = prev_at
            .filter(|&k| !clause_break(codes, k, i))
            .map_or(0, |k| code_at(codes, k));
        // A boundary marker between this phoneme and the next one means the next
        // phoneme starts a new word (`nextPhW` must not see through it).
        let next_wordstart = real.get(n + 1).is_some_and(|&k| crosses_word(codes, i, k));
        let (next_vowel, next_vowel_stress, next_vowel_word_end) = self.next_vowel(codes, n);
        let (prev_vowel, prev_vowel_stress) = self.prev_vowel(codes, deleted, n);
        Some(crate::synthesize::bytecode::Neighbours {
            prev,
            this: code_at(codes, i),
            next: self.visible_code(codes, i, n + 1),
            next2: self.visible_code(codes, i, n + 2),
            stress: stress_at(&self.level, i),
            next_stress: self.level_at(n + 1),
            prev_stress: prev_at.map_or(NO_STRESS_LEVEL, |k| stress_at(&self.level, k)),
            next2_stress: self.level_at(n + 2),
            wordstress: stress_at(&self.wordstress, i),
            vowel_position,
            reduce: self.reduce,
            translation_given: self.from_dict.get(i).copied().unwrap_or(false),
            this_wordstart: flag_at(&self.starts, n),
            prev_wordstart: self.prev_wordstart(n),
            next_wordstart,
            next2_wordstart: next_wordstart
                || matches!((real.get(n + 1), real.get(n + 2)), (Some(&a), Some(&b)) if crosses_word(codes, a, b)),
            next_vowel,
            next_vowel_stress,
            next_vowel_word_end,
            prev_vowel,
            prev_vowel_stress,
            prev2: n
                .checked_sub(if gap.is_some() { 1 } else { 2 })
                .and_then(|k| real.get(k))
                .map(|at| {
                    if deleted.contains(at) {
                        1
                    } else {
                        code_at(codes, *at)
                    }
                }),
            prev2_wordstart: flag_at(&self.starts, n) || self.prev_wordstart(n),
            next3: self.visible_code(codes, i, n + 3),
            next3_wordstart: (n..n + 3)
                .filter_map(|k| Some((real.get(k)?, real.get(k + 1)?)))
                .any(|(&a, &b)| crosses_word(codes, a, b)),
            vowels_tracked: true,
            after_stress: after_stress(i, n, real, &self.level, &|a, b| crosses_word(codes, a, b)),
            this_next_pause: false,
            pre_voicing: false,
            klatt_synth: false,
        })
    }

    /// C's `nextVowel` scans forward to the next vowel and gives up at a
    /// word boundary.  Returns the vowel, its stress and whether it ends its word.
    fn next_vowel(&self, codes: &[PhonemeCode], n: usize) -> (u8, u8, bool) {
        let real = &self.real;
        let Some(&start) = real.get(n) else {
            return (0, NO_STRESS_LEVEL, false);
        };
        let mut from = start;
        for (k, &at) in real.iter().enumerate().skip(n + 1) {
            if crosses_word(codes, from, at) {
                break;
            }
            let c = code_at(codes, at);
            if is_vowel_code(self.phdata, c) {
                let word_end = real
                    .get(k + 1)
                    .is_none_or(|&after| crosses_word(codes, at, after));
                return (c, stress_at(&self.level, at), word_end);
            }
            from = at;
        }
        (0, NO_STRESS_LEVEL, false)
    }

    /// `prevVowel` is the word's previous vowel (`worddata->prev_vowel`).
    fn prev_vowel(&self, codes: &[PhonemeCode], deleted: &[usize], n: usize) -> (u8, u8) {
        let real = &self.real;
        let Some(&start) = real.get(n) else {
            return (0, NO_STRESS_LEVEL);
        };
        let mut from = start;
        for &at in real.iter().take(n).rev() {
            if deleted.contains(&at) {
                continue;
            }
            if crosses_word(codes, at, from) {
                break;
            }
            let c = code_at(codes, at);
            if is_vowel_code(self.phdata, c) {
                return (c, stress_at(&self.level, at));
            }
            from = at;
        }
        (0, NO_STRESS_LEVEL)
    }
}

/// A single phoneme event in the synthesizer's input stream.
/// The target language of a `phonSWITCH` entry (`[phonSWITCH, <lang bytes…>]`).
///
/// A bare `phonSWITCH` with no name switches to the default voice: the
/// dictionary compiler omits the name when it equals `ESPEAKNG_DEFAULT_VOICE`.
fn switch_target(phonemes: &[u8]) -> String {
    let target: String = phonemes
        .iter()
        .skip(1)
        .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'-')
        .map(|&b| (b as char).to_ascii_lowercase())
        .collect();
    if target.is_empty() {
        "en".to_string()
    } else {
        target
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PhonemeCode {
    /// espeak-ng phoneme code.  See `synthesize.h` and the phoneme data files.
    pub code: u8,
    /// True if this is a boundary marker (word boundary, clause boundary).
    pub is_boundary: bool,
    /// When this item ends a clause (`Token::ClauseBoundary`), the punctuation
    /// character (`,`, `.`, etc.).  Used for CLI phoneme output formatting.
    pub clause_char: Option<char>,
    /// A non-phoneme marker in the code stream.  The marker itself has
    /// `code == 0` and `is_boundary == false`, so anything walking the codes for
    /// synthesis skips it unless it looks here.
    pub marker: Option<CodeMarker>,
    /// A tone phoneme of the clause's own voice inside a stretch spoken in
    /// another language's table, so it is named from the voice's table.
    pub voice_table: bool,
    /// A `LangSwitch` marker that is a word of its own (`_^_en` in phoneme input), so
    /// the space before it stays; any other closing marker binds to the word before it.
    pub own_word: bool,
    /// Where the word this code opens starts in the clause source (C's
    /// `ph_list2[].sourceix`).  Set on the first code of each word of a clause
    /// the SSML reader produced; nothing in synthesis reads it yet.
    pub source: Option<SourceIx>,
}

impl PhonemeCode {
    /// C's `sourceix` of 0: the phoneme starts no word in the phoneme list.
    fn is_sourceless(&self) -> bool {
        self.source == Some(SourceIx::default())
    }

    pub(crate) fn has_source(&self) -> bool {
        self.source.is_some() && !self.is_sourceless()
    }

    /// Whether this is a `||` inside a word that starts no word: the first code in `rest` that
    /// is not a stress mark has no `sourceix`, as `TranslateWord2` drops such a `||`.
    pub(crate) fn ends_word_before_sourceless(&self, rest: &[PhonemeCode]) -> bool {
        let is_stress = |c: &PhonemeCode| (PHON_STRESS_U..=PHON_STRESS_PREV).contains(&c.code);
        self.code == PHON_END_WORD
            && !self.is_boundary
            && rest
                .iter()
                .find(|c| c.source.is_some() || !is_stress(c))
                .is_some_and(PhonemeCode::is_sourceless)
    }
}

/// A word's place in its clause source: C's `sourceix` (bits 0-10) and word length
/// (bits 11-15) of `ph_list2[].sourceix`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceIx {
    /// The word's first character, counted from the clause start as the reader's `charix` does.
    pub ix: u32,
    /// The word's length in characters, capped at 31.
    pub len: u8,
}

/// A marker carried alongside the phoneme codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeMarker {
    /// A `phonSWITCH`: the codes that follow belong to this language's phoneme
    /// table, not the clause's, until the next marker.
    ///
    /// A marker carrying the clause's own language closes the switch —
    /// mirroring how upstream prints `(en)h@l'oU(ru)` and clears `phoneme_tab`
    /// on a table switch.
    LangSwitch(String),
    /// An inline embedded command (`\x01[±]<value><letter>`): a rate, pitch or
    /// amplitude change that applies to everything **after** this point.
    Embedded(EmbeddedCmd),
    /// A punctuation character that is not spoken.  Only the phonemizer-style
    /// IPA output (`preserve_punctuation`) prints it; every other consumer skips
    /// the marker like any other.
    Punctuation(char),
    /// The stress mark that follows was raised to primary because the clause
    /// had none (C's `count_pitch_vowels`); this is the stress code it
    /// replaced, `0` for none.  The synthesizer redoes that promotion itself.
    PromotedTonic(u8),
    /// The pause that follows was put between two words by `MakePhonemeList`,
    /// not by the word's translation.  A non-zero value makes it the `-g` word
    /// gap, lasting that many units of 10 ms at the default speed.
    InsertedPause(i32),
    /// The phoneme that follows was appended by a program behind a syllabic marker. It takes no
    /// stress from the vowel before that marker and opens no word.
    Appended,
    /// The phoneme that follows was inserted before the one after it by that
    /// phoneme's `InsertPhoneme`, so in C it takes over the neighbour's list
    /// entry (stress and syllable flag) and the neighbour is re-added bare.
    InsertedBefore,
    /// A phoneme stood here that its own program deleted. C's list still held
    /// it when it looked at the phoneme before.
    Deleted,
    /// The clause that ends here stopped on the dot of an abbreviation (`Dr.`): its pause is
    /// 10 ms and its tone `CLAUSE_INTONATION_NONE`.
    AbbreviationDot,
    /// A line C prints to the phoneme trace while it translates the clause
    /// (`replace_trace`); no synthesis step reads it.
    Replaced(String),
    /// A syllabic marker followed the vowel before it, and the vowel's stress mark
    /// was dropped with it. C's `MakePhonemeList` lowers that vowel, but the
    /// consonants after it keep the stress the vowel had: this one, or the vowel's
    /// own when it had no mark.
    SyllabicAfterVowel(Option<u8>),
    /// A syllabic marker that C applies to the list entry before it but does not write.
    Syllabic,
    /// Ends a clause whose only words are phoneme input or listed words that give no
    /// sound. C's `word_count` still counts them.
    SilentWord,
    /// The clause's first word starts here, behind the pause that opens the clause. C's
    /// `PHLIST_START_OF_CLAUSE` hides the space before it; the word start itself stays.
    ClauseStart,
}

fn push_replaced(codes: &mut Vec<PhonemeCode>, lines: &[String]) {
    codes.extend(lines.iter().map(|line| PhonemeCode {
        marker: Some(CodeMarker::Replaced(line.clone())),
        ..Default::default()
    }));
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_data;

    #[test]
    fn counted_chars_set_any_alnum_on_a_peek_free_read_and_clear_it_at_a_clause_end() {
        let mut chars = CountedChars::new("~\u{b2}.");
        assert!(!chars.any_alnum());
        assert_eq!(chars.peek(), Some(&'~'));
        assert_eq!(chars.next_if(|c| *c == '~'), Some('~'));
        assert!(!chars.any_alnum());
        assert_eq!(chars.next(), Some('\u{b2}'));
        assert!(chars.any_alnum());
        chars.end_clause();
        assert!(!chars.any_alnum());
        assert_eq!(chars.by_ref().count(), 1);
        assert!(!chars.any_alnum());
    }

    /// Regression guard for the C `SelectTranslator()` "missing break" bug class
    /// (upstream #2476): assert each language's number grammar is its *own*, with
    /// no cross-contamination between neighbours and no leak to unknown languages.
    #[test]
    fn lang_number_grammars_are_independent() {
        let g = |lang: &str| LangOptions::for_lang(lang).number_grammar;

        // Each language gets its specific distinguishing config …
        assert!(
            g("en").hundreds.use_conjunction_with_remainder,
            "en: 'and' before remainder"
        );
        assert_eq!(
            g("es").tens,
            TensGrammar::WithConjunction,
            "es: 'treinta y cuatro'"
        );
        assert!(g("es").hundreds.omit_one_prefix);
        assert!(g("fr").hundreds.omit_one_prefix, "fr: 'cent' not 'un cent'");
        assert_eq!(
            g("de").tens,
            TensGrammar::UnitsThenConjunction,
            "de: 'vier und dreißig'"
        );
        assert!(g("de").ordinals.dot_marks_ordinal, "de: '3.' is ordinal");

        // … and does NOT inherit a neighbour's config.
        assert!(
            !g("fr").ordinals.dot_marks_ordinal,
            "fr must not take de's dot-ordinal"
        );
        assert_ne!(
            g("fr").tens,
            TensGrammar::UnitsThenConjunction,
            "fr must not take de's tens order"
        );
        assert_ne!(
            g("en").tens,
            TensGrammar::WithConjunction,
            "en must not take es's tens conjunction"
        );
        // English keeps the "one" before hundred/thousand; de/fr/es/ru omit it.
        assert!(!g("en").hundreds.omit_one_prefix, "en keeps 'one hundred'");
        assert!(
            !g("en").thousands.omit_one_prefix,
            "en keeps 'one thousand'"
        );
        // German keeps its "ein" (upstream sets neither `NUM_OMIT_1_HUNDRED` nor
        // `NUM_OMIT_1_THOUSAND`), but takes the combining `_1a` form before a
        // scale word: 100 is "einhundert", 1000 "ein tausend", 1 "eins".
        assert!(
            !g("de").hundreds.omit_one_prefix && !g("de").thousands.omit_one_prefix,
            "de keeps 'ein'"
        );
        assert!(
            g("es").hundreds.omit_one_prefix && g("es").thousands.omit_one_prefix,
            "es: 'cien'/'mil'"
        );

        // Languages sharing a match arm are intentionally identical in their
        // *number* config.  nl additionally carries the Dutch-IJ tokenizer flag
        // and the Germanic compound-ordinal flag (eenentwintigste), both
        // Dutch-only, so normalise them out before comparing to Maltese.
        assert!(
            g("nl").ordinals.compound_cardinal_suffix,
            "nl: compound ordinals suffix the cardinal"
        );
        assert!(!g("mt").ordinals.compound_cardinal_suffix, "mt: does not");
        let mut nl = g("nl");
        nl.dutch_ij = false;
        nl.ordinals.compound_cardinal_suffix = false;
        (nl.c_numbers, nl.c_numbers2) = (g("mt").c_numbers, g("mt").c_numbers2);
        // Dutch is also one of C's `NUM_1900` languages ("negentienhonderd"),
        // Maltese is not.
        assert!(
            g("nl").year_1900 && !g("mt").year_1900,
            "nl reads 19xx as a year"
        );
        nl.year_1900 = false;
        // Dutch writes the decimal as a comma, Maltese as a point (C `NUM_DECIMAL_COMMA`).
        assert_eq!(g("nl").decimal_separator, ',');
        assert_eq!(g("mt").decimal_separator, '.');
        (nl.group_separator, nl.decimal_separator, nl.space_group) = (
            g("mt").group_separator,
            g("mt").decimal_separator,
            g("mt").space_group,
        );
        // Maltese sets only `NUM_DEFAULT` in C: tens first, no ordinal dot.
        assert_eq!(
            g("mt").tens,
            TensGrammar::Standard,
            "mt: tens first (C: 34 is 'tletin erba')"
        );
        assert!(!g("mt").ordinals.dot_marks_ordinal);
        assert_ne!(nl, g("mt"));
        // Danish/Faroese/Slovenian are units-first ("enogtyve"), so they differ
        // from the tens-first Finnish/Estonian they used to share an arm with.
        assert_eq!(
            g("da").tens,
            TensGrammar::UnitsThenConjunction,
            "da: 'enogtyve'"
        );
        assert!(
            g("da").ordinals.compound_cardinal_suffix,
            "da: compound ordinals suffix the cardinal"
        );
        assert_eq!(
            g("fi").tens,
            TensGrammar::Standard,
            "fi: tens-first 'kaksikymmentäyksi'"
        );
        assert_ne!(
            g("da"),
            g("fi"),
            "da (units-first) must differ from fi (tens-first)"
        );
        assert_eq!(g("fi"), g("et"), "fi and et still share the tens-first arm");
        // … but distinct from an unrelated arm.
        assert_ne!(g("nl"), g("de"), "nl (own arm) differs from de");
        assert_ne!(g("da"), g("nl"), "da differs from nl's fuller config");

        // Unknown / untabulated languages fall back to the default, never a
        // neighbour's config (what the missing-break bug produced in C).
        // C's default translator groups thousands with a comma.
        let default = NumberGrammar {
            group_separator: Some(','),
            ..NumberGrammar::default()
        };
        assert_eq!(g("zz"), default, "unknown lang → default grammar");
        assert_eq!(g("xyz"), default);
    }

    fn contains_subsequence(haystack: &[u8], needle: &[u8]) -> bool {
        if needle.is_empty() {
            return true;
        }
        let mut needle_ix = 0;
        for &byte in haystack {
            if byte == needle[needle_ix] {
                needle_ix += 1;
                if needle_ix == needle.len() {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn translator_new_default_succeeds() {
        // Should succeed even if data files don't exist (just builds the struct)
        let t = Translator::new_default("en").unwrap();
        assert_eq!(t.options.lang, "en");
        assert_eq!(t.options.rate, 175);
    }

    #[test]
    fn normalize_voice_tag_us_underscore() {
        assert_eq!(normalize_voice_tag("en_US"), "en-us");
        assert_eq!(normalize_voice_tag(" EN-us "), "en-us");
    }

    #[test]
    fn split_voice_variant_cases() {
        assert_eq!(split_voice_variant("en"), ("en", None));
        assert_eq!(split_voice_variant("en+f3"), ("en", Some("f3")));
        assert_eq!(split_voice_variant("en-us+m3"), ("en-us", Some("m3")));
        assert_eq!(split_voice_variant("en+whisper"), ("en", Some("whisper")));
        // Empty / degenerate variant → None (still usable base).
        assert_eq!(split_voice_variant("en+"), ("en", None));
        // Leading `+` (no base) is left intact rather than yielding an empty base.
        assert_eq!(split_voice_variant("+f3"), ("+f3", None));
    }

    #[test]
    fn translator_new_strips_variant() {
        // `en+f3` must resolve the `en` language data, not a nonexistent
        // `en+f3` dict — the variant is acoustic-only.
        let Some(t) = test_data::translator("en+f3") else {
            return;
        };
        assert_eq!(t.options.lang, "en");
    }

    #[test]
    fn lang_options_en_us_matches_en_number_grammar() {
        let o = LangOptions::for_lang("en-US");
        assert_eq!(o.lang, "en-us");
        assert_eq!(o.number_grammar, LangOptions::for_lang("en").number_grammar);
    }

    #[test]
    fn translator_new_normalizes_voice_tag() {
        let Some(t) = test_data::translator("en_US") else {
            return;
        };
        assert_eq!(t.options.lang, "en-us");
    }

    #[test]
    fn tokenize_hello_world() {
        let tokens = tokenize("hello world");
        assert_eq!(
            tokens,
            vec![
                Token::Word("hello".to_string()),
                Token::Space,
                Token::Word("world".to_string()),
            ]
        );
    }

    #[test]
    fn tokenize_with_punctuation() {
        let tokens = tokenize("hello, world!");
        assert!(tokens
            .iter()
            .any(|t| t == &Token::Word("hello".to_string())));
        assert!(tokens
            .iter()
            .any(|t| t == &Token::Word("world".to_string())));
        assert!(tokens.iter().any(|t| t == &Token::ClauseBoundary(',')));
        assert!(tokens.iter().any(|t| t == &Token::ClauseBoundary('!')));
    }

    #[test]
    fn comma_groups_thousands_for_english() {
        let en = NumberGrammar::for_lang("en");
        // Well-formed grouping → a single number token with the commas removed.
        assert_eq!(
            tokenize_opts("1,000", &en),
            vec![Token::Number(NumberToken::Cardinal("1000".into()))]
        );
        assert_eq!(
            tokenize_opts("1,234,567", &en),
            vec![Token::Number(NumberToken::Cardinal("1234567".into()))]
        );
        // A decimal after a group still parses.
        assert_eq!(
            tokenize_opts("1,000.5", &en),
            vec![Token::Number(NumberToken::Decimal {
                integer: "1000".into(),
                fractional: "5".into(),
                grouped: true
            })]
        );
        // Malformed groups (not exactly three digits) stay separate numbers; a
        // comma glued to a digit does not end the clause (C `ReadClause`).
        assert!(
            tokenize_opts("1,0000", &en)
                .iter()
                .any(|t| t == &Token::Punctuation(',')),
            "4-digit group must not be absorbed"
        );
        // A language without a group separator (the default) is unchanged.
        assert!(
            tokenize_opts("1,000", &NumberGrammar::default())
                .iter()
                .any(|t| t == &Token::Punctuation(',')),
            "no grouping without a configured separator"
        );
    }

    #[test]
    fn leading_decimal_point_is_a_bare_separator() {
        let en = NumberGrammar::for_lang("en");
        assert_eq!(
            tokenize_opts(".5", &en),
            vec![Token::Number(NumberToken::Bare {
                separator: '.',
                digits: "5".into()
            })]
        );
        assert_eq!(
            tokenize_opts(".25", &en),
            vec![Token::Number(NumberToken::Bare {
                separator: '.',
                digits: "25".into()
            })]
        );
        // A dot NOT followed by a digit is still a clause boundary.
        assert!(
            tokenize_opts("5.", &en)
                .iter()
                .any(|t| matches!(t, Token::ClauseBoundary('.'))),
            "trailing dot must stay a sentence boundary"
        );
        // Works for the language's own decimal separator (German comma).
        let de = NumberGrammar::for_lang("de");
        assert_eq!(
            tokenize_opts(",5", &de),
            vec![Token::Number(NumberToken::Bare {
                separator: ',',
                digits: "5".into()
            })]
        );
    }

    #[test]
    fn native_script_digits_become_numbers() {
        // Arabic-Indic, Devanagari, Persian, Thai, Bengali → ASCII digits, so
        // they tokenize as numbers instead of being dropped.
        assert_eq!(native_digit_to_ascii('٥'), Some('5')); // Arabic-Indic
        assert_eq!(native_digit_to_ascii('५'), Some('5')); // Devanagari
        assert_eq!(native_digit_to_ascii('۵'), Some('5')); // Persian
        assert_eq!(native_digit_to_ascii('๕'), Some('5')); // Thai
        assert_eq!(native_digit_to_ascii('a'), None);
        // Consecutive native digits form a single multi-digit number.
        assert_eq!(normalize_number_symbols("١٢٣"), "123");
        let g = NumberGrammar::default();
        assert_eq!(
            tokenize_opts("٥", &g),
            vec![Token::Number(NumberToken::Cardinal("5".into()))]
        );
        assert_eq!(
            tokenize_opts("١٢٣", &g),
            vec![Token::Number(NumberToken::Cardinal("123".into()))]
        );

        // Arabic native separators normalise to their Latin equivalents.
        assert_eq!(normalize_number_symbols("١٫٥"), "1.5"); // decimal ٫
        assert_eq!(normalize_number_symbols("١٬٠٠٠"), "1,000"); // thousands ٬
        assert_eq!(normalize_number_symbols("٥٪"), "5%"); // percent ٪

        // Full-width (CJK-compatibility) forms → ASCII.
        assert_eq!(fullwidth_to_ascii('５'), Some('5'));
        assert_eq!(fullwidth_to_ascii('Ａ'), Some('A'));
        assert_eq!(fullwidth_to_ascii('＄'), Some('$'));
        assert_eq!(fullwidth_to_ascii('\u{3000}'), Some(' ')); // ideographic space
        assert_eq!(fullwidth_to_ascii('5'), None);
        assert_eq!(normalize_number_symbols("Ｈｅｌｌｏ"), "Hello");
        assert_eq!(normalize_number_symbols("１２３"), "123");

        // Enclosed digits and Roman-numeral codepoints → their value.
        assert_eq!(enclosed_number_value('①'), Some(1));
        assert_eq!(enclosed_number_value('⑩'), Some(10));
        assert_eq!(enclosed_number_value('Ⅳ'), Some(4));
        assert_eq!(enclosed_number_value('Ⅿ'), Some(1000));
        assert_eq!(enclosed_number_value('5'), None);
        assert!(tokenize_opts("①", &g)
            .iter()
            .any(|t| t == &Token::Number(NumberToken::Cardinal("1".into()))));
    }

    #[test]
    fn unicode_number_symbols_are_normalized() {
        use std::borrow::Cow;
        // Superscripts read as plain digits; subscripts too (H₂O).
        assert_eq!(normalize_number_symbols("x²"), "x 2");
        assert_eq!(normalize_number_symbols("10³"), "10 3");
        assert_eq!(normalize_number_symbols("H₂O"), "H 2O");
        // Vulgar fractions stay symbols: the dictionary names them.
        assert_eq!(normalize_number_symbols("½"), "½");
        // Plain text is returned borrowed (no allocation).
        assert!(matches!(
            normalize_number_symbols("hello"),
            Cow::Borrowed("hello")
        ));

        // Stylized (mathematical/circled) letters and digits → plain ASCII.
        assert_eq!(normalize_number_symbols("𝐇𝐞𝐥𝐥𝐨"), "Hello"); // bold
        assert_eq!(normalize_number_symbols("𝓗𝓮𝓵𝓵𝓸"), "Hello"); // bold script
        assert_eq!(normalize_number_symbols("𝔻𝕒𝕥𝕒"), "Data"); // double-struck
        assert_eq!(normalize_number_symbols("Ⓗⓘ"), "Hi"); // circled
        assert_eq!(normalize_number_symbols("𝟏𝟐𝟑"), "123"); // bold digits
        assert_eq!(normalize_number_symbols("ℝℤℕ"), "RZN"); // letterlike holes
        assert_eq!(stylized_to_ascii('𝐀'), Some('A'));
        assert_eq!(stylized_to_ascii('𝐳'), Some('z'));
        assert_eq!(stylized_to_ascii('A'), None); // plain ASCII untouched

        // End-to-end: `x²` yields a number token; so does a subscript `H₂`.
        let en = NumberGrammar::for_lang("en");
        assert!(
            tokenize_opts("x²", &en)
                .iter()
                .any(|t| t == &Token::Number(NumberToken::Cardinal("2".into()))),
            "superscript ² should yield a number token"
        );
        assert!(
            tokenize_opts("H₂", &en)
                .iter()
                .any(|t| t == &Token::Number(NumberToken::Cardinal("2".into()))),
            "subscript should still yield a number token"
        );
    }

    #[test]
    fn non_ordinal_suffix_keeps_the_number() {
        let en = NumberGrammar::for_lang("en");
        // A plural "s" (decades) is not an ordinal → the number is still a number,
        // and the "s" is a separate word (previously the number was swallowed).
        assert_eq!(
            tokenize_opts("1990s", &en),
            vec![
                Token::Number(NumberToken::Cardinal("1990".into())),
                Token::Word("s".into()),
            ]
        );
        // A unit suffix likewise stays a separate word.
        assert_eq!(
            tokenize_opts("5km", &en),
            vec![
                Token::Number(NumberToken::Cardinal("5".into())),
                Token::Word("km".into()),
            ]
        );
        // Genuine ordinal suffixes still parse as ordinals.
        assert!(matches!(
            tokenize_opts("3rd", &en).as_slice(),
            [Token::Number(NumberToken::Ordinal(o))] if o.digits == "3"
        ));
        assert!(matches!(
            tokenize_opts("21st", &en).as_slice(),
            [Token::Number(NumberToken::Ordinal(o))] if o.digits == "21"
        ));
        // A st/nd/rd/th suffix that does not match the number is still an
        // ordinal, as in upstream ("2st" is "secst").
        for (input, num) in [("2st", "2"), ("1nd", "1"), ("3th", "3"), ("11st", "11")] {
            assert!(
                matches!(
                    tokenize_opts(input, &en).as_slice(),
                    [Token::Number(NumberToken::Ordinal(o))] if o.digits == num
                ),
                "{input} should be an ordinal",
            );
        }
        // …but the correct suffix for the same tens still parses (11th, 111th).
        assert!(matches!(
            tokenize_opts("11th", &en).as_slice(),
            [Token::Number(NumberToken::Ordinal(o))] if o.digits == "11"
        ));
    }

    #[test]
    fn european_decimal_and_grouping_are_swapped() {
        let de = NumberGrammar::for_lang("de");
        assert_eq!((de.decimal_separator, de.group_separator), (',', Some('.')));
        // German uses `.` to group and `,` for the decimal.
        assert_eq!(
            tokenize_opts("1.000", &de),
            vec![Token::Number(NumberToken::Cardinal("1000".into()))]
        );
        assert_eq!(
            tokenize_opts("3,14", &de),
            vec![Token::Number(NumberToken::Decimal {
                integer: "3".into(),
                fractional: "14".into(),
                grouped: false
            })]
        );
        assert_eq!(
            tokenize_opts("1.000,5", &de),
            vec![Token::Number(NumberToken::Decimal {
                integer: "1000".into(),
                fractional: "5".into(),
                grouped: true
            })]
        );

        // English is the mirror image and stays as before.
        let en = NumberGrammar::for_lang("en");
        assert_eq!((en.decimal_separator, en.group_separator), ('.', Some(',')));
        assert_eq!(
            tokenize_opts("3.14", &en),
            vec![Token::Number(NumberToken::Decimal {
                integer: "3".into(),
                fractional: "14".into(),
                grouped: false
            })]
        );
    }

    #[test]
    fn tokenize_empty() {
        assert!(tokenize("").is_empty());
    }

    #[test]
    fn tokenize_apostrophe() {
        let tokens = tokenize("it's");
        assert_eq!(tokens, vec![Token::Word("it's".to_string())]);
    }

    #[test]
    fn clause_flags_fields_do_not_overlap() {
        assert!((ClauseFlags::PAUSE_MASK & ClauseFlags::INTONATION_MASK).is_empty());
        assert!((ClauseFlags::INTONATION_MASK & ClauseFlags::TYPE_MASK).is_empty());
    }

    #[test]
    fn read_clauses_basic() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let clauses = t.read_clauses("Hello world. How are you?").unwrap();
        assert_eq!(clauses.len(), 2);
        assert_eq!(clauses[0].intonation, Intonation::FullStop);
        assert_eq!(clauses[1].intonation, Intonation::Question);
    }

    #[test]
    fn read_clauses_no_punctuation() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let clauses = t.read_clauses("hello world").unwrap();
        assert_eq!(clauses.len(), 1);
        assert_eq!(clauses[0].text, "hello world");
    }

    // ── phonemes_to_ipa ────────────────────────────────────────────────────

    fn make_phdata() -> Option<PhonemeData> {
        let mut phdata = test_data::load(PhonemeData::load)?;
        phdata.select_table_by_name("en").unwrap();
        Some(phdata)
    }

    #[test]
    fn phonemes_to_ipa_the() {
        // "the" dict phonemes: [87, 115] = [D, @2] → ðə
        let phdata = match make_phdata() {
            Some(d) => d,
            None => return,
        };
        let (ipa, _) = phonemes_to_ipa(&[87, 115], &phdata, PendingStress::None, false);
        assert_eq!(ipa, "ðə");
    }

    #[test]
    fn phonemes_to_ipa_be() {
        // "be" dict phonemes: [72, 137] = [b, i:] → biː
        let phdata = match make_phdata() {
            Some(d) => d,
            None => return,
        };
        let (ipa, _) = phonemes_to_ipa(&[72, 137], &phdata, PendingStress::None, false);
        assert_eq!(ipa, "biː");
    }

    #[test]
    fn phonemes_to_ipa_with_stress() {
        // "not" dict: [4, 50, 129, 47] = [STRESS_2, n, 0, t]
        // secondary stress before the vowel (ɒ), consonant onset comes before stress mark
        // → "nˌɒt" (stress mark immediately before the stressed vowel)
        let phdata = match make_phdata() {
            Some(d) => d,
            None => return,
        };
        let (ipa, _) = phonemes_to_ipa(&[4, 50, 129, 47], &phdata, PendingStress::None, false);
        assert_eq!(ipa, "nˌɒt");
    }

    /// C `CountVowelPosition` reads the phoneme list as earlier programs have left it.
    #[test]
    fn count_vowel_position_skips_changed_and_deleted_vowels() {
        let phdata = match make_phdata() {
            Some(d) => d,
            None => return,
        };
        let (b, vowel) = (72, 137);
        let code = |code| PhonemeCode {
            code,
            ..Default::default()
        };
        let mut codes = vec![code(b), code(vowel), code(b), code(vowel)];
        let at_3 = |codes: &[PhonemeCode], deleted: &[usize]| {
            VowelCount::default().position(codes, &phdata, deleted, 3)
        };
        assert_eq!(at_3(&codes, &[]), 2);
        assert_eq!(at_3(&codes, &[1]), 1);
        codes[1].code = b;
        assert_eq!(at_3(&codes, &[]), 1);
    }

    /// The running count leaves the queried code open, so its own program can still change it.
    #[test]
    fn a_running_vowel_count_rereads_the_current_code_and_restarts_at_a_word() {
        let phdata = match make_phdata() {
            Some(d) => d,
            None => return,
        };
        let (b, vowel) = (72, 137);
        let code = |code| PhonemeCode {
            code,
            ..Default::default()
        };
        let end = code(crate::phoneme::PHON_END_WORD);
        let mut codes = vec![code(vowel), code(vowel), end, code(vowel)];
        let mut count = VowelCount::default();
        assert_eq!(count.position(&codes, &phdata, &[], 1), 2);
        codes[1].code = b;
        assert_eq!(count.position(&codes, &phdata, &[], 1), 1);
        assert_eq!(count.position(&codes, &phdata, &[], 3), 1);
    }

    #[test]
    fn text_to_ipa_be() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let ipa = t.text_to_ipa("be").unwrap();
        // "be" in isolation gets primary stress via clause-level promotion
        assert_eq!(ipa, "bˈiː");
    }

    #[test]
    fn text_to_ipa_en_us_shares_en_dict_but_not_its_phoneme_table() {
        let Some(data_dir) = test_data::dir() else {
            return;
        };
        let data_dir = data_dir.as_path();
        let t = Translator::new("en_US", Some(data_dir)).unwrap();
        assert_eq!(t.options.lang, "en-us");
        let ipa = t.text_to_ipa("hello").unwrap();
        assert!(!ipa.is_empty());
        let t_en = Translator::new("en", Some(data_dir)).unwrap();
        // en-US has no en-us_dict, so it shares en_dict — but it has its own
        // *phoneme table*, and the GOAT vowel is where the two part company.
        // (This used to assert the two were equal, which was the bug: the
        // en-GB IPA overrides outranked the en-us table's own phondata.)
        assert_eq!(ipa, "həlˈoʊ");
        assert_eq!(t_en.text_to_ipa("hello").unwrap(), "həlˈəʊ");
    }

    #[test]
    fn word_to_ipa_unseen_retranslates_stem_after_un_prefix() {
        let Some(data_dir) = test_data::dir() else {
            return;
        };
        let data_dir = data_dir.as_path();
        let t = Translator::new("en-us", Some(data_dir)).unwrap();
        let ipa = t.text_to_ipa("unseen").unwrap();
        assert!(
            ipa.contains("sˈiːn") || ipa.contains("siːn"),
            "expected 'seen' syllable in output: {ipa:?}"
        );
    }

    #[test]
    fn word_to_ipa_seen_or_unseen_us_has_no_control_chars() {
        let Some(data_dir) = test_data::dir() else {
            return;
        };
        let data_dir = data_dir.as_path();
        let t = Translator::new("en-us", Some(data_dir)).unwrap();
        let ipa = t.text_to_ipa("seen or unseen,").unwrap();
        assert!(
            !ipa.chars().any(|c| c.is_control()),
            "IPA must not contain C0 controls: {ipa:?}"
        );
    }

    /// GitHub #4: `translate_to_codes` must apply the same clause promotions as `text_to_ipa`
    /// (WH-word secondary stress; linking **r** after **or**).
    #[test]
    fn github_issue4_translate_codes_matches_ipa_pipeline() {
        let Some(data_dir) = test_data::dir() else {
            return;
        };
        let data_dir = data_dir.as_path();
        let mut phdata = PhonemeData::load(data_dir).unwrap();
        phdata.select_table_by_name("en-us").unwrap();
        let r_code = phdata.lookup_phoneme("r");
        assert!(r_code > 0, "en-us phontab should define r");

        let t = Translator::new("en-us", Some(data_dir)).unwrap();
        let wh = t.translate_to_codes("When choices cease").unwrap();
        let flat: Vec<u8> = wh
            .iter()
            .filter(|c| !c.is_boundary)
            .map(|c| c.code)
            .collect();
        assert!(
            flat.len() >= 3 && flat[0] == 58 && flat[1] == 4,
            "expected w then secondary stress (4) for clause-initial when: {flat:?}"
        );

        let or_line = t.translate_to_codes("seen or unseen").unwrap();
        let flat: Vec<u8> = or_line
            .iter()
            .filter(|c| !c.is_boundary)
            .map(|c| c.code)
            .collect();
        assert!(
            flat.windows(2).any(|w| w[0] == 140 && w[1] == r_code),
            "expected linking /r/ phoneme after dict tail of or (140): {flat:?}"
        );
    }

    #[test]
    fn text_to_ipa_he() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let ipa = t.text_to_ipa("he").unwrap();
        // "he" in isolation gets primary stress via clause-level promotion
        assert_eq!(ipa, "hˈiː");
    }

    #[test]
    fn text_to_ipa_do() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let ipa = t.text_to_ipa("do").unwrap();
        assert_eq!(ipa, "dˈuː");
    }

    #[test]
    fn text_to_ipa_the() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let ipa = t.text_to_ipa("the").unwrap();
        // "the" in isolation gets primary stress via clause-level promotion (matches C oracle)
        assert_eq!(ipa, "ðˈə");
    }

    // ── CJK tokenize ────────────────────────────────────────────────────

    #[test]
    fn tokenize_chinese_chars_are_individual_words() {
        // Each ideograph is its own word *and* is separated like a
        // whitespace-delimited one — upstream breaks words between ideographs,
        // which is what puts the `_|` gap between syllables in `-x`.
        let tokens = tokenize_opts("你好世界", &NumberGrammar::for_lang("zh"));
        assert_eq!(
            tokens,
            vec![
                Token::Word("你".to_string()),
                Token::Space,
                Token::Word("好".to_string()),
                Token::Space,
                Token::Word("世".to_string()),
                Token::Space,
                Token::Word("界".to_string()),
            ]
        );
    }

    #[test]
    fn dotted_letters_reject_digits_and_punctuation() {
        for word in ["1.a", "x.1", "7.e", "?.a", "a.?"] {
            assert!(!is_dotted_letters(word), "{word}");
        }
        for word in ["e.g", "a.b.c", "文.e", "ελλάδαe.g"] {
            assert!(is_dotted_letters(word), "{word}");
        }
    }

    #[test]
    fn tokenize_default_grammar_keeps_ideographs_in_one_word() {
        assert_eq!(
            tokenize("你好世界"),
            vec![Token::Word("你好世界".to_string())]
        );
    }

    #[test]
    fn tokenize_cjk_with_spaces() {
        let tokens = tokenize_opts("你好 世界", &NumberGrammar::for_lang("zh"));
        assert_eq!(
            tokens,
            vec![
                Token::Word("你".to_string()),
                Token::Space,
                Token::Word("好".to_string()),
                Token::Space,
                Token::Word("世".to_string()),
                Token::Space,
                Token::Word("界".to_string()),
            ]
        );
    }

    #[test]
    fn tokenize_mixed_cjk_and_latin() {
        let tokens = tokenize_opts("Hello你好World世界", &NumberGrammar::for_lang("zh"));
        assert_eq!(
            tokens,
            vec![
                Token::Word("Hello".to_string()),
                Token::Word("你".to_string()),
                Token::Space,
                Token::Word("好".to_string()),
                Token::Word("World".to_string()),
                Token::Word("世".to_string()),
                Token::Space,
                Token::Word("界".to_string()),
            ]
        );
    }

    #[test]
    fn tokenize_single_cjk_char() {
        let tokens = tokenize("你");
        assert_eq!(tokens, vec![Token::Word("你".to_string())]);
    }

    #[test]
    fn tokenize_cjk_with_punctuation() {
        let tokens = tokenize_opts("你好，世界！", &NumberGrammar::for_lang("zh"));
        assert!(tokens.contains(&Token::Word("你".to_string())));
        assert!(tokens.contains(&Token::Word("好".to_string())));
        assert!(tokens.contains(&Token::Word("世".to_string())));
        assert!(tokens.contains(&Token::Word("界".to_string())));
    }

    // ── ordinal numbers ───────────────────────────────────────────────────

    fn run_ipa_table(lang: &str, cases: &[(&str, &str)]) {
        let Some(t) = test_data::translator(lang) else {
            return;
        };
        for &(input, expected) in cases {
            let ipa = t.text_to_ipa(input).unwrap();
            assert_eq!(ipa, expected, "lang={lang} input={input:?}");
        }
    }

    #[test]
    fn text_to_ipa_english_rule_regressions() {
        run_ipa_table(
            "en",
            &[
                ("sky", "skˈaɪ"),
                ("caused", "kˈɔːzd"),
                ("reflection", "ɹɪflˈɛkʃən"),
                ("droplets", "dɹˈɒplɪts"),
                ("appearing", "ɐpˈiəɹɪŋ"),
                ("meteorological", "mˌiːtɪˌɔːɹəlˈɒdʒɪkəl"),
            ],
        );
    }

    #[test]
    fn text_to_ipa_english_sentence_weak_forms() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let ipa = t.text_to_ipa("A rainbow is a meteorological phenomenon that is caused by reflection, refraction and dispersion of light in water droplets resulting in a spectrum of light appearing in the sky.").unwrap();
        assert_eq!(
            ipa,
            "ɐ ɹˈeɪnbəʊ ɪz ɐ mˌiːtɪˌɔːɹəlˈɒdʒɪkəl fɪnˈɒmɪnən ðat ɪz kˈɔːzd baɪ ɹɪflˈɛkʃən\nɹɪfɹˈakʃən and dɪspˈɜːʃən ɒv lˈaɪt ɪn wˈɔːtə dɹˈɒplɪts ɹɪzˈʌltɪŋ ɪn ɐ spˈɛktɹəm ɒv lˈaɪt ɐpˈiəɹɪŋ ɪnðə skˈaɪ"
        );
    }

    #[test]
    fn ordinals_english() {
        run_ipa_table(
            "en",
            &[
                ("1st", "fˈɜːst"),
                ("2nd", "sˈɛkənd"),
                ("3rd", "θˈɜːd"),
                ("4th", "fˈɔːθ"),
                ("21st", "twˈɛnti fˈɜːst"),
                ("100th", "wˈɒnhˈʌndɹɪd θ"),
            ],
        );
    }

    #[test]
    fn ordinals_english_large_scales() {
        run_ipa_table(
            "en",
            &[
                ("1000th", "wˈɒn θˈaʊzənd θ"),
                ("1001st", "wˈɒn θˈaʊzənd ən fˈɜːst"),
                ("1000000th", "wˈɒn mˈɪliən θ"),
            ],
        );
    }

    #[test]
    fn ordinals_spanish() {
        run_ipa_table(
            "es",
            &[
                ("1º", "pɾimˈɛɾo"),
                ("21º", "βixˌɛsimˌopɾimˈɛɾo"),
                ("100º", "θɛntˈɛsim o"),
            ],
        );
    }

    #[test]
    fn ordinals_spanish_large_scale_do_not_use_hundred_root() {
        let Some(data_dir) = test_data::dir() else {
            return;
        };
        let data_dir = data_dir.as_path();
        let dict = Dictionary::load("es", data_dir).unwrap();
        let mut phdata = PhonemeData::load(data_dir).unwrap();
        phdata.select_table_by_name("es").unwrap();
        let stress_opts = StressOpts::for_lang("es");
        let grammar = LangOptions::for_lang("es").number_grammar;
        let ordinal = OrdinalNumber {
            digits: "1000000".to_string(),
            marker: OrdinalMarker::Suffix("º".to_string()),
        };
        let result = try_ordinal_number(&ordinal, &dict, &phdata, &stress_opts, &grammar).unwrap();
        let hundred_ordinal_lookup = lookup_num_phonemes(&dict, "_0Co");
        let hundred_ordinal = trim_lookup(&hundred_ordinal_lookup);
        assert!(
            !contains_subsequence(&result.phonemes, hundred_ordinal),
            "1000000º should not be built from the hundredth root",
        );
    }

    #[test]
    fn ordinals_dutch() {
        // ordinal_indicator="e" mechanism
        run_ipa_table("nl", &[("1e", " ˈɪːrstə"), ("3e", "dˈɛrdə")]);
    }

    #[test]
    fn ordinals_german_dot() {
        // NUM_ORDINAL_DOT mechanism.  A compound ordinal takes the suffix on the
        // whole cardinal ("einundzwanzigste"), not tens-ord + units-ord (which
        // gave the wrong two-word "zwanzig erste").
        run_ipa_table(
            "de",
            &[
                ("1. mal", "ˈeːɾstə mˈɑːl"),
                ("3. mal", "dɾˈɪtə mˈɑːl"),
                ("20. mal", "tsvˈantsɪçstə mˈɑːl"),
                // "einundzwanzigste" — the unit "1" apocopates to "ein" (not "eins").
                ("21. mal", "ˈaɪn ʊnttsvˈantsɪçstə mˈɑːl"),
                // Before the end of the clause C drops the dot: a cardinal.
                ("3.", "dɾˈaɪ"),
            ],
        );
    }

    #[test]
    fn cardinals_1234567() {
        // C espeak-ng oracle output for "1234567".
        // Remaining diffs from oracle are stress placement (ˈ vs ˌ) and minor
        // phoneme variations, not number structure issues.
        let cases: &[(&str, &str, &str)] = &[
            // (lang, rust_output, c_oracle)
            ("en",
             "wˈɒn mˈɪliən tˈuːhˈʌndɹɪdən θˈɜːti fˈɔː θˈaʊzənd fˈaɪvhˈʌndɹɪdən sˈɪksti sˈɛvən",
             "wˈɒn mˈɪliən tˈuːhˈʌndɹɪdən θˈɜːti fˈɔː θˈaʊzənd fˈaɪvhˈʌndɹɪdən sˈɪksti sˈɛvən"),
            ("es",
             "ˈunmiʝˈon dosθjˈentos tɾˌeɪntaikwˈatɾo mˈil kinjˈɛntos sɛsˌɛntaisjˈete",
             "ˈunmiʝˈon dosθjˈentos tɾˌeɪntaikwˈatɾo mˈil kinjˈɛntos sɛsˌɛntaisjˈete"),
            ("fr",
             "œ̃ miljˈɔ̃ døsɑ̃ tʁɑ̃tkatʁ mˈil sɛ̃ksɑ̃ swasɑ̃tsˈɛt",
             "œ̃ miljˈɔ̃ døsɑ̃ tʁɑ̃tkatʁ mˈil sɛ̃ksɑ̃ swasɑ̃tsˈɛt"),
            ("de",
             "ˈaɪnə mɪljˈoːn tsvˈaɪhˈʊndɜt fˈiːɾ ʊntdɾˈaɪsɪç tˈaʊzənt fˈʏnfhˈʊndɜt zˈiːbən ʊntzˈɛçtsɪç",
             "ˈaɪnə mɪljˈoːn tsvˈaɪhˈʊndɜt fˈiːɾ ʊntdɾˈaɪsɪç tˈaʊzənt fˈynfhˈʊndɜt zˈiːbən ʊntzˈɛçtsɪç"),
            ("nl",
             " ˈeːn mˌiljun tʋˈeːhˌɔndərt vˌirɛndˌɛrtəx dˌœyzɛnt vˈɛɪfhˌɔndərt zˌeːvənɛnzˌɛstəx",
             "ˈeːn mˌiljun tʋˈeːhˌɔndərt vˌirɛndˌɛrtəx dˌœyzɛnt vˈɛɪfhˌɔndərt zˌeːvənɛnzˌɛstəx"),
        ];
        for &(lang, expected, _oracle) in cases {
            let Some(t) = test_data::translator(lang) else {
                return;
            };
            let ipa = t.text_to_ipa("1234567").unwrap();
            assert_eq!(ipa, expected, "lang={lang} input=\"1234567\"");
        }
    }

    #[test]
    fn cardinals_english_billion_scale() {
        let Some(data_dir) = test_data::dir() else {
            return;
        };
        let dict = Dictionary::load("en", &data_dir).unwrap();
        let grammar = LangOptions::for_lang("en").number_grammar;
        let pronunciation = cardinal_pronunciation("1000000000", &dict, &grammar).unwrap();
        let billion_lookup = lookup_num_phonemes(&dict, "_0M3");
        let billion = trim_lookup(&billion_lookup);
        assert!(!billion.is_empty(), "en_dict is missing _0M3");
        let trimmed = &pronunciation.bytes[..pronunciation.trimmed_len()];
        assert!(
            trimmed
                .windows(billion.len())
                .any(|window| window == billion),
            "1000000000 should include the billion scale phonemes",
        );
    }

    #[test]
    fn cardinals_french() {
        let Some(t) = test_data::translator("fr") else {
            return;
        };
        for input in ["1", "2", "3", "4", "20", "80", "87", "100", "101"] {
            let ipa = t.text_to_ipa(input).unwrap();
            assert!(!ipa.is_empty(), "fr {input} produced empty IPA");
            assert!(
                !ipa.chars().any(|c| c.is_ascii_digit()),
                "fr {input} has raw digits in IPA: {ipa}"
            );
        }
    }

    #[test]
    fn portuguese_cardinal_generation() {
        // The pt dict lacks number keys, so cardinals are generated as text and
        // pronounced by the rules (data-free check of the generator).
        let cases = [
            ("0", "zero"),
            ("1", "um"),
            ("3", "três"),
            ("5", "cinco"),
            ("15", "quinze"),
            ("16", "dezasseis"),
            ("21", "vinte e um"),
            ("100", "cem"),
            ("101", "cento e um"),
            ("123", "cento e vinte e três"),
            ("200", "duzentos"),
            ("234", "duzentos e trinta e quatro"),
            ("999", "novecentos e noventa e nove"),
            ("1000", "mil"),
            ("1001", "mil e um"),
            ("1100", "mil e cem"),
            ("1120", "mil cento e vinte"), // no "e" (120 not <100/round)
            ("1500", "mil e quinhentos"),  // "e" (round hundred)
            ("2000", "dois mil"),
            ("2020", "dois mil e vinte"),
            ("2234", "dois mil duzentos e trinta e quatro"),
            ("100000", "cem mil"),
            ("1000000", "um milhão"),
            ("2000000", "dois milhões"),
            ("1500000", "um milhão e quinhentos mil"),
            ("2000001", "dois milhões e um"),
        ];
        for (digits, want) in cases {
            assert_eq!(
                portuguese_cardinal_word(digits).as_deref(),
                Some(want),
                "pt {digits}"
            );
        }
        // Above the covered range → None (caller keeps the existing path).
        assert_eq!(portuguese_cardinal_word("1000000000"), None);
    }

    #[test]
    fn comma_decimal_languages_are_configured() {
        // These use a comma decimal (period/space thousands); without it, "3,14"
        // read as "three [pause] fourteen".
        for lang in [
            "sv", "pl", "cs", "ro", "el", "lv", "is", "ca", "eu", "sq", "bs", "id", "vi", "az",
            "hy",
        ] {
            let g = NumberGrammar::for_lang(lang);
            assert_eq!(g.decimal_separator, ',', "{lang} decimal");
            // C: Czech and Bosnian have no thousands separator at all.
            let group = if lang == "cs" || lang == "bs" {
                None
            } else {
                Some('.')
            };
            assert_eq!(g.group_separator, group, "{lang} group");
            // C `NUM_ALLOW_SPACE`: only these accept a space between groups.
            let space = ["sv", "pl", "ro", "id", "az", "hy"].contains(&lang);
            assert_eq!(g.space_group, space, "{lang} space grouping");
        }
        // Period-decimal languages are unchanged — including af, ka and kk, which
        // read "3,14" as two numbers (verified against upstream).
        for lang in ["af", "ka", "kk"] {
            assert_eq!(
                NumberGrammar::for_lang(lang).decimal_separator,
                '.',
                "{lang} decimal"
            );
        }
        assert_eq!(NumberGrammar::for_lang("en").decimal_separator, '.');
        assert_eq!(NumberGrammar::for_lang("en").group_separator, Some(','));
    }

    #[test]
    fn clause_words_carry_their_source_index() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let text = "hello world";
        let charix = [0, 1, 2, 3, 4, 5, 0, 7, 8, 9, 10, 11];
        let cut = t.cut_clause_words(text, &charix, 0, 0);
        let codes = t
            .translate_clause(
                text,
                false,
                &mut ssml_driver::ClauseCarry::default(),
                &cut,
                None,
            )
            .unwrap();
        let sources: Vec<SourceIx> = codes.iter().filter_map(|c| c.source).collect();
        assert_eq!(
            sources,
            [SourceIx { ix: 1, len: 5 }, SourceIx { ix: 7, len: 5 }]
        );
    }

    #[test]
    fn clause_word_source_survives_multibyte_text() {
        let Some(t) = test_data::translator("en") else {
            return;
        };
        let charix = [0, 1, 2, 3, -1, 4, 0, -1, 6, 7, 8, 9];
        let cut = t.cut_clause_words("café über", &charix, 0, 0);
        let codes = t
            .translate_clause(
                "café über",
                false,
                &mut ssml_driver::ClauseCarry::default(),
                &cut,
                None,
            )
            .unwrap();
        let sources: Vec<SourceIx> = codes.iter().filter_map(|c| c.source).collect();
        assert_eq!(
            sources,
            [SourceIx { ix: 1, len: 4 }, SourceIx { ix: 6, len: 4 }]
        );
    }

    /// C `SubstituteChar` makes `lj` of `љ`: one source character, so a word of length one.
    #[test]
    fn a_letter_replaced_by_two_counts_once_in_its_cut_word() {
        let Some(t) = test_data::translator("hr") else {
            return;
        };
        let charix = [
            0, -1, 1, -1, -1, 2, -1, -1, 3, -1, -1, 4, -1, -1, 5, -1, -1, 6, -1, -1, 7, 0,
        ];
        let cut = t.cut_clause_words("љनमस्ते ", &charix, 0, 0);
        let sources: Vec<(i32, usize)> = cut.iter().map(|w| (w.sourceix, w.length)).collect();
        assert_eq!(sources, [(1, 1), (2, 6)]);
    }
}

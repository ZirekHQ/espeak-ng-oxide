// C's `iswspace` rejects U+00A0, U+2007 and U+202F, so `ReadClause` and `TranslateClause` read
// them as ordinary characters: no clause end before one, and a silent word after a letter.
// U+200B and U+2060 are ordinary characters too and share the code path.

#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;

use reader_rows::{assert_reader_rows_tuned, Row};
use reader_rows_default::assert_reader_rows;

/// Voice, input, then C's `-x` output, PCM byte count and FNV-1a 64 hash.
type Case = (&'static str, &'static str, &'static str, (usize, u64));

#[rustfmt::skip]
const WORDS: &[Case] = &[
    ("en", "a\u{a0}", "'a#\n", (21460, 0x0472_95be_f0f3_0246)),
    ("en", "a\u{2007}", "'a#\n", (21460, 0x0472_95be_f0f3_0246)),
    ("en", "a\u{202f}", "'a#\n", (21460, 0x0472_95be_f0f3_0246)),
    ("en", "a\u{a0}b", "a# b'i:\n", (30662, 0xb163_5c97_12ab_9073)),
    ("en", "\u{a0}", "\n", (13274, 0xc3bc_f1d6_f6c0_0dcd)),
];

#[rustfmt::skip]
const DIGITS: &[Case] = &[
    ("fr-fr", "10\u{a0}000", "d'i zerozero zer'o\n", (56950, 0x4177_7196_c043_f5f7)),
];

#[rustfmt::skip]
const CLAUSE_MARKS: &[Case] = &[
    ("en", "a,\u{a0}b", "a# b'i:\n", (30662, 0xb163_5c97_12ab_9073)),
    ("en", "a?\u{a0}b", "a# b'i:\n", (30662, 0xb163_5c97_12ab_9073)),
];

#[rustfmt::skip]
const SILENT_WORDS: &[Case] = &[
    ("en", "\u{1}A\u{1}B\u{202f}o", "\n", (13582, 0xd6f1_977e_8bd2_3edd)),
    ("en", "0'\u{202f}(", "z'i@roU_:_:\n", (37396, 0x0b41_0675_08fe_c921)),
    ("ca", "‚\u{202f}\u{1}Y,U", "_:_:'u\n", (24850, 0x09b3_3d93_cb73_7b52)),
    ("et", "\u{1}B\n<\u{a0}\u{1}A\u{200b}", "_:_:\n", (18430, 0xae51_23f7_0254_3b9d)),
    ("tr", "本`\u{202f}《", "_:(en)tS'aIni:z(tr)haRf_:_:\n", (57424, 0x580c_c532_7cf3_72be)),
];

#[rustfmt::skip]
const SILENT_SYMBOLS: &[Case] = &[
    ("en", "0' ^", "z'i@roU_:_:\n", (37396, 0x0b41_0675_08fe_c921)),
    ("en", "0( ^", "z'i@roU_:_:\n", (37396, 0x0b41_0675_08fe_c921)),
];

/// `TranslateClause` flags the no-break space as the last word, so the word before it takes no
/// `$strend` stress.
#[rustfmt::skip]
const LAST_WORDS: &[Case] = &[
    ("es", "a\u{a0}", "'a\n", (19638, 0xf087_b8e7_24d9_6f8d)),
    ("en", "I\u{a0}", "'aI\n", (24644, 0x20fa_76db_f5b7_ed6c)),
    ("es", "a\u{2060}", "'a\n", (19638, 0xf087_b8e7_24d9_6f8d)),
    ("es", "a!\u{a0}","'a\n", (19638, 0xf087_b8e7_24d9_6f8d)),
    ("es", "b a!\u{a0}", "b'e a\n", (25158, 0x3db2_cec8_90fe_ea25)),
    ("fr", "oui !\u{a0}", "_|w'i\n", (22280, 0x24e8_b77b_5339_242b)),
    ("en", "+I?\u{2007}", "pl'Vs aI\n", (33774, 0x6e7e_6d72_ae91_211a)),
    ("de", "ß`:\u{2007}", "_!'EstsEt\n", (32396, 0x75e0_3022_bb74_68ed)),
    ("es", "°a!\u{a0}", "g**'aDos a\n", (34748, 0xff62_5a1e_b7b2_b225)),
];

#[rustfmt::skip]
const BRACKETED_COLONS: &[Case] = &[
    ("en", "a(:b", "a# k'oUl@n_:_: b'i:\n", (50074, 0xc35c_8ae5_a302_8d49)),
    ("de", "1`:b", "_'aIns_:_: b'e:\n", (43986, 0x4f85_d25a_f178_5cff)),
];

#[rustfmt::skip]
const DASH_PAIRS: &[Case] = &[
    ("el", "(--5", "_:_:p'ente\n", (35694, 0x980f_6f77_0dc9_77f4)),
    ("el", "a--5", "(en)'eI(el)_:_: p'ente\n", (43234, 0xfd99_c999_f785_1d3d)),
    ("uk", "5--5", "pj'at_:_: pj'at\n", (64738, 0xfb26_4784_9e5c_c8d9)),
    ("el", "a---5", "(en)'eI(el)_:_: m'i;on p'ente\n", (55518, 0x8850_8982_3680_f5aa)),
    ("el", "?\n\n\u{202f}--5", "\n_:_:p'ente\n", (60610, 0xc644_92fb_df38_1e84)),
];

#[rustfmt::skip]
const JOINED_SYMBOLS: &[Case] = &[
    ("en", "=\u{a0}=", "_:'i:kw@Lz_:_:,i:kw@Lz_:\n", (62764, 0x744b_4cee_8da1_5c48)),
    ("uk", "\u{1}T\u{202f}.A", "kR'apka (en)'eI(uk)\n", (64280, 0x0638_65aa_95dc_00d9)),
];

#[rustfmt::skip]
const SWITCHED_WORDS: &[Case] = &[
    ("ja", "I\u{a0}I", "_:(en)'aI _:'aI(ja)\n", (39154, 0x6910_ab9a_e28b_a085)),
    ("sk", "ם\u{a0}س", "_:(en)h'i:bru:_:(he)m'em_: (en)'ar@bIk(sk)s'i:n\n", (76832, 0xf34d_285a_3804_924e)),
];

/// Voice, input, then C's `--ipa` output: the space after a word of pauses only.
const LEADING_SPACE: &[(&str, &str, &str)] = &[
    ("ro", "\u{1}A\u{1}B \u{202f}o", " ˈo\n"),
    ("nb", "\u{1}A\u{1}B \u{202f}o", " ˈuː\n"),
    ("cs", "\u{1}A\u{1}B \u{202f}o", " ˈoː\n"),
    ("en-us", "\u{1}A\u{1}B \u{202f}o", " ˈoʊ\n"),
];

fn assert_cases(cases: &[Case]) {
    for &(voice, input, x, wav) in cases {
        assert_reader_rows(&[Row {
            voice,
            input,
            x: Some(x),
            ipa: None,
            wav: Some(wav),
            events: None,
        }]);
    }
}

#[test]
fn a_no_break_space_is_a_word_after_a_letter() {
    assert_cases(WORDS);
}

#[test]
fn a_no_break_space_does_not_group_digits() {
    assert_cases(DIGITS);
}

#[test]
fn a_clause_mark_before_a_no_break_space_stays_in_the_clause() {
    assert_cases(CLAUSE_MARKS);
}

#[test]
fn a_no_break_space_takes_the_pauses_of_a_silent_word() {
    assert_cases(SILENT_WORDS);
}

#[test]
fn a_silent_symbol_takes_the_pauses_of_a_silent_word() {
    assert_cases(SILENT_SYMBOLS);
}

#[test]
fn a_no_break_space_at_the_end_is_the_last_word() {
    assert_cases(LAST_WORDS);
}

#[test]
fn a_colon_behind_a_bracket_stays_in_the_word_of_the_bracket() {
    assert_cases(BRACKETED_COLONS);
}

#[test]
fn a_double_hyphen_is_a_pause_whatever_stands_before_it() {
    assert_cases(DASH_PAIRS);
}

#[test]
fn a_no_break_space_between_symbols_stays_in_their_word() {
    assert_cases(JOINED_SYMBOLS);
}

#[test]
fn a_no_break_space_keeps_the_words_of_another_language_in_one_switch() {
    assert_cases(SWITCHED_WORDS);
}

#[test]
fn a_word_of_pauses_only_before_a_no_break_space_keeps_its_space() {
    for &(voice, input, ipa) in LEADING_SPACE {
        assert_reader_rows(&[Row {
            voice,
            input,
            ipa: Some(ipa),
            ..Row::default()
        }]);
    }
}

/// C's `MakePhonemeList` takes the word gap of the clause's voice, so the English name of a
/// mark in Mandarin text ends with a pause and not with a linking `r-`.
#[test]
fn the_gap_of_the_voice_applies_to_names_from_another_language() {
    for input in [",\u{200b}=\u{200b}_", ",\u{a0}=\u{a0}_"] {
        let row = Row {
            voice: "cmn",
            input,
            x: Some("(en)_| k'055m@55_| 'i:55kw@L55z'V55nd355sk,o@55(cmn)_|\n"),
            ..Row::default()
        };
        assert_reader_rows_tuned(&[row], |t| t.options.punct = Some(Vec::new()), |_| {});
    }
}

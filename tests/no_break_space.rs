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

/// `TranslateRules` keeps one pause for all the brackets of a word.
#[rustfmt::skip]
const BRACKETS_IN_ONE_WORD: &[Case] = &[
    ("sv", "2—\u{202f}`ε", "tv'o:_:_: (el)'epsil,on(sv)\n", (32046, 0xa2ef_c6a0_04a9_8a73)),
    ("en", "2(\u{202f}\"a", "t'u:_:_: 'eI\n", (39756, 0x95bf_1ace_bca9_740a)),
    ("en", "a (‥(a", "a#_:_: 'eI\n", (33094, 0xd85b_9633_56a2_1b9b)),
    ("el", "м<:｛", "_:(en)sI2r'IlIk_:'Em(el)\n", (48912, 0x6482_e920_c08c_7dbf)),
    ("en", "a<:｛", "a# k'oUl@n\n", (37068, 0x3bd3_a412_b868_e558)),
];

/// `mt_list` replaces `km` with `kilom'etri`, whose apostrophe leaves a pause for the next word.
#[rustfmt::skip]
const LEFT_OVER_PAUSES: &[Case] = &[
    ("mt", "km\u{202f}D", "k,i:lom'etrI_:_: d'ee\n", (60164, 0xc1e5_cadc_701d_cd02)),
    ("mt", "mm\u{202f}a", "m,IlIm'etrI_:_: 'a\n", (49752, 0xabc9_f262_c276_2c14)),
    ("mt", "km\u{202f}(a", "k,i:lom'etrI_:_:_:_: 'a\n", (62762, 0x13e6_d79a_21f3_76fb)),
];

/// `TranslateWord2` leaves the bracket's pause for the next word, and `TranslateClause` keeps the
/// longer of that pause and the one an apostrophe adds.
#[rustfmt::skip]
const APOSTROPHES_AFTER_A_SPOKEN_WORD_WITH_A_BRACKET: &[Case] = &[
    ("en", "~\u{a0}(_'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}«_'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "\u{a0}~\u{a0}«_'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}\"_'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}(\u{a0}_'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}((_'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}(__'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}(.'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}( 'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "&\u{a0}(_'a", "_'and_:_: 'eI\n", (39314, 0x0353_4473_f9a9_5826)),
    ("en", "a, ~\u{a0}«_'a", "'eI\nt'Ild@_:_: 'eI\n", (61714, 0x6a34_9b65_b847_8934)),
    ("en", "%\u{a0}(_'cat", "p3s'Ent_:_: k'at\n", (52650, 0x507b_94fb_2f42_7acb)),
    ("en", "~\u{a0}(_\"a", "t'Ild@_:_:_:_: 'eI\n", (49778, 0x6c66_a566_18d7_a123)),
    ("en", "~\u{a0}(_a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "~\u{a0}(-'a", "t'Ild@_:_: 'eI\n", (44930, 0xf434_7fa4_b774_cd23)),
    ("en", "a\u{a0}(_'a", "a#_:_: 'eI\n", (33094, 0xd85b_9633_56a2_1b9b)),
    ("en", "§\u{a0}«_'a", "s'EkS@n_:_: 'eI\n", (50394, 0x4dca_44bd_db3a_c4cf)),
    ("ru", "\u{a0}~\u{a0}«_'a", "t;'ilda#_:_: (en)'eI(ru)\n", (39286, 0xdf31_0104_5d75_b35e)),
    ("ru", "~\u{a0}(_'a", "t;'ilda#_:_: (en)'eI(ru)\n", (39286, 0xdf31_0104_5d75_b35e)),
    ("en", "«\u{2009}- '1", "_:_:_:_:w'0n\n", (37842, 0xfb4e_278f_7e9b_83e1)),
    ("en", "the «\u{2009}｛_'a", "D@_:_:_:_: 'eI\n", (40932, 0x5da1_4baf_6f1d_485c)),
    ("en", "«\u{2009}｛'a", "_:_:_:_:'eI\n", (33378, 0x3efc_9a18_b9e9_8b3c)),
    ("ru", "the «\u{2009}｛_'i", "(en)D@(ru)_:_:_:_: (en)'aI(ru)\n", (42244, 0x7133_cd16_09ee_93e1)),
];

#[rustfmt::skip]
const SILENT_WORDS_AFTER_A_QUOTE: &[Case] = &[
    ("de", "A´「\u{1}Y〕", "_!'A:_:_: _|\n", (30932, 0x9b4e_b02d_d5d2_4cfa)),
    ("de", "A'「\u{1}Y)", "_!'A:_:_: _|\n", (30932, 0x9b4e_b02d_d5d2_4cfa)),
    ("de", "A´\u{202f}\u{1}Y)", "_!'A:_:_: _|\n", (30932, 0x9b4e_b02d_d5d2_4cfa)),
    ("de", "A´「\u{1}Y〕 b", "_!'A:_:_: _| b'e:\n", (42278, 0x2b0e_7aed_3fbf_eb15)),
    ("tr", "’2a\u{202f}\u{1}S)a", "ic'i 'a _|_:_: 'a\n", (47002, 0x4a7f_73e2_2b0d_b4f7)),
    ("cmn", "本\u{1}Y!\u{a0}\u{200b}\u{1}A»", "p'@214n_| _|_| _|_|\n", (27462, 0xda7a_74c5_3149_1425)),
];

/// `en_rules` spells `a` before a single hyphen, which stays text when no letter follows it. A
/// double hyphen is a pause, so `a` is a word there.
#[rustfmt::skip]
const LETTERS_BEFORE_A_LOOSE_HYPHEN: &[Case] = &[
    ("en", "a- \u{202f}", "'eI\n", (23682, 0x8b11_1589_8656_01bc)),
    ("en", "a- b", "'eI b'i:\n", (33306, 0x4c69_f2a1_f5fe_6693)),
    ("en", "A- b", "'eI b'i:\n", (33306, 0x4c69_f2a1_f5fe_6693)),
    ("en", "a-- \u{202f}", "'a#_:_:\n", (26308, 0xc0c4_77a6_c52c_0763)),
];

/// Voice, input, then C's `-x --punct=,)` output.
const ANNOUNCED_BRACKETS: &[(&str, &str, &str)] = &[
    ("en", ")]b", "r'aItpa#r,En_:_: b'i:\n"),
    ("en", ")\u{2007}]b", "r'aItpa#r,En_:_: b'i:\n"),
    ("fr", ")]\u{2007}3", "parA~tEz_drw'at_:_: trw'a\n"),
];

/// Voice, input, then C's `-x --punct` output.
const COMMANDS_AT_ANNOUNCED_MARKS: &[(&str, &str, &str)] = &[
    ("en", "\"\u{1}A「b", "kw'oUts_: b'i:\n"),
    ("fr", "\"\u{1}A「.a", "gijm'E_: _|pwE~ 'a\n"),
];

#[rustfmt::skip]
const COMMANDS_BEFORE_SPOKEN_MARKS: &[Case] = &[
    ("tr", "\u{1}0B ‥$", "dol'ar\n", (29124, 0x2dbc_7b80_dc3e_5798)),
    ("et", "\u{1}S ·~", "t'ilde\n", (33514, 0xb948_5934_014c_69dd)),
];

/// `TranslateClause` ends the word at an apostrophe or `_`, so the mark before one is a silent
/// word that carries the command.
#[rustfmt::skip]
const COMMANDS_BEFORE_WORD_ENDS: &[Case] = &[
    ("mt", "\u{1}P〉'\\", "_|_:_: k'eno\n", (33884, 0xd6f4_a7d6_4271_0434)),
    ("en", "a \u{1}P^'+", "a# _|_:_: pl'Vs\n", (39376, 0x6255_3b82_e6e1_eb25)),
    ("en", "\u{1}P^_+", "_| pl'Vs\n", (29968, 0x6864_788a_604f_c6da)),
];

/// `ReadClause` blanks `\x01B`, and the newline after it stays in the clause as a blank.
#[rustfmt::skip]
const MARKS_BEFORE_A_BLANKED_COMMAND: &[Case] = &[
    ("mr", ")–\u{1}B \n—l", "_:_:_:_:(en)'El(mr)\n", (33542, 0x45b4_ba15_5a8e_899e)),
    ("en", "(–\u{1}B \n(l", "_:_:_:_:'El\n", (33382, 0xd736_1d2c_63d3_0ed1)),
    ("en", "(;\u{1}B \n(b", "_:_:_:_:b'i:\n", (34116, 0x4a18_37ef_5b37_cacd)),
    ("mt", "(:\u{1}B \n+", "_:_:pl'us\n", (35008, 0x5fc5_b4e5_c2b3_4cfd)),
];

#[rustfmt::skip]
const JOINED_SYMBOLS:&[Case] = &[
    ("en", "=\u{a0}=", "_:'i:kw@Lz_:_:,i:kw@Lz_:\n", (62764, 0x744b_4cee_8da1_5c48)),
    ("uk", "\u{1}T\u{202f}.A", "kR'apka (en)'eI(uk)\n", (64280, 0x0638_65aa_95dc_00d9)),
];

#[rustfmt::skip]
const SWITCHED_WORDS: &[Case] = &[
    ("ja", "I\u{a0}I", "_:(en)'aI _:'aI(ja)\n", (39154, 0x6910_ab9a_e28b_a085)),
    ("sk", "ם\u{a0}س", "_:(en)h'i:bru:_:(he)m'em_: (en)'ar@bIk(sk)s'i:n\n", (76832, 0xf34d_285a_3804_924e)),
];

/// `TranslateWord2` prints the word space after a switched word's opening pause only when it drops
/// the switch that ends the word before. These rows keep that switch: space, pause, word.
#[rustfmt::skip]
const SWITCHED_WORDS_AFTER_A_PAUSE: &[Case] = &[
    ("sv", "中 क", "_:(en)tS'aIni:z(sv)b'u:kstavE-n _:(en)h'Indi(sv)k'@\n", (51648, 0x3263_143c_7d5d_4bec)),
    ("sv", "ε - क", "(el)'epsil,on(sv)_:_: _:(en)h'Indi(sv)k'@\n", (36872, 0x017e_9b4e_e4fe_d36a)),
    ("de", "αβ - क", "(el)'av(de)_:_: _:(en)h'Indi(de)k'@\n", (54420, 0x5cdd_7be3_54a2_e515)),
    ("el", "中 - क", "_:(en)tS'aIni:z(el)l'et@_:_: _:(en)h'Indi(el)k'@\n", (79582, 0xe471_8ebd_761e_adda)),
    ("tr", "2中/क", "ic'i _:(en)tS'aIni:z(tr)haRf _:(en)h'Indi(tr)k'@\n", (94876, 0x9062_e2d9_2600_55cf)),
];

/// A command and a bracket in a clause of pauses only: C prints no space before the last pause.
#[rustfmt::skip]
const COMMAND_PAUSE_AFTER_PAUSES: &[Case] = &[
    ("de", "—\u{1}0B\u{2060}\u{1}P<", "_:_:_|\n", (18738, 0xf7ca_6f4c_b187_cdad)),
    ("en", "(\u{1}0B\u{a0}\u{1}A(", "_:_:_|\n", (18738, 0xf7ca_6f4c_b187_cdad)),
];

/// C ends the word at a single quote, so a silent mark between it and the next quote does not
/// merge their pauses.
#[rustfmt::skip]
const QUOTES_AROUND_A_SILENT_MARK: &[Case] = &[
    ("tr", "a ’~’a", "'a_:_:_:_: 'a\n", (39302, 0xcc4c_f437_8f3c_70e8)),
    ("en", "a '^'’a", "a#_:_:_:_: 'eI\n", (37942, 0x3eaa_8202_fad7_0c5b)),
    ("en", "a '(^\"a", "a#_:_:_:_: 'eI\n", (37942, 0x3eaa_8202_fad7_0c5b)),
    ("de", "a ’\"^\"a", "_!'A:_:_:_:_: _!'A:\n", (46694, 0xed56_42df_5450_62df)),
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

fn assert_announced(cases: &[(&str, &str, &str)], marks: &[char]) {
    for &(voice, input, x) in cases {
        let row = Row {
            voice,
            input,
            x: Some(x),
            ..Row::default()
        };
        assert_reader_rows_tuned(&[row], |t| t.options.punct = Some(marks.to_vec()), |_| {});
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
fn the_brackets_of_one_word_make_one_pause() {
    assert_cases(BRACKETS_IN_ONE_WORD);
}

#[test]
fn a_no_break_space_takes_the_pause_the_word_before_it_left() {
    assert_cases(LEFT_OVER_PAUSES);
}

#[test]
fn an_apostrophe_after_a_spoken_word_with_a_bracket_adds_no_second_pause() {
    assert_cases(APOSTROPHES_AFTER_A_SPOKEN_WORD_WITH_A_BRACKET);
}

#[test]
fn a_silent_word_after_an_apostrophe_carries_the_command() {
    assert_cases(SILENT_WORDS_AFTER_A_QUOTE);
}

#[test]
fn a_letter_before_a_loose_hyphen_is_spelled() {
    assert_cases(LETTERS_BEFORE_A_LOOSE_HYPHEN);
}

#[test]
fn an_announced_bracket_shares_its_pause_with_the_next_bracket() {
    assert_announced(ANNOUNCED_BRACKETS, &[',', ')']);
}

#[test]
fn a_command_at_an_announced_mark_keeps_its_place() {
    assert_announced(COMMANDS_AT_ANNOUNCED_MARKS, &[]);
}

#[test]
fn a_silent_mark_glued_to_a_spoken_one_carries_no_command() {
    assert_cases(COMMANDS_BEFORE_SPOKEN_MARKS);
}

#[test]
fn a_silent_mark_before_an_apostrophe_or_underscore_carries_the_command() {
    assert_cases(COMMANDS_BEFORE_WORD_ENDS);
}

#[test]
fn a_mark_before_a_blanked_command_and_a_newline_keeps_the_blank() {
    assert_cases(MARKS_BEFORE_A_BLANKED_COMMAND);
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
fn a_switched_word_starts_before_its_pause_when_the_switch_before_stays() {
    assert_cases(SWITCHED_WORDS_AFTER_A_PAUSE);
}

#[test]
fn a_command_pause_starts_no_word_after_pauses_only() {
    assert_cases(COMMAND_PAUSE_AFTER_PAUSES);
}

#[test]
fn quotes_around_a_silent_mark_keep_their_own_pauses() {
    assert_cases(QUOTES_AROUND_A_SILENT_MARK);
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

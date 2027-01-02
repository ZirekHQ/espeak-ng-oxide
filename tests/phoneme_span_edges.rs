// tests/phoneme_span_edges.rs
//
// Inputs from issue #244 where `[[ ]]` phoneme input, an emphasis command, a `--punct` name or a
// format character met another rule in C's `TranslateClause` and `TranslateWord2`. Expected values
// are what C espeak-ng master (f0fb11a8) produces: `-q -x`, `-q --ipa` and the PCM of `-w` (byte
// count and FNV-1a 64 hash). `C_PHONEME_WORD_EVENTS` holds the word events of `espeak_Synth`.

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use mask_rows::c_fields::{differing_fields, Expected};
use mask_rows::{assert_rows, Row, IPA, WAV, X};

const ROWS: &[Row] = &[
    (
        "en",
        "\u{1}4F dog-[[kat]]",
        "_!d'0g- kat",
        "dˈɒɡ- kat",
        38586,
        0x7c09401c7eb81318,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "dog-[[kat]]",
        "d'0g- kat",
        "dˈɒɡ- kat",
        37050,
        0x081c55bad2bc2045,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "5-[[kat]]",
        "f'aIv- kat",
        "fˈaɪv- kat",
        40812,
        0xf37a735a35440227,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "hello-[[kat]]",
        "h@l'oU kat",
        "h\u{259}l\u{2c8}\u{259}\u{28a} kat",
        39064,
        0x042e6cf70bf6b7fd,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "\u{1}4F Hello-[[kat]]",
        "_!h@l'oU kat",
        "h\u{259}l\u{2c8}\u{259}\u{28a} kat",
        40474,
        0xcafa8a2ae02f2881,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "\u{1}4F ([[kat]])",
        "_|_!",
        "",
        14684,
        0x7d0bb6448828cad5,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "\u{1}50A ([[kat]]x)",
        "_| 'Eks",
        " ˈɛks",
        27780,
        0x6bbd3bda167b24c1,
        0,
        X | WAV,
    ),
    (
        "en",
        "a [[kat]]",
        "a# k'at",
        "ɐ kˈat",
        30250,
        0x18403b10bc59a7b1,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.\u{fff9}dog",
        "k'at d'0g",
        "kˈat dˈɒɡ",
        39092,
        0x482786db4c4b2000,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.@dog",
        "k'at d'0t_at_ d'0g",
        "k\u{2c8}at d\u{2c8}\u{252}tat d\u{2c8}\u{252}\u{261}",
        57304,
        0x41cf3bd5dbb1c5d5,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.\u{20ac}dog",
        "k'at d0tj'U@roUz d'0g",
        "k\u{2c8}at d\u{252}tj\u{2c8}\u{28a}\u{259}\u{279}\u{259}\u{28a}z d\u{2c8}\u{252}\u{261}",
        61890,
        0x0619d00deb7e0974,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "a.\u{2192}",
        "_!'A:",
        "\u{2c8}\u{251}\u{2d0}",
        26302,
        0x6ab3ac31ef5d176b,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat\u{200c}dog",
        "k'atd0g",
        "k\u{2c8}atd\u{252}\u{261}",
        36684,
        0xcdff412908ecd279,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat\u{ad}dog",
        "k'atd0g",
        "k\u{2c8}atd\u{252}\u{261}",
        36684,
        0xcdff412908ecd279,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.\u{200c}dog",
        "k'at d'0t d'0g",
        "k\u{2c8}at d\u{2c8}\u{252}t d\u{2c8}\u{252}\u{261}",
        49114,
        0xc03bf368d36c1eed,
        0,
        X | IPA | WAV,
    ),
    (
        "cy",
        "\u{1}3F[[_^_en kat _^_cy]] a",
        "(en) kat (cy)_! 'a",
        "(en) kat (cy) ˈa",
        34794,
        0x5f7aefcc359df6ba,
        0,
        X | IPA | WAV,
    ),
    (
        "fa",
        "\u{200d}~",
        "(en)t'Ild@(fa)",
        "(en)tˈɪldə(fa)",
        32572,
        0xa5d87838a728d38d,
        0,
        X | IPA | WAV,
    ),
    (
        "fa",
        "cat\u{200d}\u{200d}dog",
        "(en)k'at(fa) t'aq1simbaRt'aq1simb,aR (en)d'0g(fa)",
        "(en)kˈat(fa) tˈaq1simbartˈaq1simbˌar (en)dˈɒɡ(fa)",
        96632,
        0xa7f913b511c0bda7,
        0,
        X | IPA | WAV,
    ),
    (
        "fa",
        "cat.\u{200d}dog",
        "(en)k'at(fa) n,oq1te:t'aq1simb,aR (en)d'0g(fa)",
        "(en)kˈat(fa) nˌoq1teːtˈaq1simbˌar (en)dˈɒɡ(fa)",
        84162,
        0xae82b7164d80d7f1,
        0,
        X | IPA | WAV,
    ),
];

// C `TranslateWord2` flags the list entry before a syllabic mark, across a word break too.
// `GetTranslatedPhonemeString` prints `-` only when that entry is neither a vowel, a language
// switch nor the clause start.
#[rustfmt::skip]
const SYLLABIC_ROWS: &[Row] = &[
    ("ru", "b-[[_]]-+", "(en)b'i:(ru) _ pl;'u\"s", "(en)bˈiː(ru)  pɭʲˈu\"s", 48442, 0x6495_23c4_5b2e_4243, 0, X | IPA | WAV),
    ("ru", "b-[[a]]", "(en)b'i:(ru) a#", "(en)bˈiː(ru) a", 36254, 0xfdfb_b700_9aee_ad72, 0, X | IPA | WAV),
    ("ru", "dog-[[kat]]", "(en)d'0g(ru) kAt", "(en)dˈɒɡ(ru) kɑt", 43458, 0x8793_67f9_79ce_0ccf, 0, X | IPA | WAV),
    ("ru", "one-[[a]]", "(en)w'0n(ru) a#", "(en)wˈɒn(ru) a", 38172, 0xf1c7_c450_9429_70d1, 0, X | IPA | WAV),
    ("ru", "NATO-[[a]]", "(en)n'eItoU(ru) a#", "(en)nˈeɪtəʊ(ru) a", 43756, 0xb35f_264d_8297_22a7, 0, X | IPA | WAV),
    ("ru", "b-[[a]] c", "(en)b'i:(ru) a# (en)s'i:(ru)", "(en)bˈiː(ru) a (en)sˈiː(ru)", 47290, 0x5209_6567_8da5_5900, 0, X | IPA | WAV),
    ("ar", "cat-[[a]]", "(en)k'at(ar) a", "(en)kˈat(ar) a", 40160, 0x4a05_a525_4014_485a, 0, X | IPA | WAV),
    ("ru", "[[-]]", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, X | IPA | WAV),
    ("en", "[[- a]]", "'a", "ˈa", 21828, 0x7894_b9c7_2637_ad48, 0, X | IPA | WAV),
    ("ru", "a [[-]]", "(en)'eI(ru)", "(en)ˈeɪ(ru)", 32502, 0x123e_c55b_0ab5_94ba, 0, X | IPA | WAV),
    ("en", "[[t ]]-+ b", "t- b'i:", "t- bˈiː", 28348, 0x9da4_443d_490f_2f46, 0, X | IPA | WAV),
    ("en", "cat [[- a]]", "k'at- a", "kˈat- a", 29456, 0xe454_48f1_c545_22f7, 0, X | IPA | WAV),
    ("en", "[[t -]] b", "t- b'i:", "t- bˈiː", 28348, 0x9da4_443d_490f_2f46, 0, X | IPA | WAV),
    ("en", "[[t]] [[- -]] b", "t- b'i:", "t- bˈiː", 28348, 0x9da4_443d_490f_2f46, 0, X | IPA | WAV),
    ("ru", "[[a- a]]", "'a# a#", "ˈa a", 19206, 0xd5c7_2603_9d22_5c31, 0, X | IPA | WAV),
    ("en", "b [[-]] b", "bi: b'i:", "biː bˈiː", 33180, 0x568d_9a6a_f003_654f, 0, X | IPA | WAV),
];

#[test]
fn syllabic_mark_applies_to_the_list_entry_before_it_like_c() {
    assert_rows(SYLLABIC_ROWS, |row| row.7);
}

// C `ReInterpretPhoneme` clears the syllabic flag of a phoneme that its program changes to a
// non-vowel. The `[[jEr-a]]` row keeps its mark: no program changes that `r`.
#[rustfmt::skip]
const CHANGED_SYLLABIC_ROWS: &[Row] = &[
    ("it", "ъ", "jer dUR'a", "jer dʊrˈa", 37716, 0x99f0_3782_97c7_ba42, 0, X | IPA | WAV),
    ("it", "[[jEr -]] b", "jer b'i", "jer bˈi", 32492, 0xb76d_4e35_00f6_bac8, 0, X | IPA | WAV),
    ("es", "[[ab-a]]", "aB'a", "aβˈa", 26472, 0x6285_7711_8947_0b69, 0, X | IPA | WAV),
    ("es", "[[ab -a]]", "aB 'a", "aβ ˈa", 26924, 0x9090_72be_2c89_af32, 0, X | IPA | WAV),
    ("en", "[[t#-]]", "t", "t", 16988, 0x960c_a02f_dec0_9a07, 0, X | IPA | WAV),
    ("en", "[[at#-a]]", "at'a", "atˈa", 27622, 0x38c0_ac87_a7f2_bdf5, 0, X | IPA | WAV),
    ("it", "[[jEr-a]]", "jer-'a", "jer̩ˈa", 30340, 0x0033_260b_64b1_d300, 0, X | IPA | WAV),
];

#[test]
fn a_phoneme_changed_to_a_consonant_loses_its_syllabic_mark_like_c() {
    assert_rows(CHANGED_SYLLABIC_ROWS, |row| row.7);
}

// C `SetRegressiveVoicing` sees phonemes only: a `-` or `:` is a flag on the phoneme before it and
// neither stops nor starts a change of voicing.
#[rustfmt::skip]
const VOICING_ACROSS_MARK_ROWS: &[Row] = &[
    ("nl", "dog [[- a]]", "d'Ox- a", "dˈɔx- a", 28414, 0x0890_36cc_a14a_a9c6, 0, X | IPA | WAV),
    ("nl", "dog-[[a]]", "d'Ox- a", "dˈɔx- a", 28414, 0x0890_36cc_a14a_a9c6, 0, X | IPA | WAV),
    ("nl", "dog-[[=||m#]] - x", "d'Ox- m_:_: _!'Iks", "dˈɔx- m ˈɪks", 47212, 0xd4f0_c042_2ca4_e425, 0, X | IPA | WAV),
    ("nl", "[[a ]][[l%||Ib]] [[- o]]", "a l Ip- 'o", "a l ɪp- ˈo", 31388, 0xfd17_5974_65b5_1274, 0, X | IPA | WAV),
    ("de", "the [[,bt]] [[- o]]", "(en)D@(de) p't- o", "(en)ðə(de) pˈt- o", 31398, 0x9fb6_4242_4015_7091, 0, X | IPA | WAV),
    ("nl", "[[ag- a]]", "a'k- a", "aˈk- a", 21670, 0xa852_9e9e_d1dc_9130, 0, X | IPA | WAV),
    ("nl", "[[ab:]]", "'ap:", "ˈapː", 25874, 0x77f2_0d20_15ab_6402, 0, X | IPA | WAV),
    ("ru", "[[ab-ta]]", "A'p-ta#", "ɑˈp-ta", 22572, 0x5820_fdfb_8651_f182, 0, X | IPA | WAV),
    ("ru", "[[ab:ta]]", "'Ap:ta#", "ˈɑpːta", 28842, 0xc47c_325d_9485_5e07, 0, X | IPA | WAV),
    ("de", "[[ab-]]", "a'p-", "aˈp-", 18962, 0x76e5_8591_acee_a026, 0, X | IPA | WAV),
];

#[test]
fn a_length_or_syllabic_mark_does_not_stop_a_change_of_voicing_like_c() {
    assert_rows(VOICING_ACROSS_MARK_ROWS, |row| row.7);
}

// C `TranslateRules` reads the raw phoneme text as the start of the next word: the
// `en_rules` line `_) a (_-` gives `eI`.
#[rustfmt::skip]
const SPAN_CONTEXT_ROWS: &[Row] = &[
    ("en", "a[[- a]]", "eI 'a", "eɪ ˈa", 25994, 0x5ce6_4bd7_8440_d092, 0, X | IPA | WAV),
    ("en", "a [[- a]]", "eI 'a", "eɪ ˈa", 25994, 0x5ce6_4bd7_8440_d092, 0, X | IPA | WAV),
    ("en", "a [[-t]]", "'eI t", "ˈeɪ t", 24722, 0xb3e2_c3d4_b919_6f4b, 0, X | IPA | WAV),
    ("en", "a [[- a]] b", "eI a b'i:", "eɪ a bˈiː", 34410, 0x84f5_93a1_59c5_c057, 0, X | IPA | WAV),
    ("en", "a [[- _ a]]", "eI _ 'a", "eɪ  ˈa", 28642, 0x9467_a55b_eb59_6404, 0, X | IPA | WAV),
    ("en", "a [[-]] a", "eI 'eI", "eɪ ˈeɪ", 28326, 0x515d_6ef8_493b_d62d, 0, X | IPA | WAV),
    ("en", "a [[-]]", "'eI", "ˈeɪ", 23730, 0xfd78_0638_b5df_651f, 0, X | IPA | WAV),
    ("en", "a [[5]]", "'eI", "ˈeɪ", 23730, 0xfd78_0638_b5df_651f, 0, X | IPA | WAV),
    ("en", "a [[a]]", "a# 'a", "ɐ ˈa", 24586, 0x89d2_a6b2_d6d6_7b81, 0, X | IPA | WAV),
    ("en", "a [[  - a]]", "eI 'a", "eɪ ˈa", 25994, 0x5ce6_4bd7_8440_d092, 0, X | IPA | WAV),
    ("en", "see [[- a]]", "si:; 'a", "siː ˈa", 28832, 0xc877_f002_f71b_fe5b, 0, X | IPA | WAV),
    ("en", "b[[- a]]", "bi:; 'a", "biː ˈa", 26672, 0x6413_a773_b27d_89ae, 0, X | IPA | WAV),
    ("en", "the [[- a]]", "DI2; 'a", "ðɪ ˈa", 27148, 0xce1d_c899_7a02_75d3, 0, X | IPA | WAV),
    ("es", "y [[- a]]", "i; 'a", "i ˈa", 24640, 0x7329_1b08_3b8e_7b83, 0, X | IPA | WAV),
    ("it", "e [[- a]]", "_!e_| 'a", "e ˈa", 25252, 0xef27_4111_12bf_a85c, 0, X | IPA | WAV),
    ("it", "e [[-]]", "_!'e", "ˈe", 21656, 0xa77d_3674_1803_427e, 0, X | IPA | WAV),
    ("es", "[[i: - a]]", "i:; 'a", "iː ˈa", 25584, 0x3767_a739_da41_2709, 0, X | IPA | WAV),
    ("it", "[[i: - a]] hello", "i:_| a_| 'Ello", "iː a ˈɛllo", 36094, 0xb55f_17f1_5aaf_c306, 0, X | IPA | WAV),
    ("fr", "b[[i: - a]]", "b'e i:; a", "bˈe iː a", 29218, 0x8c06_c6e1_9af5_bf54, 0, X | IPA | WAV),
    ("es", "[[b'i:-a]]", "bi:;'a", "biːˈa", 27142, 0xe6e3_d82f_e2c0_01b5, 0, X | IPA | WAV),
    ("it", "[[bi:-a]]", "bi:;'a", "biːˈa", 26216, 0xb1ea_f9c1_da05_63ab, 0, X | IPA | WAV),
    ("en", "[[s'i:- a]]", "si:; 'a", "siː ˈa", 28832, 0xc877_f002_f71b_fe5b, 0, X | IPA | WAV),
    ("es", "[[t:-a]]", "t:-'a", "tː-ˈa", 21456, 0xfe3b_7622_f6ab_ea71, 0, X | IPA | WAV),
];

#[test]
fn a_rule_reads_the_phoneme_text_after_its_word_like_c() {
    assert_rows(SPAN_CONTEXT_ROWS, |row| row.7);
}

// C lists no `phonEND_WORD` for a word break, and keeps the dash after a vowel as a flag, so neither is
// a pause for the stress of the vowels around them.
#[rustfmt::skip]
const DASH_STRESS_ROWS: &[Row] = &[
    ("en", "[[a -]] the [[e]]", "a DI2; 'e", "a ðɪ ˈe", 30636, 0xf2c7_eb96_5ed0_7486, 0, X | IPA | WAV),
    ("en", "[[a -]] of [[e]]", "a 0v 'e", "a ɒv ˈe", 32320, 0xa590_60b4_830d_cb19, 0, X | IPA | WAV),
    ("en", "[[a-]] the [[e]]", "a DI2; 'e", "a ðɪ ˈe", 30636, 0xf2c7_eb96_5ed0_7486, 0, X | IPA | WAV),
    ("en", "[[a--]] the [[e]]", "a DI2; 'e", "a ðɪ ˈe", 30636, 0xf2c7_eb96_5ed0_7486, 0, X | IPA | WAV),
    ("en", "[[a - -]] the [[e]]", "a DI2; 'e", "a ðɪ ˈe", 30636, 0xf2c7_eb96_5ed0_7486, 0, X | IPA | WAV),
    ("en-us", "[[a -]] the [[e]]", "a DI2; 'e", "æ ðɪ ˈe", 32012, 0xefc0_972a_9c8a_1458, 0, X | IPA | WAV),
];

#[test]
fn a_dash_in_phoneme_text_is_no_pause_for_stress_like_c() {
    assert_rows(DASH_STRESS_ROWS, |row| row.7);
}

const SYLLABIC_ONSET_ROWS: &[Row] = &[
    (
        "en",
        "hello [[-]]",
        "h@l'oU",
        "həlˈəʊ",
        31494,
        0x84d8_a56d_a393_cf58,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "hello [[- a]]",
        "h@l'oU a",
        "həlˈəʊ a",
        32502,
        0x7876_db11_50b9_7c16,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "hello [[-a]]",
        "h@l'oU a",
        "həlˈəʊ a",
        32502,
        0x7876_db11_50b9_7c16,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "hello [[-]] cat",
        "h@loU k'at",
        "hələʊ kˈat",
        39538,
        0x1ccf_7d04_e686_1fe2,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[h@l'oU]] [[-]]",
        "h@l'oU",
        "həlˈəʊ",
        31494,
        0x84d8_a56d_a393_cf58,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[h@l'oU-]]",
        "h@l'oU",
        "həlˈəʊ",
        31494,
        0x84d8_a56d_a393_cf58,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_syllabic_mark_keeps_the_stress_of_the_consonant_before_like_c() {
    assert_rows(SYLLABIC_ONSET_ROWS, |row| row.7);
}

const SYLLABIC_ONSET_LENGTH_ROWS: &[Row] = &[
    (
        "en",
        "[[an'a: -ba]]",
        "an'a: ba",
        "anˈaː ba",
        34314,
        0x5e8d_d4da_a5c6_ec55,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[an'a:- ba]]",
        "an'a: ba",
        "anˈaː ba",
        34314,
        0x5e8d_d4da_a5c6_ec55,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "[[an'a:-]]",
        "an'a:",
        "anˈaː",
        28282,
        0xa96d_5e13_6fc7_91c6,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "[[a:n'a:-]]",
        "a:n'a:",
        "aːnˈaː",
        27860,
        0x0774_979e_8bc5_5397,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[bant'a:- ba]]",
        "bant'a: ba",
        "bantˈaː ba",
        38876,
        0xcf1b_ea3f_af23_43f1,
        0,
        X | IPA | WAV,
    ),
    (
        "tr",
        "[[an'a:-]]",
        "an'a:",
        "anˈaː",
        35536,
        0xc068_41d5_3175_1464,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_syllabic_mark_after_a_length_mark_keeps_the_stress_like_c() {
    assert_rows(SYLLABIC_ONSET_LENGTH_ROWS, |row| row.7);
}

const SILENT_SPAN_SWITCH_ROWS: &[Row] = &[
    (
        "ru",
        "dog-[[]] cat",
        "(en)d'0g k'at(ru)",
        "(en)dˈɒɡ kˈat(ru)",
        38138,
        0xead4_0640_9947_2df1,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[3]] cat",
        "(en)d'0g k'at(ru)",
        "(en)dˈɒɡ kˈat(ru)",
        38138,
        0xead4_0640_9947_2df1,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[']] cat",
        "(en)d'0g k'at(ru)",
        "(en)dˈɒɡ kˈat(ru)",
        38138,
        0xead4_0640_9947_2df1,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[-]] cat",
        "(en)d'0g k'at(ru)",
        "(en)dˈɒɡ kˈat(ru)",
        38138,
        0xead4_0640_9947_2df1,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[]]t",
        "(en)d'0g t'i:(ru)",
        "(en)dˈɒɡ tˈiː(ru)",
        36650,
        0x0dcf_a181_b597_2ef9,
        0,
        X | IPA | WAV,
    ),
    (
        "ar",
        "dog-[[]] cat",
        "(en)d'0g k'at(ar)",
        "(en)dˈɒɡ kˈat(ar)",
        38138,
        0x512a_1306_998f_c558,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[]]",
        "(en)d'0g(ru)",
        "(en)dˈɒɡ(ru)",
        34942,
        0xaca6_030f_8d03_9b47,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[]] 5",
        "(en)d'0g(ru) p;'At;",
        "(en)dˈɒɡ(ru) pʲˈɑtʲ",
        45444,
        0x1df3_ff47_d87e_ddde,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[]], cat",
        "(en)d'0g(ru)\n(en)k'at(ru)",
        "(en)dˈɒɡ(ru)\n(en)kˈat(ru)",
        56506,
        0x398d_2bdf_17fa_889d,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[t]] cat",
        "(en)d'0g(ru) t (en)k'at(ru)",
        "(en)dˈɒɡ(ru) t (en)kˈat(ru)",
        51588,
        0xf6e6_d7be_308a_cdad,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[]]t",
        "(en)d'0g t'i:(ru)",
        "(en)dˈɒɡ tˈiː(ru)",
        36650,
        0x0dcf_a181_b597_2ef9,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[]]-cat",
        "(en)d'0gk'at(ru)",
        "(en)dˈɒɡkˈat(ru)",
        36934,
        0x133e_ea5b_02cb_aa7a,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog-[[-]]t",
        "(en)d'0g t'i:(ru)",
        "(en)dˈɒɡ tˈiː(ru)",
        36650,
        0x0dcf_a181_b597_2ef9,
        0,
        X | IPA | WAV,
    ),
    (
        "uk",
        "dog-[[]]t",
        "(en)d'0g t'i:(uk)",
        "(en)dˈɒɡ tˈiː(uk)",
        48116,
        0x048a_8cd6_c330_0474,
        0,
        X | IPA | WAV,
    ),
    (
        "bg",
        "dog-[[]]t",
        "(en)d'0g t'i:(bg)",
        "(en)dˈɒɡ tˈiː(bg)",
        33844,
        0x5caf_3af4_2b02_f4a4,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_silent_span_after_a_hyphen_keeps_the_switch_open_like_c() {
    assert_rows(SILENT_SPAN_SWITCH_ROWS, |row| row.7);
}

const STRESS_MARK_ROWS: &[Row] = &[
    (
        "ru",
        "he [[=o]]",
        "(en)hi:(ru) 'o",
        "(en)hiː(ru) ˈo",
        25810,
        0xbd9c_2e12_264d_e85b,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "the [[=o]]",
        "(en)D@(ru) 'o",
        "(en)ðə(ru) ˈo",
        24978,
        0x1e9e_9e4e_7103_5749,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "the [[=o]], ok",
        "(en)D@(fr) 'o\nok'e",
        "(en)ðə(fr) ˈo\nokˈe",
        47050,
        0xd230_53cb_2307_f949,
        0,
        X | IPA | WAV,
    ),
    (
        "ar",
        "he[[=o",
        "(en)hi:(ar) 'o",
        "(en)hiː(ar) ˈo",
        30344,
        0xc736_ddbf_c176_1d0d,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_stressed_span_after_a_switched_word_keeps_its_mark_like_c() {
    assert_rows(STRESS_MARK_ROWS, |row| row.7);
}

// Rows without `WAV` compare text only: the length of their vowel differs from C.
const LENGTH_ONLY_ROWS: &[Row] = &[
    (
        "fr",
        "a [[:]]",
        "'a:",
        "ˈaː",
        21464,
        0xdb2b_ae48_3215_a3fe,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "à [[:]]",
        "'a:",
        "ˈaː",
        21464,
        0xdb2b_ae48_3215_a3fe,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "a [[:]]",
        "'a:",
        "ˈaː",
        22372,
        0x903d_1e17_951b_6090,
        0,
        X | IPA | WAV,
    ),
    (
        "pt",
        "a [[:]]",
        "'&:",
        "ˈɐɐ",
        24188,
        0x5f76_6c6a_85b3_5acd,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "a- [[:]]",
        "'a:",
        "ˈaː",
        21464,
        0xdb2b_ae48_3215_a3fe,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_span_of_only_a_length_mark_lengthens_the_word_before_like_c() {
    assert_rows(LENGTH_ONLY_ROWS, |row| row.7);
}

const APOSTROPHE_SILENT_ROWS: &[Row] = &[
    (
        "fr",
        "t'#--l",
        "t'e_:_:_:_: _!'El",
        "tˈe ˈɛl",
        41794,
        0x6cef_704c_367c_ca31,
        0,
        X | IPA | WAV,
    ),
    (
        "ar",
        "]'=--l",
        "_:_:_:_:(en)'El(ar)",
        "(en)ˈɛl(ar)",
        33976,
        0x4640_f6ff_5e08_868b,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "]'=--l",
        "_:_:_:'i:kw@Lz_:_:_: 'El",
        "ˈiːkwəlz ˈɛl",
        58028,
        0x71d9_e843_f1a6_92f9,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn an_apostrophe_and_dashes_around_a_silent_symbol_both_pause_like_c() {
    assert_rows(APOSTROPHE_SILENT_ROWS, |row| row.7);
}

const SWITCHED_TONIC_ROWS: &[Row] = &[
    (
        "ru",
        "дом he",
        "d'om (en)hi:(ru)",
        "dˈom (en)hiː(ru)",
        31248,
        0xe1a3_83e8_6241_84e3,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "the he",
        "(en)D'@ hi:(ru)",
        "(en)ðˈə hiː(ru)",
        29776,
        0xad8f_7163_8a28_e46d,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "дом the-",
        "d'om (en)D@(ru)",
        "dˈom (en)ðə(ru)",
        30586,
        0x0500_52aa_9748_007e,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "he he-",
        "(en)h'i: hi:(ru)",
        "(en)hˈiː hiː(ru)",
        30084,
        0xa241_44ac_8d15_4b03,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "дом he, дом",
        "d'om (en)hi:(ru)
d'om",
        "dˈom (en)hiː(ru)
dˈom",
        48922,
        0x791f_52c6_fdef_a80f,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "he the, he the",
        "(en)h'i: D@(ru)
(en)h'i: D@(ru)",
        "(en)hˈiː ðə(ru)
(en)hˈiː ðə(ru)",
        53464,
        0x02c1_7a14_8d25_8f2f,
        0,
        X | IPA | WAV,
    ),
    (
        "bg",
        "the he",
        "(en)D'@ hi:(bg)",
        "(en)ðˈə hiː(bg)",
        29264,
        0x81c7_2ece_319e_259b,
        0,
        X | IPA | WAV,
    ),
    (
        "ar",
        "the he",
        "(en)D'@ hi:(ar)",
        "(en)ðˈə hiː(ar)",
        29776,
        0x9ba8_f042_7edb_35f0,
        0,
        X | IPA | WAV,
    ),
    (
        "el",
        "the he",
        "(en)D@ h'i:(el)",
        "(en)ðə hˈiː(el)",
        30542,
        0x829b_db00_64cf_724a,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "[[ a _^_fr a b ]]",
        "'a (fr) a b",
        "ˈa (fr) a b",
        25406,
        0x556a_f5b5_e587_aabf,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "[[ a a _^_fr 'b ]]",
        "'a a (fr) b",
        "ˈa a (fr) b",
        21308,
        0xc35a_d1e0_dd98_4a69,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn the_clause_tonic_counts_switched_words_like_c() {
    assert_rows(SWITCHED_TONIC_ROWS, |row| row.7);
}

const SYLLABIC_TONIC_ROWS: &[Row] = &[
    (
        "bg",
        "the [[ra'-ta]]",
        "(en)D@(bg) r'at'a",
        "(en)ðə(bg) rˈatˈa",
        36950,
        0xe1c9_a4d3_06f3_415d,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "la [[ra'-]]",
        "la- r'a",
        "la- ʁˈa",
        27362,
        0xeaa9_40dc_3950_7803,
        0,
        X | IPA | WAV,
    ),
    (
        "en-us",
        "[[ra'-]] the",
        "r'a D@2",
        "ɹˈæ ðə",
        31790,
        0xefde_4b27_0186_4553,
        0,
        X | IPA | WAV,
    ),
    (
        "bg",
        "the [[ra%-]]",
        "(en)D'@(bg) ra",
        "(en)ðˈə(bg) rɐ",
        30308,
        0xe19d_5079_3c85_9686,
        0,
        X | IPA | WAV,
    ),
    (
        "bg",
        "the [[ra||'-]]",
        "(en)D@(bg) r'a",
        "(en)ðə(bg) rˈa",
        31662,
        0x64dc_9f1a_d8d7_a892,
        0,
        X | IPA | WAV,
    ),
    (
        "bg",
        "hmm [[ra'-]]",
        "(en)h@m(bg) r'a",
        "(en)həm(bg) rˈa",
        34174,
        0x04c9_3f70_0604_b1e6,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "[['i- 'u-]]",
        "'i; u",
        "ˈi u",
        22404,
        0x1d26_8534_56d6_1698,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "[['u- 'i-]]",
        "'u i",
        "ˈu i",
        23798,
        0xeb3d_d8f3_7b49_41b0,
        0,
        X | IPA | WAV,
    ),
    (
        "hi",
        "the [[a'||-]]",
        "(en)D@(hi) 'a",
        "(en)ðə(hi) ˈa",
        25924,
        0x5813_a40c_3ed7_8a72,
        0,
        X | IPA | WAV,
    ),
    (
        "hi",
        "the[[a'||-]]",
        "(en)D@(hi) 'a",
        "(en)ðə(hi) ˈa",
        25924,
        0x5813_a40c_3ed7_8a72,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "the [[a'||-]]",
        "(en)D@(fr) 'a",
        "(en)ðə(fr) ˈa",
        26982,
        0xb7e5_cf1f_a765_60fd,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "[['i-'u-]]",
        "'i;u",
        "ˈiu",
        22430,
        0x987f_53a6_4131_3a1a,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "[['a- 'u-]]",
        "'a u",
        "ˈa u",
        21024,
        0xbfe9_f443_272b_3deb,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "[[ta 'tu-]]",
        "t'a tu",
        "tˈa tu",
        27968,
        0xb9ea_f613_3354_11e7,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[ta 'nu- ta]]",
        "ta nu t'a",
        "ta nu tˈa",
        36078,
        0xe2ee_f636_1fbf_664a,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[a t||'u- a]]",
        "a t u 'a",
        "a t u ˈa",
        30808,
        0x2f78_a57a_b4e7_dc82,
        0,
        X | IPA | WAV,
    ),
    // No `WAV`: the audio differs from C.
    (
        "en",
        "[[at||'u- a]]",
        "'at u a",
        "ˈat u a",
        29112,
        0xd8bf_d99c_e687_24a7,
        0,
        X | IPA,
    ),
    (
        "en",
        "[['i-n 'u- a]]",
        "'in u a",
        "ˈin u a",
        27034,
        0xa1ab_c8e0_1c60_dd9a,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_stress_raised_by_a_syllabic_mark_counts_for_the_clause_tonic_like_c() {
    assert_rows(SYLLABIC_TONIC_ROWS, |row| row.7);
}

const CAPITAL_PHONEME_AFTER_WORD_ROWS: &[Row] = &[
    (
        "pl",
        "to [[E s]]",
        "tO 'E s",
        "tɔ ˈɛ s",
        30356,
        0x3442_caf0_f722_c09d,
        0,
        X | IPA | WAV,
    ),
    (
        "pl",
        "to [[E]] a",
        "tO E 'a_",
        "tɔ ɛ ˈa",
        31564,
        0x2291_ab6e_af75_82a8,
        0,
        X | IPA | WAV,
    ),
    (
        "pl",
        "she [[I s]]",
        "S'E s",
        "ʃˈɛ s",
        28378,
        0x5773_b49c_23ce_9f28,
        0,
        X | IPA | WAV,
    ),
    (
        "pl",
        "to [[a s]]",
        "tO:_ 'a s",
        "tɔː ˈa s",
        33926,
        0x4c4d_a25b_4938_970f,
        0,
        X | IPA | WAV,
    ),
    (
        "pl",
        "she [[E3an- s3a_:%]]",
        "S'E E s",
        "ʃˈɛ ɛ s",
        31470,
        0x5f51_6ecb_77ed_02e7,
        0,
        X | IPA | WAV,
    ),
];

/// C's letter groups hold lower-case letters only, so a word before `[[E` takes no rule that
/// needs a vowel after it.
#[test]
fn a_capital_phoneme_name_is_no_vowel_letter_for_the_word_before_like_c() {
    assert_rows(CAPITAL_PHONEME_AFTER_WORD_ROWS, |row| row.7);
}

const COMMAND_BEFORE_SPAN_ROWS: &[Row] = &[
    (
        "en",
        "b \u{1}-10S [[%]] a",
        "b'i:; 'eI",
        "bˈiː ˈeɪ",
        31954,
        0xeebb_269c_fbd0_74fe,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "b \u{1}-10S [[$]] a",
        "b'i: _| 'eI",
        "bˈiː  ˈeɪ",
        33204,
        0xaaaf_3dba_d362_e684,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "b \u{1}-10S [[%]] b",
        "b'i: b'i:",
        "bˈiː bˈiː",
        36592,
        0xc691_7be1_5fed_103f,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "b \u{1}-10S [[%]] a",
        "(en)b'i:; 'eI(ru)",
        "(en)bˈiː ˈeɪ(ru)",
        34086,
        0x1512_d0fa_ddd3_a69e,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "b \u{1}-10S [[%]] a",
        "b'e 'a",
        "bˈe ˈa",
        27354,
        0x3e53_ac69_f898_8a80,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "b \u{1}+10S [[|]] a",
        "b'i: _| 'eI",
        "bˈiː  ˈeɪ",
        29090,
        0xaefa_c2b0_2326_3978,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_command_before_a_silent_span_pauses_only_for_an_empty_word_like_c() {
    assert_rows(COMMAND_BEFORE_SPAN_ROWS, |row| row.7);
}

const DASH_SPAN_ROWS: &[Row] = &[
    (
        "en",
        "hello [[- a]]",
        "h@l'oU a",
        "həlˈəʊ a",
        32502,
        0x7876_db11_50b9_7c16,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "hello [[- a]]",
        "Elo 'a",
        "ɛlo ˈa",
        28314,
        0xbf29_ab1f_10bc_584d,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "dog [[-]] cat",
        "d'0g- k'at",
        "dˈɒɡ- kˈat",
        38586,
        0x9b04_0761_a0e8_21fc,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "dog [[-]] cat",
        "(en)d'0g k'at(ru)",
        "(en)dˈɒɡ kˈat(ru)",
        38138,
        0xead4_0640_9947_2df1,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_dash_that_opens_a_span_joins_the_word_before_like_c() {
    assert_rows(DASH_SPAN_ROWS, |row| row.7);
}

const COLON_DASH_ROWS: &[Row] = &[
    (
        "it",
        "l:- |",
        "'Elle",
        "ˈɛlle",
        28202,
        0x1c6d_e2ef_d52e_c15b,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat:- |",
        "k'at k'oUl@n",
        "kˈat kˈəʊlən",
        46450,
        0x7ea5_b9b3_ad53_ac23,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "a:- b",
        "a# k'oUl@n b'i:",
        "ɐ kˈəʊlən bˈiː",
        47410,
        0xa4b3_f03a_549a_270d,
        0,
        X | IPA | WAV,
    ),
    (
        "it",
        "l:- a",
        "'Elle_| 'a:",
        "ˈɛlle ˈaː",
        35376,
        0x9ce4_8824_acbf_9fdf,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_dash_right_behind_a_colon_takes_no_pause_like_c() {
    assert_rows(COLON_DASH_ROWS, |row| row.7);
}

/// Phoneme text glued to a run of digits the voice cannot read is part of the run's word.
#[rustfmt::skip]
const DIGIT_RUN_SPAN_ROWS: &[Row] = &[
    ("en", "१२[[a]]", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, X | IPA | WAV),
    ("de", "१२[[a]]", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, X | IPA | WAV),
    ("de", "१२-[[;]] a", "_!'A:", "ˈɑː", 26302, 0x6ab3_ac31_ef5d_176b, 0, X | IPA | WAV),
];

#[test]
fn phoneme_text_glued_to_a_digit_run_is_read_like_c() {
    assert_rows(DIGIT_RUN_SPAN_ROWS, |row| row.7);
}

/// C's `TranslateClause` reads the word after phoneme text that ends in a blank as phonemes.
#[rustfmt::skip]
const CARRIED_DIGIT_RUN_ROWS: &[Row] = &[
    ("en", "cat [[ ]] १२", "k'at", "kˈat", 27644, 0x8eb1_411e_a474_0c7b, 0, X | IPA | WAV),
    ("en", "[[ ]] १२ cat", "k'at", "kˈat", 27644, 0x8eb1_411e_a474_0c7b, 0, X | IPA | WAV),
    ("de", "[[ ]] _ १२३४", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, X | IPA | WAV),
];

#[test]
fn a_digit_run_that_c_reads_as_phonemes_takes_no_pause() {
    assert_rows(CARRIED_DIGIT_RUN_ROWS, |row| row.7);
}

/// A phoneme program can delete the first phoneme of a word. C drops the word start with it.
const DELETED_WORD_START_ROWS: &[Row] = &[
    (
        "en",
        "a-[[;]] b",
        "eI b'i:",
        "eɪ bˈiː",
        32566,
        0xf398_3117_c8dd_369b,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[ ]] ; [a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[;]] [a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "b [[;]] [a",
        "b'i:_:_: 'eI",
        "bˈiː ˈeɪ",
        37194,
        0x676d_21e2_814b_29c5,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[; ;]] [a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[;]] [[;]] [a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[ ]] ; (a) b",
        "_:_:a#_:_: b'i:",
        "ɐ bˈiː",
        38672,
        0xa54b_bc51_cf43_e3ca,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[;t]] a",
        "t'eI",
        "tˈeɪ",
        27094,
        0x5f0a_89d7_2219_db4c,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "b [[;t]] a",
        "b'i:t 'eI",
        "bˈiːt ˈeɪ",
        33824,
        0x2665_5dfc_d366_374a,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "b [[;]] [a",
        "b'e:_:_: _!'A:",
        "bˈeː ˈɑː",
        40954,
        0xf0a1_5145_7835_da27,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "[[ ]] ;  [\u{200b}1,000\u{200b}",
        "_:_:W~ virgylzerozerozer'o",
        "œ̃ viʁɡylzeʁozeʁozeʁˈo",
        75126,
        0xb2b6_4776_489d_aae3,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "x[[;]][[b]]",
        "(en)'Eks(ru) b",
        "(en)ˈɛks(ru) b",
        28794,
        0x40e7_cde9_9730_3288,
        0,
        X | IPA | WAV,
    ),
    (
        "ar",
        "x[[;]][[t@]]",
        "(en)'Eks(ar) t@",
        "(en)ˈɛks(ar) tə",
        35228,
        0x2c3d_7142_592b_e81f,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "x[[;]]%",
        "(en)'Eks(ko) (en)p3s'Ent(ko)",
        "(en)ˈɛks(ko) (en)pəsˈɛnt(ko)",
        49028,
        0x143d_1ff5_f2fa_398a,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "냇가 좋다",
        "n'Ed-q-atS;'ot-tha",
        "nˈɛd-q-ɐtɕˈot-thɐ",
        58040,
        0x1327_894b_cd1f_5459,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "냇가 냇가 좋다",
        "n'Ed-q-an'Ed-q-atS;'ot-tha",
        "nˈɛd-q-ɐnˈɛd-q-ɐtɕˈot-thɐ",
        74764,
        0x726e_3d76_4815_1d03,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "냇가 좋다 냇가 좋다",
        "n'Ed-q-atS;'ot-than'Ed-q-a tS;'ot-tha",
        "nˈɛd-q-ɐtɕˈot-thɐnˈɛd-q-ɐ tɕˈot-thɐ",
        97628,
        0xe26d_b8af_ba9d_3c68,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "냇가, 냇가 바다",
        "n'Ed-q-a\nn'Ed-q-ap'ada",
        "nˈɛd-q-ɐ\nnˈɛd-q-ɐpˈɐdɐ",
        78744,
        0xd809_9f9f_593d_a932,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "é 모자",
        "(en),i:_|a#kj'u:t_|(ko)m'odZ;a",
        "(en)ˌiːɐkjˈuːt(ko)mˈodʑɐ",
        51690,
        0xb7ad_9eab_8460_3a51,
        0,
        X | IPA | WAV,
    ),
];

/// C keeps the space in front of the first word when it read the digits it has no name for as a
/// word of pauses. Expected strings are C's `--ipa` output, untrimmed; C's pauses in `-x` differ
/// (#333).
#[test]
fn unread_digits_after_a_deleted_opening_keep_the_leading_space_like_c() {
    for (text, ipa) in [
        ("[[;]] १२' cat", " kˈat"),
        ("[[;]] - १२ँ", " hˈɪndi(hi)cˈʌndɾəbˈɪndʊ(en)"),
        ("[[;]] cat", "kˈat"),
    ] {
        let Some(mut translator) =
            repo_data::load(|dir| espeak_ng::Translator::new("en", Some(dir)))
        else {
            return;
        };
        translator.set_phoneme_input(true);
        assert_eq!(translator.text_to_ipa(text).unwrap(), ipa, "{text:?}");
    }
}

/// `--ipa` output of C f0fb11a8 with phoneme input, for word spaces next to deleted phonemes
/// and unread digit runs.
const C_IPA_SPACES: &[(&str, &str, &str)] = &[
    ("en", "१२ [[;t]] cat", "t kˈat"),
    ("en", "१२ [[;]] cat", " kˈat"),
    ("de", "१२ [[;]] cat", " kˈɑːt"),
    ("it", ", [[-j;hn]] the", "jhn tˈe"),
    ("en", "a [[-R;ne-]] a", "eɪ rne ˈeɪ"),
    ("en", "[[-e;]] cat", "e kˈat"),
    ("en", "[[;]] १२ cat", " kˈat"),
    ("en", "cat १२ cat", "kˈat  kˈat"),
    ("fr", "[[-?;t %]] car", "ʔt kˈaʁ"),
    ("en", "[[:-R;jh]] [[j@]] car", "rjh jə kˈɑː"),
    ("ta", "१२ a x", " (en)ˈeɪ(ta) ˈɛks"),
    ("cmn", "१२ a x", " (en)ˈeɪ5 ˈɛ5ks(cmn)"),
    ("fr", "१२ the", " (en)ðˈə(fr)"),
    ("ru", "१२ cat", " (en)kˈat(ru)"),
    ("de", "१२ 냇가", " (ko)nˈɛd-q-ɐ(de)"),
    ("en", "१२३ a", " ˈeɪ"),
    ("en", "१२३४५ a", " ˈeɪ"),
    ("de", "१२३ [[;t]] a", "t ˈɑː"),
    ("en", "x१२ [[;t]] cat", "ˈɛks t kˈat"),
    ("en", "cat १२' [[;t]]", "kˈat t"),
    ("en", "[ [[;]] cat", "kˈat"),
    ("en", "\" [[;t]] cat", "tkˈat"),
    ("en", "cat [ [[;]] cat", "kˈat kˈat"),
];

/// `-m --ipa` output of C f0fb11a8: a say-as mode never takes unread digits as one word.
#[test]
fn unread_digits_in_say_as_match_c() {
    let cases = [
        ("en", "digits", " ˈeɪ kˈat"),
        ("en", "key", " ˈeɪ kˈat"),
        ("en", "characters", "hˌɪndiwˌɒnhˌɪnditˈuː ˈeɪ kˈat"),
        ("de", "digits", " ˈɑː kˈɑːt"),
        ("de", "key", " ˈɑː kˈɑːt"),
        (
            "de",
            "characters",
            "(en)hˌɪndi(de)ˌaɪns(en)hˌɪndi(de)tsvˈaɪ ˈɑː kˈɑːt",
        ),
    ];
    for (lang, mode, ipa) in cases {
        let Some(translator) = repo_data::load(|dir| espeak_ng::Translator::new(lang, Some(dir)))
        else {
            return;
        };
        let text = format!("<say-as interpret-as=\"{mode}\">१२ a</say-as> cat");
        let got = translator.text_to_ipa_ssml(&text).unwrap();
        assert_eq!(got, ipa, "{lang} {mode}");
    }
}

/// `--ipa` output of C f0fb11a8, with `-m` for the rows that hold markup.
const C_UNREAD_DIGITS_NEXT_TO_BRACKETS: &[(&str, &str, &str)] = &[
    ("en", "a —१२ [[;J]]", "ˈɐ ɟ"),
    ("en", "b —१२ [[;t]] a", "bˈiː t ˈeɪ"),
    ("ko", "é —१२ 모자", "(en)ˌiːɐkjˈuːt(ko) mˈodʑɐ"),
    ("en", "b[[]] १२ cat", "bˈiː kˈat"),
    ("en", "b[[]] 12 cat", "bˈiː 1 kˈat"),
    ("en", "_[[]] १२ a", "ˈeɪ"),
    ("en", "[[]][[]] १२ cat", "kˈat"),
    (
        "en",
        "[[]] <say-as interpret-as=\"digits\">१२</say-as> cat",
        " kˈat",
    ),
    (
        "en",
        "[[]] <say-as interpret-as=\"cardinal\">१२</say-as> cat",
        " kˈat",
    ),
    (
        "en",
        "[[]] <say-as interpret-as=\"digits\">12</say-as> cat",
        "1 kˈat",
    ),
    (
        "en",
        "[[a ]] <say-as interpret-as=\"tts:char\"></say-as> १२ cat",
        "a  kˈat",
    ),
    (
        "en",
        "[[a ]] <say-as interpret-as=\"tts:key\"> </say-as> १२ cat",
        "a  kˈat",
    ),
    (
        "en",
        "[[a ]] <say-as interpret-as=\"characters\">\u{a0}</say-as> 12 cat",
        "a twˈɛlv kˈat",
    ),
    (
        "en",
        "[[a ]] <say-as interpret-as=\"digits\">-</say-as> 12 cat",
        "a 1 kˈat",
    ),
    (
        "en",
        "[[a ]] <say-as interpret-as=\"digits\">१२</say-as> A cat",
        "a  ˈeɪ kˈat",
    ),
    ("en", "[[a ]] १२ A cat", "a ˈeɪ kˈat"),
    ("en", "[[]] १२ A cat", "ˈeɪ kˈat"),
    (
        "en",
        "<say-as interpret-as=\"tts:key\">[[]] </say-as> 12 cat",
        "1 kˈat",
    ),
    (
        "en",
        "[[]] <say-as interpret-as=\"tts:digits\" detail=\"2\">- cat</say-as> & cat",
        "kˈat and kˈat",
    ),
];

/// `-x` output of C f0fb11a8 with `-m`, which shows the pauses that `--ipa` does not.
const C_CARRIED_PAUSES_IN_SAY_AS: &[(&str, &str)] = &[
    (
        "[[a ]] <say-as interpret-as=\"digits\">-</say-as> cat",
        "a_:_: k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"digits\">-</say-as> १२ cat",
        "_| k'at",
    ),
    (
        "<say-as interpret-as=\"tts:key\">[[]] </say-as> १२ cat",
        "_| k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"digits\">-5</say-as> cat",
        "f'aIv k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"digits\">-12</say-as> cat",
        "tw'Elv k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"digits\">-A</say-as> cat",
        "_| a# k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"tts:digits\" detail=\"3\">-</say-as> 12 cat",
        "tw'Elv k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"digits\">- </say-as> 12 cat",
        "1 k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"digits\">-\n</say-as> 12 cat",
        "tw'Elv k'at",
    ),
    (
        "[[a ]] <say-as interpret-as=\"cardinal\">-\t</say-as> cat",
        "a k'at",
    ),
    (
        "[[]] <say-as interpret-as=\"glyphs\">\n-</say-as> '5",
        "_:_:f'aIv",
    ),
    (
        "[[]] <say-as interpret-as=\"glyphs\">..</say-as> %",
        "_| d'0t p3s'Ent",
    ),
    (
        "[[]] <say-as interpret-as=\"foo\">\r---</say-as> %5 x",
        "p3s'Ent f'aIv 'Eks",
    ),
    (
        "[[a ]] <say-as interpret-as=\"telephone\">- 5</say-as>",
        "'a_:_:",
    ),
    (
        "[[a ]] <say-as interpret-as=\"cardinal\">- a</say-as>",
        "a_:_: 'eI",
    ),
    (
        "[[a ]] <say-as interpret-as=\"tts:spell\">- ;</say-as> 1",
        "a_:_: w'0n",
    ),
];

/// `-x` output of C f0fb11a8 with `-m` for `tts:key` bodies that C makes blank.
const C_CARRIED_PAUSES_PAST_BLANK_KEYS: &[(&str, &str)] = &[
    (
        "[[]] <say-as interpret-as=\"tts:key\">--</say-as> १२ cat",
        "_| k'at",
    ),
    (
        "[[a ]] <say-as interpret-as=\"tts:key\">__</say-as> %5",
        "a f'aIv",
    ),
    (
        "[[]] <say-as interpret-as=\"tts:key\">''</say-as> %5",
        "f'aIv",
    ),
];

/// `-x` output of C f0fb11a8 with `-m` for dashes, dots and letters after phoneme input.
const C_CARRIED_DASHES_AND_DOTS: &[(&str, &str)] = &[
    ("1[[]] A\u{301}", "w'0n 'a"),
    ("a[[]]A😀", "a# a# gr'InIN f'eIs"),
    ("1[[]] AB\u{3a9}", "w'0n 'ab 'oUmIg@_"),
    ("1[[]] \u{c1}\u{3a9}", "w'0n 'A:r- 'oUmIg@_"),
    ("[[]] \n- %5", "p3s'Ent f'aIv"),
    ("[[]] --- %5", "p3s'Ent f'aIv"),
    ("[[]] \r--- %5 x", "p3s'Ent f'aIv 'Eks"),
    ("[[]] - %5", "f'aIv"),
    ("[[]] -- %5", "f'aIv"),
    ("[[a ]]--cat", "a_:_: k'at"),
    ("[[a ]] -- cat", "a_:_: k'at"),
    ("[[a ]] -\ncat", "a k'at"),
];

/// `-x -m` output of C f0fb11a8 with phoneme input, for words that take `FLAG_PHONEMES` from the
/// phoneme text before them.
const C_CARRIED_WORDS: &[(&str, &str, &str)] = &[
    ("en", "[[a ]] B\u{301}\u{42f}", "a b j'a:"),
    ("en", "[[a ]] B\u{301}\u{3a9}", "a b 'oUmIg@_"),
    ("en", "1[[]] AB. cat", "w'0n ab k'at"),
    ("en", "1[[]]-AB cat", "w'0nab k'at"),
    ("en", "1[[]] AB's cat", "w'0n ab k'at"),
    ("en", "1[[]] ABs cat", "w'0n ab k'at"),
    ("en", "1[[]] ABCde cat", "w'0n ab s,i:d,i:;'i: k'at"),
    ("en", "1[[]] AB[[x]] cat", "w'0n ab x k'at"),
    ("en", "1[[]] _ AB cat", "w'0n ab k'at"),
    ("en", "1[[]] -- AB cat", "w'0n_:_: ab k'at"),
    ("en", "1[[]] 'AB cat", "w'0n_:_: ab k'at"),
    ("en", "1[[]] AB\u{3a9} cat", "w'0n 'ab 'oUmIg@_ k'at"),
    ("en", "1[[]] \u{3a9}\u{3a8} cat", "w'0n k'at"),
    ("en", "1[[]] A\u{301} cat", "w'0n 'a k'at"),
    ("en", "1[[]] A\u{ad}B cat", "w'0n ab k'at"),
    ("en", "1[[]] \u{ff21}\u{ff22} cat", "w'0n k'at"),
    ("en", "1[[]] \u{b9} cat", "w'0n k'at"),
    ("en", "1[[]] %% cat", "w'0n k'at"),
    ("en", "1[[]] 12 AB cat", "w'0n 1 'ab k'at"),
    ("en", "1[[]] 12.5.6 cat", "w'0n 1 k'at"),
    (
        "ru",
        "1[[]] \u{42f}\u{301} cat",
        "V#d;'in_ 'ja (en)k'at(ru)",
    ),
    ("hi", "1[[]] \u{967}\u{968} \u{915}", "'e:k 1 k'@"),
    ("de", "1[[]] 1,5,6 da", "_'aIns 1 z'Eks d'A:"),
    ("tr", "1[[]] II kedi", "b'iR ked'I"),
    ("ga", "1[[]] AB cat", "@h'e:n ab k'0t["),
    (
        "en",
        "1[[]] <say-as interpret-as=\"characters\">AB</say-as> cat",
        "w'0n_:_: k'at",
    ),
    (
        "en",
        "1[[]] <say-as interpret-as=\"characters\">ab</say-as> cat",
        "w'0n_:_: ab k'at",
    ),
    (
        "en",
        "1[[]] <say-as interpret-as=\"digits\">12</say-as> cat",
        "w'0n 1 k'at",
    ),
    (
        "en",
        "1[[]] <prosody rate=\"slow\">AB</prosody> cat",
        "w'0n ab k'at",
    ),
    ("en", "1[[]] <sub alias=\"XY\">q</sub> cat", "w'0n x k'at"),
];

/// `-x -m` output of C f0fb11a8 with phoneme input, for words that stay text after phoneme text,
/// or that phoneme text is glued to.
const C_WORDS_LEFT_AS_TEXT: &[(&str, &str, &str)] = &[
    ("en", "1[[]] Ab cat", "w'0n 'ab k'at"),
    ("en", "1[[]] -AB cat", "w'0n 'ab k'at"),
    ("en", "1[[]] (AB cat", "w'0n_:_: 'ab k'at"),
    ("en", "1[[]] %%AB cat", "w'0n p3s'Entp3s'Ent 'ab k'at"),
    ("en", "1[[]] ([[x]] cat", "w'0n k'at"),
    ("en", "1[[]] ([[x a]] cat", "w'0n a k'at"),
    ("en", "[[123456]] cat", "1 k'at"),
    ("en", "[[5]] IV cat", "r,oUm@n_ f'o@ k'at"),
    ("en", "[[5]]IV cat", "r,oUm@n_ f'o@ k'at"),
    ("en", "[[5 ]] IV cat", "iv k'at"),
    (
        "hi",
        "1[[]] 1,23,456 \u{915}",
        "'e:k 'e:k l'a:k#_! t'e:is h'VJa:r_! c'a:rs'O: c#'Vp:@n k'@",
    ),
    ("nl", "1[[]] IJs kat", "_! 'e:n _!'EIs k'At"),
    ("en", "[[a ]] \u{42f}\u{301} cat", "a j'a: a#kj'u:t_ k'at"),
    ("en", "[[a]] B\u{301}\u{42f}", "a b j'a:"),
    ("en", "[[a ]] b\u{301}\u{42f}", "a b j'a:"),
];

/// `-x -m` output of C f0fb11a8 with phoneme input. C cuts a phoneme word that starts with 5 to 32
/// digits into the groups of a number; digits later in the word (`a12345`) stay whole.
const C_PHONEME_DIGIT_GROUPS: &[(&str, &str, &str)] = &[
    ("en", "[[12345]] cat", "1 3 k'at"),
    ("en", "[[12345678]] cat", "1 3 k'at"),
    ("en", "[[012345]] cat", "01 3 k'at"),
    ("en", "[[a 12345]] cat", "a 1 3 k'at"),
    ("en", "[[a12345]] cat", "a1 k'at"),
    ("en", "x[[12345]]y", "'Eks 1 3 w'aI"),
    (
        "en",
        "[[11111111111111111111111111111111]] cat",
        "11 111 111 111 111 111 111 111 111 111 111 k'at",
    ),
    ("en", "1[[]] 123456 cat", "w'0n 1 k'at"),
    ("en", "1[[]] 12345 cat", "w'0n 1 3 k'at"),
    ("en", "1[[]] 12345678 cat", "w'0n 1 3 k'at"),
    ("en", "1[[]] 012345 cat", "w'0n 01 3 k'at"),
    ("en", "1[[]] 12345.6 cat", "w'0n 1 3 k'at"),
    ("en", "1[[]] 1234567890123 cat", "w'0n 1 1 k'at"),
    (
        "en",
        "[[11111aeiaeiaeiaeiaeiaeiaeiaei]] cat",
        "11 111aei;aei;aei;aei;aei;a k'at",
    ),
    ("de", "[[012345]] cat", "3 k'A:t"),
    ("hi", "[[012345]] cat", "1 (en)k'at(hi)"),
    ("fr", "1[[]] 1234567890123 cat", "'W~ 1 1 k'a"),
];

/// `-x -m` output of C f0fb11a8 with phoneme input, for the words and numbers that C reads after
/// the digits of a phoneme word, and the punctuation next to a phoneme word.
const C_PHONEME_WORD_CONTEXT: &[(&str, &str, &str)] = &[
    ("en", "cat.-[[a]]", "k'at- a"),
    ("en", "1[[]] cat.-[[a]]", "w'0n k'at- a"),
    ("en", "(cat.-[[1]] dog", "_:_:k'at- 1 d'0g"),
    ("en", "cat..-[[x]]", "k'at- x"),
    ("en", "cat._-[[1]] dog", "k'at d'0t- 1 d'0g"),
    ("cs", "[[a ]] B.-A", "a b'a:"),
    ("cs", "[[a ]] B.- A", "a b 'a:"),
    ("cs", "[[a ]] B.-1", "a b _ j'eden"),
    ("en", "1[[]] AB.-cd", "w'0n abs,i:d'i:"),
    ("en", "1[[]] AB.- cd", "w'0n ab s,i:d'i:"),
    ("en", "1[[]] AB..-cd", "w'0n abs,i:d'i:"),
    ("en", "1[[]] AB.-1", "w'0n ab _ w'0n"),
    ("en", "1[[]] AB-1", "w'0n ab _ w'0n"),
    ("en", "1[[]] AB  -1", "w'0n ab _ w'0n"),
    ("en", "1[[]] A1-1", "w'0n a w'0n d'aS w'0n"),
    ("en", "[[a ]] 5  -1%", "a d'aS w'0n p3s'Ent"),
    ("en", "2[[]]5- 1", "t'u: d'aS w'0n"),
    ("de", "1[[]] 5  -1", "_'aIns Str'IC _'aIns"),
    ("en", "1[[]] %[[a]].-cd", "w'0n a d'0ts,i:d'i:"),
    ("en", "1[[]] %[[a]]. cat", "w'0n a d'0t k'at"),
    ("en", "1[[]] ([[a]].. cat", "w'0n d'0t k'at"),
    ("en", "1[[]] 1-2", "w'0n 1 d'aS t'u:"),
    ("en", "1[[]] 9-11 cat", "w'0n d'aS Il'Ev@n k'at"),
    ("en", "1[[]] 1.5-2", "w'0n 1 d'aS t'u:"),
    ("en", "[[1]]-2", "1 d'aS t'u:"),
    ("en", "[[a1]]-2", "a1 d'aS t'u:"),
    ("de", "1[[]] 10-30", "_'aIns 1 Str'IC dr'aIsIC"),
    ("en", "1[[]] 10:30", "w'0n 10 T'3:ti"),
    ("en", "1[[]] 10:5", "w'0n 10 k'oUl@n f'aIv"),
    ("en", "[[1]]:30", "1 T'3:ti"),
    ("en", "[[1a]]:30", "1a k'oUl@n T'3:ti"),
    ("de", "1[[]] 10:30", "_'aIns 1 _|u:r dr'aIsIC"),
    ("fr", "1[[]] 10:30", "'W~ 1 'Wr tr'A~t"),
    ("en", "1[[]] 10's", "w'0n 10 z"),
    ("en", "1[[]] 5's dogs", "w'0n z d'0gz"),
    ("en", "1[[]] 10'll", "w'0n 10 @L"),
    ("nl", "1[[]] 10's", "_! 'e:n 1 s"),
    ("tr", "1[[]] 10'da", "b'iR 1 d'a"),
    ("en", "[[1]]'s cat", "1_:_: 'Es k'at"),
    ("en", "[[1]]-[[1]]'s cat", "1- 1_:_: 'Es k'at"),
    ("en", "[[a]]-[[1a]]'ll cat", "a 1a_:_: ,El'El k'at"),
    ("en", "1[[]] 1,000 cat", "w'0n 1 k'at"),
    ("en", "1[[]] 12,000 cat", "w'0n 1 k'at"),
    ("en", "1[[]] 1,000,000 cat", "w'0n 1 k'at"),
    ("en", "1[[]] 1,001 cat", "w'0n 1 @n w'0n k'at"),
    ("en", "1[[]] 1,000a cat", "w'0n 1 'eI k'at"),
    ("en", "1[[]] 1,000.5 cat", "w'0n 1 pOInt f'aIv k'at"),
    (
        "en",
        "1[[]] 1,234 cat",
        "w'0n 1 t'u:h'VndrI2d@n T'3:ti f'o@ k'at",
    ),
    (
        "en",
        "1[[]] a,000 cat",
        "w'0n a# z'i@roUz'i@roU z'i@roU k'at",
    ),
    ("en", "1[[]] 5IV cat", "w'0n 'Iv k'at"),
    ("en", "1[[]] 5 IV cat", "w'0n r,oUm@n_ f'o@ k'at"),
    ("en", "[[]] '5IV", "'Iv"),
    ("en", "1[[]] 5a cat", "w'0n 'eI k'at"),
    ("en", "1[[]] 5A cat", "w'0n 'eI k'at"),
    ("en", "1[[]] 5 a cat", "w'0n a# k'at"),
    ("en", "1[[]] 12345a cat", "w'0n 1 3r- 'eI k'at"),
    ("en", "[[a 5]]IV cat", "a r,oUm@n_ f'o@ k'at"),
    ("en", "[[5]]a cat", "a# k'at"),
    ("de", "1[[]] 1.000 cat", "_'aIns 1 k'A:t"),
    ("de", "1[[]] 1.000.000 cat", "_'aIns 1 k'A:t"),
    ("it", "1[[]] 1.000 cat", "'uno 1 k'at"),
    ("fr", "1[[]] 1 000 cat", "'W~ 1 k'a"),
    ("fr", "1[[]] 1.000 cat", "'W~ 1 k'a"),
    ("fr", "1[[]] 5IV cat", "'W~ 'iv k'a"),
    ("fr", "1[[]] 1  000 cat", "'W~ 1 zerozero zer'o k'a"),
    ("de", "1[[]] 1\t000 cat", "_'aIns 1 n'Uln'Ul n'Ul k'A:t"),
    (
        "de",
        "1[[]] 1.000001 cat",
        "_'aIns 1 n'Uln'Ul_!n'Ul n'Uln'Ul_!_'aIns k'A:t",
    ),
    ("nl", "1[[]] 1 001 cat", "_! 'e:n 1 _! 'e:n k'At"),
    ("hu", "1[[]] 1 001 cat", "_! 'EJ 1 _! 'EJ ts'At"),
    ("pt", "1[[]] 1.000,5 cat", "'um 1 _v'irgul& s'iNku k'at"),
    ("fr", "[[1]]000 cat", "1 k'a"),
    ("fr", "[[1]] 000 cat", "1 zerozero zer'o k'a"),
    ("en", "[[1,]]000 cat", "1 k'at"),
    ("en", "[[1,]] 000 cat", "1 k'at"),
    ("es", "1[[]] 5IV cat", "'uno 'ib k'at"),
    (
        "ru",
        "1[[]] 1 000 cat",
        "V#d;'in_ 1 n'oln'ol n'ol (en)k'at(ru)",
    ),
    ("ru", "1[[]] 5a cat", "V#d;'in_ (en)'eI k'at(ru)"),
    ("hi", "1[[]] 5a cat", "'e:k (en)'eI k'at(hi)"),
    ("hi", "1[[]] 12345a cat", "'e:k 1 (en)'eI k'at(hi)"),
    ("ta", "1[[]] 12345a cat", "'onRU 1 (en)'eI k'at(ta)"),
    ("cmn", "1[[]] 5a cat", "j'i55_| (en)eI22_| ka11t(cmn)_|"),
    ("cmn", "1[[]] 1,000 cat", "j'i55_| (en)ka22t(cmn)_|"),
];

/// `-x -m` output of C f0fb11a8 with phoneme input, for tone numbers in phoneme words.
const C_PHONEME_WORD_TONES: &[(&str, &str, &str)] = &[
    ("cmn", "1[[]] AB3 cat", "j'i55_| a3b_| (en)ka11t(cmn)_|"),
    (
        "cmn",
        "dog [[a 12345 b]] cat",
        "(en)d'055g(cmn)_| a55_| b_| (en)k'a55t(cmn)_|",
    ),
    ("cmn", "1[[]] 12 cat", "j'i55_| (en)ka22t(cmn)_|"),
    ("cmn", "[[a12345]] cat", "a5_| (en)ka11t(cmn)_|"),
    ("cmn", "[[5a]] cat", "a5_| (en)ka11t(cmn)_|"),
    (
        "yue",
        "dog [[a 12345 b]] cat",
        "(en)d'01g(yue)_| a1_| b_| (en)k'a1t(yue)_|",
    ),
];

/// Position and length of each word event of C f0fb11a8 `espeak_Synth` with phoneme input.
type WordEvents = &'static [(u32, u32)];
const C_PHONEME_WORD_EVENTS: &[(&str, &str, WordEvents)] = &[
    (
        "en",
        "1[[]] 12 cat dog",
        &[(1, 1), (7, 2), (10, 3), (14, 3)],
    ),
    ("en", "cat [[a b]] dog", &[(1, 3), (7, 1), (9, 1), (13, 3)]),
    (
        "en",
        "dog [[a 12345678 b]] cat",
        &[(1, 3), (7, 1), (9, 8), (9, 8), (18, 1), (22, 3)],
    ),
    (
        "en",
        "[[12, 345]] cat dog",
        &[(3, 3), (7, 3), (13, 3), (17, 3)],
    ),
    ("en", "[[a||b c]] dog", &[(3, 4), (4, 4), (8, 1), (12, 3)]),
    ("en", "cat [[' a]] dog", &[(1, 3), (9, 1), (13, 3)]),
    (
        "en",
        "1[[]] I I cat dog",
        &[(1, 1), (7, 1), (9, 1), (11, 3), (15, 3)],
    ),
    (
        "en",
        "1[[]] A A [[a]] cat",
        &[(1, 1), (7, 1), (9, 1), (13, 1), (17, 3)],
    ),
    (
        "en",
        "1[[]] I [[I]] I cat",
        &[(1, 1), (7, 1), (11, 1), (15, 1), (17, 3)],
    ),
    (
        "en",
        "dog [[12345]] 12345 cat",
        &[
            (1, 3),
            (7, 5),
            (7, 5),
            (15, 5),
            (16, 5),
            (15, 5),
            (16, 5),
            (16, 5),
            (21, 3),
        ],
    ),
    (
        "ru",
        "1[[]] 1 1 cat dog",
        &[(1, 1), (7, 1), (9, 1), (11, 3), (15, 3)],
    ),
    (
        "hi",
        "1[[]] :|| A cat dog",
        &[(1, 1), (11, 1), (13, 3), (17, 3)],
    ),
    (
        "hi",
        "1[[]] 12345 cat dog",
        &[(1, 1), (7, 5), (13, 3), (17, 3)],
    ),
    (
        "cmn",
        "dog [[a 12345 b]] cat",
        &[(1, 3), (7, 1), (15, 1), (19, 3)],
    ),
    ("si", "\u{1}B- -as", &[(5, 3), (5, 3), (5, 3)]),
    ("si", "x \u{1}B- -as", &[(1, 1), (7, 3), (7, 3)]),
    (
        "si",
        "\u{1}B- -as -as",
        &[(5, 3), (5, 3), (5, 3), (9, 3), (9, 3)],
    ),
    (
        "si",
        "\u{1}B11-as1",
        &[(4, 1), (5, 4), (5, 4), (5, 4), (8, 1)],
    ),
    ("en", "\u{1}B- -as", &[(5, 3)]),
    ("en", "\u{1}B- -as -as", &[(5, 3), (9, 3)]),
    ("en", "[[_^_de]] [[:]]", &[(3, 5)]),
    ("en", "[[_^_de]] [[:]] the", &[(3, 5), (17, 3)]),
    ("ru", "[[_^_de]] [[:]] the", &[(3, 5), (17, 3)]),
    ("en", "[[_^_de]] [[:]] (x)", &[(3, 5), (18, 1)]),
    ("en", "[[_^_de]] [[:]](x)", &[(3, 5), (17, 1)]),
    ("en", "[[_^_de _:]] [[:]]", &[(3, 5), (9, 2)]),
    ("ru", "[[_^_fr]] the [[:n]]", &[(3, 5), (11, 3), (17, 2)]),
    ("hi", "[[_^_de]] the [[:a]]", &[(3, 5), (11, 3), (17, 2)]),
];

#[test]
fn word_events_of_phoneme_words_match_c() {
    use espeak_ng::{EspeakNg, EventKind};
    let mut failures = Vec::new();
    for &(lang, text, expected) in C_PHONEME_WORD_EVENTS {
        let Some(mut engine) =
            repo_data::load(|dir| EspeakNg::builder().voice(lang).data_dir(dir).build())
        else {
            return;
        };
        engine.set_phoneme_input(true);
        let (_, _, events) = engine.synth_with_events(text).unwrap();
        let words = events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Word(_)));
        let got: Vec<(u32, u32)> = words.map(|e| (e.text_position, e.length)).collect();
        if got != expected {
            failures.push(format!("{lang} {text:?}: {got:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn tones_in_phoneme_words_match_c() {
    assert_mnemonics(C_PHONEME_WORD_TONES);
}

#[test]
fn long_digit_runs_in_phoneme_words_match_c() {
    assert_mnemonics(C_PHONEME_DIGIT_GROUPS);
}

#[test]
fn words_after_the_digits_of_a_phoneme_word_match_c() {
    assert_mnemonics(C_PHONEME_WORD_CONTEXT);
}

fn assert_mnemonics(rows: &[(&str, &str, &str)]) {
    let mut failures = Vec::new();
    for &(lang, text, mnemonics) in rows {
        let Some(mut translator) =
            repo_data::load(|dir| espeak_ng::Translator::new(lang, Some(dir)))
        else {
            return;
        };
        translator.set_phoneme_input(true);
        let doc = translator.translate_ssml(text, Default::default()).unwrap();
        let got = doc.mnemonic_lines(None, None).unwrap().join("\n");
        if got.trim() != mnemonics {
            failures.push(format!("{lang} {text:?}: {got:?}, expected {mnemonics:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn words_carried_from_phoneme_input_match_c() {
    assert_mnemonics(C_CARRIED_WORDS);
}

#[test]
fn words_left_as_text_after_phoneme_input_match_c() {
    assert_mnemonics(C_WORDS_LEFT_AS_TEXT);
}

/// (voice, text, C f0fb11a8, port) as `-x -m` output with phoneme input. Only the `_^_ru` row comes
/// from the phoneme text: `II\u{1f600}` and `AB cat` differ in plain text too.
const KNOWN_DIFFERENCES_FROM_C: &[(&str, &str, &str, &str)] = &[
    ("en", "१२a a", "_! 'eI 'eI", "a# 'eI"),
    ("en", "-[[_^_ru]]", "(bn)&:i~", "(ru)"),
    (
        "en",
        "[[a ]] II\u{1f600}",
        "a 'I;aI gr'InIN f'eIs",
        "a r,oUm@n_ t'u: gr'InIN f'eIs",
    ),
    (
        "vi",
        "1[[]] AB cat",
        "m'o6t[_| a1b_| (en)k'a7t(vi)_|",
        "m'o6t[_| a1b_| (en)k'a1t(vi)_|",
    ),
];

/// Fails when a fix changes one of these, so that its row moves to a table that matches C.
#[test]
fn known_differences_from_c_are_unchanged() {
    let rows: Vec<_> = KNOWN_DIFFERENCES_FROM_C
        .iter()
        .map(|&(lang, text, c, port)| {
            assert_ne!(c, port);
            (lang, text, port)
        })
        .collect();
    assert_mnemonics(&rows);
}

#[test]
fn a_key_word_after_phoneme_input_matches_c() {
    let Some(mut translator) = repo_data::load(|dir| espeak_ng::Translator::new("en", Some(dir)))
    else {
        return;
    };
    translator.set_phoneme_input(true);
    let text = "[[]] <say-as interpret-as=\"tts:key\">5-</say-as> cat";
    let doc = translator.translate_ssml(text, Default::default()).unwrap();
    let got = doc.mnemonic_lines(None, None).unwrap().join("\n");
    assert_eq!(got.trim(), "_| h,aIf@n_! k'at");
}

#[test]
fn carried_pauses_in_say_as_match_c() {
    let Some(mut translator) = repo_data::load(|dir| espeak_ng::Translator::new("en", Some(dir)))
    else {
        return;
    };
    translator.set_phoneme_input(true);
    for &(text, mnemonics) in C_CARRIED_PAUSES_IN_SAY_AS
        .iter()
        .chain(C_CARRIED_DASHES_AND_DOTS)
        .chain(C_CARRIED_PAUSES_PAST_BLANK_KEYS)
    {
        let doc = translator.translate_ssml(text, Default::default()).unwrap();
        let got = doc.mnemonic_lines(None, None).unwrap().join("\n");
        assert_eq!(got.trim(), mnemonics, "{text:?}");
    }
}

/// C also reads the one-letter key as phoneme input, which the port does not, so only the
/// words after the key are compared.
#[test]
fn a_one_letter_key_ends_the_carried_phoneme_input_like_c() {
    let Some(mut translator) = repo_data::load(|dir| espeak_ng::Translator::new("en", Some(dir)))
    else {
        return;
    };
    translator.set_phoneme_input(true);
    for (text, rest) in [
        (
            "[[]] <say-as interpret-as=\"tts:key\">x</say-as> & cat",
            " and kˈat",
        ),
        (
            "[[]] <say-as interpret-as=\"tts:key\">x</say-as> A cat",
            " ɐ kˈat",
        ),
    ] {
        let got = translator.text_to_ipa_ssml(text).unwrap();
        assert!(got.ends_with(rest), "{text:?}: {got:?}");
    }
}

/// C also writes a space at the end of the first row, which the port does not write.
#[test]
fn a_lone_letter_before_unread_digits_keeps_its_alphabet_name_like_c() {
    let Some(translator) = repo_data::load(|dir| espeak_ng::Translator::new("en", Some(dir)))
    else {
        return;
    };
    for (text, ipa) in [
        ("क १२", "hˈɪndi(hi)kˈə(en)"),
        ("a क १२३ b", "ɐ hˈɪndi(hi)kˈə(en)  bˈiː"),
        ("क १२ क", "hˈɪndi(hi)kˈə(en)  hˈɪndi(hi)kˈə(en)"),
    ] {
        assert_eq!(translator.text_to_ipa(text).unwrap(), ipa, "{text:?}");
    }
}

#[test]
fn unread_digits_next_to_brackets_match_c() {
    let mut failures = Vec::new();
    for &(lang, text, ipa) in C_UNREAD_DIGITS_NEXT_TO_BRACKETS {
        let Some(mut translator) =
            repo_data::load(|dir| espeak_ng::Translator::new(lang, Some(dir)))
        else {
            return;
        };
        translator.set_phoneme_input(true);
        let got = match text.contains('<') {
            true => translator.text_to_ipa_ssml(text),
            false => translator.text_to_ipa(text),
        }
        .unwrap();
        if got != ipa {
            failures.push(format!("{lang} {text:?}: {got:?}, C {ipa:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn word_spaces_next_to_deleted_phonemes_and_digit_runs_match_c() {
    let mut failures = Vec::new();
    for &(lang, text, ipa) in C_IPA_SPACES {
        let Some(mut translator) =
            repo_data::load(|dir| espeak_ng::Translator::new(lang, Some(dir)))
        else {
            return;
        };
        translator.set_phoneme_input(true);
        let got = translator.text_to_ipa(text).unwrap();
        if got != ipa {
            failures.push(format!("{lang} {text:?}: {got:?}, C {ipa:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// C also writes a space after the name, which the port does not write; hence the trim.
#[test]
fn a_symbol_before_unread_digits_keeps_its_whole_name_like_c() {
    for lang in ["ar", "ko"] {
        let Some(translator) = repo_data::load(|dir| espeak_ng::Translator::new(lang, Some(dir)))
        else {
            return;
        };
        let got = translator.text_to_ipa("& १२").unwrap();
        assert_eq!(got.trim_end(), format!("(en)ˈampəsˌand({lang})"), "{lang}");
    }
}

#[test]
fn a_deleted_phoneme_takes_the_start_of_its_word_along_like_c() {
    assert_rows(DELETED_WORD_START_ROWS, |row| row.7);
}

#[test]
fn phoneme_span_edges_match_c() {
    assert_rows(ROWS, |row| row.7);
}

/// `--punct` names `$` after the article `a`, which C reads as a word (`a#`), and Welsh names the
/// brackets and `$` in English through `LookupCharName`.
#[test]
fn punct_names_after_article_and_in_switched_language_match_c() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let cases = [
        (
            "en",
            "a$",
            Expected {
                x: Some("a#d'0l3"),
                ipa: Some("ɐdˈɒlə"),
                wav: Some((30312, 0xb463c5808e025a6d)),
                events: None,
            },
        ),
        (
            "cy",
            "(\u{1}3F$)",
            Expected {
                x: Some("(en) l'Eftpa#r,En _: d'0l3 r'aItpa#r,En (cy)_!"),
                ipa: Some("(en) lˈɛftpɐɹˌɛn  dˈɒlə ɹˈaɪtpɐɹˌɛn (cy)"),
                wav: Some((76762, 0x4edbf766082569fc)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "--punct"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{voice} {field} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// C adds the `-g` pause behind a phoneme only. A `-` is a mark on the phoneme before it, not a
/// phoneme.
#[test]
fn a_word_gap_needs_a_phoneme_before_it_like_c() {
    let cases = [
        (
            "( [[- o]]",
            Expected {
                x: None,
                ipa: None,
                wav: Some((38248, 0x3258_180e_db0f_c326)),
                events: None,
            },
        ),
        (
            "[[a ]][[,]] [[- o]]",
            Expected {
                x: None,
                ipa: None,
                wav: Some((58552, 0xafdf_4334_1ff5_fcd0)),
                events: None,
            },
        ),
        (
            "[[-||a ]] the",
            Expected {
                x: None,
                ipa: None,
                wav: Some((27994, 0xbf4b_e763_3bbe_8c4a)),
                events: None,
            },
        ),
        (
            "[[- a- b]] the",
            Expected {
                x: None,
                ipa: None,
                wav: Some((32096, 0x9718_bad2_f9ae_15e4)),
                events: None,
            },
        ),
        (
            "[[t- - a]] b",
            Expected {
                x: Some("t-_ a_ b'i:_"),
                ipa: None,
                wav: Some((39366, 0x277b_d380_f607_23b2)),
                events: None,
            },
        ),
        (
            "[[-]] the",
            Expected {
                x: Some("D'@2_"),
                ipa: None,
                wav: Some((27118, 0x4520_f22b_fa86_f3ce)),
                events: None,
            },
        ),
        (
            "[[_^_de a - a a]] b",
            Expected {
                x: Some("(de)_ a_ a_ a_ b'A~_"),
                ipa: None,
                wav: Some((47678, 0x7be7_a9f3_1f99_c3ba)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(input, want)| {
            differing_fields(&["-v", "en-us", "-g", "5"], "en-us", input, want)
                .into_iter()
                .map(move |field| format!("{field} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

#[test]
fn a_word_gap_follows_a_switched_word_like_c() {
    let cases = [
        (
            "fr",
            "the",
            Expected {
                x: Some("(en)D'@(fr)_"),
                ipa: Some("(en)ðˈə(fr)"),
                wav: Some((32506, 0xe000_5b95_61af_9f32)),
                events: None,
            },
        ),
        (
            "fr",
            "the the",
            Expected {
                x: Some("(en)D'@_ D@(fr)_"),
                ipa: Some("(en)ðˈə ðə(fr)"),
                wav: Some((47502, 0x0b2f_0088_dc2e_3672)),
                events: None,
            },
        ),
        (
            "de",
            "the, the",
            Expected {
                x: Some("(en)D'@(de)_\n(en)D'@(de)_"),
                ipa: None,
                wav: Some((62134, 0x8d74_579e_6e5c_ec27)),
                events: None,
            },
        ),
        (
            "fr",
            "chat the",
            Expected {
                x: Some("S'a_ (en)D@(fr)_"),
                ipa: Some("ʃˈa (en)ðə(fr)"),
                wav: Some((49972, 0x9963_ec01_97c1_eb12)),
                events: None,
            },
        ),
        (
            "fr",
            "the cat",
            Expected {
                x: Some("(en)D@(fr)_ k'a_"),
                ipa: Some("(en)ðə(fr) kˈa"),
                wav: Some((49032, 0x9639_24c6_3604_3207)),
                events: None,
            },
        ),
        (
            "fr",
            "to be [[-]]",
            Expected {
                x: None,
                ipa: None,
                wav: Some((54156, 0xbe16_f62f_0617_1a6e)),
                events: None,
            },
        ),
        (
            "fr",
            "the cat [[-]]",
            Expected {
                x: Some("(en)D'@(fr)_ ka_"),
                ipa: Some("(en)ðˈə(fr) ka"),
                wav: Some((48110, 0x1913_1a1b_fca0_b260)),
                events: None,
            },
        ),
        (
            "fr",
            "the [[-]]",
            Expected {
                x: None,
                ipa: None,
                wav: Some((38010, 0xec53_9cfb_4916_29d1)),
                events: None,
            },
        ),
        (
            "hi",
            "the [[a]]",
            Expected {
                x: Some("(en)D'@(hi)_ a_"),
                ipa: Some("(en)ðˈə(hi) a"),
                wav: Some((45048, 0xc677_3794_dbc5_e7a8)),
                events: None,
            },
        ),
        (
            "ru",
            "дом the дом",
            Expected {
                x: Some("d'om_ (en)D@(ru)_ d'om_"),
                ipa: Some("dˈom (en)ðə(ru) dˈom"),
                wav: Some((67426, 0x768c_e70e_76a5_6f9e)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-g", "20"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// C gives a symbol that `--punct` names at the clause end no `sourceix`, so the `-g` pause of the
/// word before it is left out.
#[test]
fn no_word_gap_comes_before_a_symbol_named_at_the_clause_end_like_c() {
    let cases = [
        (
            "en",
            "cat %",
            Expected {
                x: Some("k'atp3s'Ent_"),
                ipa: Some("kˈatpəsˈɛnt"),
                wav: Some((56346, 0xd219_5350_c408_fc57)),
                events: None,
            },
        ),
        (
            "en",
            "% %",
            Expected {
                x: Some("p3s'Entp3s'Ent_"),
                ipa: Some("pəsˈɛntpəsˈɛnt"),
                wav: Some((63172, 0xf47f_6fc6_e24b_d6c1)),
                events: None,
            },
        ),
        (
            "en",
            "cat % b",
            Expected {
                x: Some("k'at_ p3s'Ent_ b'i:_"),
                ipa: Some("kˈat pəsˈɛnt bˈiː"),
                wav: Some((84428, 0x25f1_0f0b_7d12_f9b2)),
                events: None,
            },
        ),
        (
            "fr",
            "the %",
            Expected {
                x: Some("(en)D@(fr)purs'A~_"),
                ipa: Some("(en)ðə(fr)puʁsˈɑ̃"),
                wav: Some((47574, 0x95eb_d9cd_718b_f335)),
                events: None,
            },
        ),
        (
            "de",
            "% the %",
            Expected {
                x: Some("pro:ts'Ent_ (en)D@(de)pro:ts'Ent_"),
                ipa: Some("pɾoːtsˈɛnt (en)ðə(de)pɾoːtsˈɛnt"),
                wav: Some((87396, 0xdfcc_f794_429d_03f8)),
                events: None,
            },
        ),
        (
            "ru",
            "дом %",
            Expected {
                x: Some("d'omp@-rV#ts'Ent_"),
                ipa: Some("dˈomprʌtsˈɛnt"),
                wav: Some((53722, 0x223b_3c07_3843_165c)),
                events: None,
            },
        ),
        (
            "mr",
            ".",
            Expected {
                x: Some("(en)d'0t(mr)_"),
                ipa: Some("(en)dˈɒt(mr)"),
                wav: Some((34372, 0x10cb_4975_31a6_0c88)),
                events: None,
            },
        ),
        (
            "de",
            "¡",
            Expected {
                x: Some("(en)Inv,3:tI2d,Ekskl@m'eIS@n(de)_"),
                ipa: Some("(en)ɪnvˌɜːtɪdˌɛkskləmˈeɪʃən(de)"),
                wav: Some((66292, 0x65f1_d556_a975_e332)),
                events: None,
            },
        ),
        (
            "fi",
            "‥",
            Expected {
                x: Some("(en)t'u:d0ts(fi)_"),
                ipa: Some("(en)tˈuːdɒts(fi)"),
                wav: Some((46936, 0x9c12_8c30_ed91_fffc)),
                events: None,
            },
        ),
        (
            "mr",
            ". .",
            Expected {
                x: Some("(en)d'0t(mr)_"),
                ipa: Some("(en)dˈɒt(mr)"),
                wav: Some((34680, 0x0bb4_1cf0_fedb_9f08)),
                events: None,
            },
        ),
        (
            "ur",
            "a. .",
            Expected {
                x: Some("(en)'eI(ur)_\n(en)d'0t(ur)_"),
                ipa: Some("(en)ˈeɪ(ur)\n(en)dˈɒt(ur)"),
                wav: Some((56830, 0x6c1d_d532_6238_8ea6)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-g", "20", "--punct"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// A silent bracket behind a tag has no `sourceix`, but the clause end has one, so the `-g` pause
/// follows the bracket.
#[test]
fn a_word_gap_follows_a_silent_bracket_that_ends_the_clause_like_c() {
    let cases = [
        (
            "sv",
            "b<say-as>]",
            Expected {
                x: Some("b'e:_|_"),
                ipa: Some("bˈeː"),
                wav: Some((15378, 0x6eb2_0698_f35f_2c35)),
                events: None,
            },
        ),
        (
            "en",
            "<say-as interpret-as=\"characters\">b</say-as>]",
            Expected {
                x: Some("b'i:_!_|_"),
                ipa: Some("bˈiː"),
                wav: Some((32266, 0x5e80_c41b_d506_64e7)),
                events: None,
            },
        ),
        (
            "fr",
            "cat<say-as>)",
            Expected {
                x: Some("k'a_|_"),
                ipa: Some("kˈa"),
                wav: Some((29564, 0xfd39_bb0a_3fe7_bb75)),
                events: None,
            },
        ),
        (
            "en",
            "b<say-as>] )",
            Expected {
                x: Some("b'i:_|_:_:_"),
                ipa: Some("bˈiː"),
                wav: Some((35704, 0x05f0_05eb_40e4_fb6f)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-g", "12", "-m"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

#[test]
fn a_symbol_without_a_name_keeps_the_pause_of_its_clause_like_c() {
    let cases = [
        (
            "vi",
            "a ! §",
            Expected {
                x: Some("'a:7_|\nJ'@U3tS@3mt'a:7n_|"),
                ipa: Some("ˈaː7\nɟˈəʊɜtʃəɜmtˈaː7n"),
                wav: Some((68778, 0xc62f_97af_feb8_fdfc)),
                events: None,
            },
        ),
        (
            "ru",
            "! §",
            Expected {
                x: Some("vV#skl;its'At;ilnyjzn'Ak"),
                ipa: Some("vʌskɭʲitsˈɑtʲiɭnyjznˈɑk"),
                wav: Some((76758, 0x54c3_d6b9_b7b6_3b3e)),
                events: None,
            },
        ),
        (
            "hi",
            "a, ¶",
            Expected {
                x: Some("(en)'eI(hi)\n(en)k'0m@(hi)"),
                ipa: Some("(en)ˈeɪ(hi)\n(en)kˈɒmə(hi)"),
                wav: Some((39382, 0xd299_1a1e_62da_520c)),
                events: None,
            },
        ),
        (
            "sw",
            "a . ± ±",
            Expected {
                x: Some("'a\n(en)d'0t(sw)"),
                ipa: Some("ˈa\n(en)dˈɒt(sw)"),
                wav: Some((52056, 0xe884_8e8a_18eb_643c)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "--punct"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// A bracket's pause that opens the clause has no `sourceix`, so C puts the `-g` pause between it
/// and the first word or the end of the clause. No second gap joins one already there.
#[test]
fn a_word_gap_follows_the_pause_that_opens_a_clause_like_c() {
    let cases = [
        (
            "hi",
            "(s",
            Expected {
                x: Some("_:_:_(en)'Es(hi)_"),
                ipa: Some("(en)ˈɛs(hi)"),
                wav: Some((47860, 0xf7f6_f4e6_5d35_0e4a)),
                events: None,
            },
        ),
        (
            "hi",
            "( b",
            Expected {
                x: Some("_:_:_(en)b'i:(hi)_"),
                ipa: Some("(en)bˈiː(hi)"),
                wav: Some((47690, 0xeec3_4bfe_0b8b_82e4)),
                events: None,
            },
        ),
        (
            "en",
            "( cat",
            Expected {
                x: Some("_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((51100, 0x651f_8968_1d4a_31bb)),
                events: None,
            },
        ),
        (
            "en",
            "\"cat\"",
            Expected {
                x: Some("_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((51100, 0x651f_8968_1d4a_31bb)),
                events: None,
            },
        ),
        (
            "en",
            "a. ( cat",
            Expected {
                x: Some("'eI_\n_:_:_k'at_"),
                ipa: Some("ˈeɪ\nkˈat"),
                wav: Some((69168, 0x1f88_fda9_8948_455a)),
                events: None,
            },
        ),
        (
            "en",
            "( (",
            Expected {
                x: Some("_:_:_"),
                ipa: Some(""),
                wav: Some((27426, 0x88d1_aa2e_b7a1_e26d)),
                events: None,
            },
        ),
        (
            "en",
            "( ( cat",
            Expected {
                x: Some("_:_:_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((55948, 0xa9bb_cb36_84f4_de7b)),
                events: None,
            },
        ),
        (
            "en",
            "( %",
            Expected {
                x: Some("_:_:_p3s'Ent_"),
                ipa: Some("pəsˈɛnt"),
                wav: Some((58996, 0xadfe_041e_6661_afaf)),
                events: None,
            },
        ),
        (
            "en",
            "( [[a]]",
            Expected {
                x: Some("_:_:_'a_"),
                ipa: Some("ˈa"),
                wav: Some((45370, 0x64eb_a105_6cfd_448a)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_a]]",
            Expected {
                x: Some("_:_:__'a_"),
                ipa: Some("ˈa"),
                wav: Some((46162, 0x537e_642c_0286_36ea)),
                events: None,
            },
        ),
        (
            "en",
            "( [[-]] a",
            Expected {
                x: Some("_:_:-_'eI_"),
                ipa: Some("-ˈeɪ"),
                wav: Some((53224, 0x0c0f_1a58_dc91_1d55)),
                events: None,
            },
        ),
        (
            "en",
            "[[-]] (cat",
            Expected {
                x: Some("_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((51100, 0x651f_8968_1d4a_31bb)),
                events: None,
            },
        ),
        (
            "de",
            "„ der",
            Expected {
                x: Some("_:_:_d'Er_"),
                ipa: Some("dˈɛɾ"),
                wav: Some((45446, 0xcee9_76c4_5724_51b2)),
                events: None,
            },
        ),
        (
            "fr",
            "( the",
            Expected {
                x: Some("_:_:_(en)D'@(fr)_"),
                ipa: Some("(en)ðˈə(fr)"),
                wav: Some((46658, 0xd802_0eb5_b8e1_d992)),
                events: None,
            },
        ),
        (
            "en",
            "( [[-]]",
            Expected {
                x: None,
                ipa: None,
                wav: Some((33512, 0x5fe4_8153_c7f7_9345)),
                events: None,
            },
        ),
        (
            "en",
            "( [[- a]]",
            Expected {
                x: None,
                ipa: None,
                wav: Some((51370, 0x720f_70c8_dcc9_33e8)),
                events: None,
            },
        ),
        (
            "en",
            "(1) cat",
            Expected {
                x: None,
                ipa: None,
                wav: Some((76030, 0x3a4f_af29_8573_03a0)),
                events: None,
            },
        ),
        (
            "en",
            "cat ( [[-]] a",
            Expected {
                x: None,
                ipa: None,
                wav: Some((65372, 0xf633_e9af_181b_0076)),
                events: None,
            },
        ),
        (
            "en",
            "[[_:]] cat",
            Expected {
                x: None,
                ipa: None,
                wav: Some((48676, 0xf121_7953_07b2_e2db)),
                events: None,
            },
        ),
        (
            "en",
            "([[-]] a",
            Expected {
                x: None,
                ipa: None,
                wav: Some((32986, 0x4128_7dc4_562b_913d)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-g", "20"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// The alias text of `<sub>` past the text C still reads has no `sourceix`, so no `-g` pause goes
/// before it, not even behind a pause that opens the clause.
#[test]
fn no_word_gap_goes_before_alias_text_that_opens_a_clause_like_c() {
    let cases = [
        (
            "sv",
            "(<sub alias=\"a\">x</sub>",
            Expected {
                x: Some("_:_:'A:_"),
                ipa: Some("ˈɑː"),
                wav: Some((14886, 0xff8e_c66a_031c_44f6)),
                events: None,
            },
        ),
        (
            "en",
            "<emphasis><sub alias=\"a\">x</sub>",
            Expected {
                x: Some("_!'eI_"),
                ipa: Some("ˈeɪ"),
                wav: Some((28428, 0x8155_3c29_1c38_102e)),
                events: None,
            },
        ),
        (
            "en",
            "(<sub alias=\"one two\">x</sub>",
            Expected {
                x: Some("_:_:w'0nt'u:_"),
                ipa: Some("wˈɒntˈuː"),
                wav: Some((42056, 0xfac7_2bd5_70fa_60b4)),
                events: None,
            },
        ),
        (
            "en",
            "(<sub alias=\"one\">x</sub> cat",
            Expected {
                x: Some("_:_:_w'0n_ k'at_"),
                ipa: Some("wˈɒn kˈat"),
                wav: Some((50146, 0x7774_32c6_ad3f_4570)),
                events: None,
            },
        ),
        (
            "en",
            "<emphasis>cat",
            Expected {
                x: Some("_!_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((34124, 0x8f3f_918a_5526_514e)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-m", "-g", "5"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// C puts the `-g` pause before the end of a clause that holds only tags.
#[test]
fn a_clause_of_tags_alone_holds_a_word_gap_like_c() {
    let cases = [
        (
            "en",
            "<emphasis>",
            Expected {
                x: Some("_"),
                ipa: Some(""),
                wav: Some((15874, 0xd6f9_24bc_367f_07ed)),
                events: None,
            },
        ),
        (
            "en",
            "<mark name=\"m\"/>",
            Expected {
                x: Some("_"),
                ipa: Some(""),
                wav: Some((15566, 0x5251_7f49_5a72_41dd)),
                events: None,
            },
        ),
        (
            "en",
            "<prosody rate=\"fast\"></prosody>",
            Expected {
                x: Some("_"),
                ipa: Some(""),
                wav: Some((15566, 0x5251_7f49_5a72_41dd)),
                events: None,
            },
        ),
        (
            "en",
            "a <s><emphasis>",
            Expected {
                x: Some("'eI_\n_"),
                ipa: Some("ˈeɪ"),
                wav: Some((51814, 0x22f8_7b55_6fdd_f12d)),
                events: None,
            },
        ),
        (
            "en",
            "<emphasis><s>[[-]]",
            Expected {
                x: Some("_"),
                ipa: Some(""),
                wav: Some((39114, 0xd319_ae2c_9964_b68d)),
                events: None,
            },
        ),
        (
            "en",
            "a. <emphasis>",
            Expected {
                x: Some("'eI_"),
                ipa: Some("ˈeɪ"),
                wav: Some((26282, 0x490f_b84e_209c_937d)),
                events: None,
            },
        ),
        (
            "en",
            "<s>[[-]]",
            Expected {
                x: Some(""),
                ipa: Some(""),
                wav: Some((36514, 0x48b0_7e3c_40d9_d86d)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-m", "-g", "5"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// C's `MakePhonemeList` puts the `-g` pause before the switch of a `[[_^_xx]]` word, so a span
/// that holds nothing else takes one behind the pause that opens the clause. The rows with no text
/// compare the WAV only: the port prints a blank behind the switch that C leaves out.
#[test]
fn a_word_gap_goes_before_a_span_that_only_switches_language_like_c() {
    let cases = [
        (
            "en",
            "( [[_^_fr]]-cat",
            Expected {
                x: None,
                ipa: None,
                wav: Some((37120, 0xda78_7882_8479_c70d)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_de]]-cat dog",
            Expected {
                x: None,
                ipa: None,
                wav: Some((49446, 0x415e_f022_dfba_9bf1)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr _^_de]]-cat",
            Expected {
                x: None,
                ipa: None,
                wav: Some((35416, 0xd5df_743f_3863_55be)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr]]",
            Expected {
                x: Some("_:_:_(fr)_"),
                ipa: Some("(fr)"),
                wav: Some((23014, 0xede7_f714_f5b2_9abd)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr]].",
            Expected {
                x: Some("_:_:_(fr)_"),
                ipa: Some("(fr)"),
                wav: Some((23014, 0xede7_f714_f5b2_9abd)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr]] [[a]]",
            Expected {
                x: Some("_:_:_(fr)_ 'a_"),
                ipa: Some("(fr) ˈa"),
                wav: Some((34396, 0x2f28_57f6_7c8b_1a51)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr]]a",
            Expected {
                x: Some("_:_:_(fr)_ '@_"),
                ipa: Some("(fr) ˈə"),
                wav: Some((34226, 0x293f_0162_7856_6513)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr]] (cat",
            Expected {
                x: None,
                ipa: None,
                wav: Some((44260, 0x35ca_3c72_43c5_0a9d)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr]], cat",
            Expected {
                x: Some("_:_:_(fr)_\nk'at_"),
                ipa: Some("(fr)\nkˈat"),
                wav: Some((46290, 0x5da0_841d_6abe_c4d3)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_fr a]]",
            Expected {
                x: Some("_:_:_(fr)_ 'a_"),
                ipa: Some("(fr) ˈa"),
                wav: Some((34396, 0x2f28_57f6_7c8b_1a51)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_en]] cat",
            Expected {
                x: Some("_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((37076, 0x9308_f340_729b_13bb)),
                events: None,
            },
        ),
        (
            "en",
            "( [[_^_xx]]-cat",
            Expected {
                x: Some("_:_:k'at_"),
                ipa: Some("kˈat"),
                wav: Some((34784, 0xba3f_07dc_6ef6_5dab)),
                events: None,
            },
        ),
        (
            "en",
            "\"[[_^_fr]]-cat",
            Expected {
                x: Some("k'at_"),
                ipa: Some("kˈat"),
                wav: Some((29936, 0xb37a_1e67_503a_aeeb)),
                events: None,
            },
        ),
        (
            "en",
            "a ( [[_^_fr]]-cat",
            Expected {
                x: None,
                ipa: None,
                wav: Some((41658, 0xeeab_69aa_f7db_553e)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-g", "5"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

/// A single hyphen glued between an opening mark and a letter starts a joined word, which has no
/// `sourceix`, so C puts no `-g` pause before it.
#[test]
fn no_word_gap_goes_before_a_hyphen_joined_word_that_opens_a_clause_like_c() {
    let cases = [
        (
            "en",
            "(-cat",
            Expected {
                x: Some("_:_:k'at_"),
                ipa: Some("kˈat"),
                wav: Some((34784, 0xba3f_07dc_6ef6_5dab)),
                events: None,
            },
        ),
        (
            "en",
            "(]-cat",
            Expected {
                x: Some("_:_:k'at_"),
                ipa: Some("kˈat"),
                wav: Some((34784, 0xba3f_07dc_6ef6_5dab)),
                events: None,
            },
        ),
        (
            "en",
            "«-cat",
            Expected {
                x: Some("_:_:k'at_"),
                ipa: Some("kˈat"),
                wav: Some((34784, 0xba3f_07dc_6ef6_5dab)),
                events: None,
            },
        ),
        (
            "en",
            "(---cat",
            Expected {
                x: Some("_:_:k'at_"),
                ipa: Some("kˈat"),
                wav: Some((34784, 0xba3f_07dc_6ef6_5dab)),
                events: None,
            },
        ),
        (
            "en",
            "a, (-cat",
            Expected {
                x: Some("'eI_\n_:_:k'at_"),
                ipa: Some("ˈeɪ\nkˈat"),
                wav: Some((53860, 0xdb9d_0a01_e4f0_3e27)),
                events: None,
            },
        ),
        (
            "en",
            "(-éa",
            Expected {
                x: Some("_:_:I;'a_"),
                ipa: Some("ɪˈa"),
                wav: Some((31698, 0x4368_f5a6_8127_0d54)),
                events: None,
            },
        ),
        (
            "hi",
            "(-s",
            Expected {
                x: Some("_:_:(en)'Es(hi)_"),
                ipa: Some("(en)ˈɛs(hi)"),
                wav: Some((31544, 0xb087_a480_ef54_620a)),
                events: None,
            },
        ),
        (
            "ru",
            "[[a ]][[_:]]-a",
            Expected {
                x: Some("'a#_ __\n_:_:(en)'eI(ru)_"),
                ipa: None,
                wav: Some((50882, 0xd886_2f7f_4ed2_a2f9)),
                events: None,
            },
        ),
        (
            "en",
            "(--cat",
            Expected {
                x: Some("_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((37076, 0x9308_f340_729b_13bb)),
                events: None,
            },
        ),
        (
            "en",
            "( -cat",
            Expected {
                x: Some("_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((37076, 0x9308_f340_729b_13bb)),
                events: None,
            },
        ),
        (
            "en",
            "(- cat",
            Expected {
                x: Some("_:_:_k'at_"),
                ipa: Some("kˈat"),
                wav: Some((37076, 0x9308_f340_729b_13bb)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "-m", "-g", "5"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{field} {voice} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

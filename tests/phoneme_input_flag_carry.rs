// C `TranslateClause` drops a `]]` that follows a blank as a second space, so the word after it
// keeps `FLAG_PHONEMES` unless it holds a lower-case letter. Expected values are C f0fb11a8
// output; events are not checked because the event transcript reads the brackets as text.

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use mask_rows::{assert_rows, Row, IPA, WAV, X};

const CHECKED: u8 = X | IPA | WAV;
// The phoneme `1` renders a different length from C even in plain `[[ a 1]]`, so WAV is not
// checked for digit rows.
const DIGITS: u8 = X | IPA;

const ROWS: &[Row] = &[
    (
        "de",
        "[[ _^_en a ]] 1",
        "(en) 'a 1",
        "(en) ˈa 1",
        19488,
        0x4db7_ee4a_5183_983d,
        0,
        DIGITS,
    ),
    (
        "fr",
        "[[ _^_en a ]] I",
        "(en) 'a i",
        "(en) ˈa i",
        22714,
        0xea47_7f31_ebc0_4668,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] IV",
        "a 'iv",
        "a ˈiv",
        27766,
        0xa1b9_ec65_c896_ad7c,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] 12x",
        "a 1 'Eks",
        "a 1 ˈɛks",
        31112,
        0x0b7c_ef51_d089_cca2,
        0,
        DIGITS,
    ),
    (
        "en",
        "[[ a ]] 1.5",
        "'a 1",
        "ˈa 1",
        19184,
        0x842a_0db7_028c_35eb,
        0,
        DIGITS,
    ),
    (
        "en",
        "[[ a ]] ABs",
        "a 'ab",
        "a ˈab",
        27314,
        0x356e_89da_f6e1_7c76,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] I'M",
        "a 'im",
        "a ˈim",
        28210,
        0x3921_1b78_4fea_79bb,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] I-X",
        "a i;'Eks",
        "a iˈɛks",
        33194,
        0x2003_749a_e7d9_7ffb,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] AB's",
        "a 'ab",
        "a ˈab",
        27314,
        0x356e_89da_f6e1_7c76,
        0,
        CHECKED,
    ),
    (
        "de",
        "[[ a ]] AB's",
        "a _!'Aps",
        "a ˈɑps",
        35684,
        0x9e82_30f4_15e1_4ab3,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] ABcd",
        "a a b,i:s,i:d'i:",
        "a a bˌiːsˌiːdˈiː",
        45292,
        0x4336_ee36_9af1_6000,
        0,
        CHECKED,
    ),
    (
        "nl",
        "[[ a ]] 1.5",
        "a 1 v'EIf",
        "a 1 vˈɛɪf",
        33610,
        0xde16_fb0e_6b52_799f,
        0,
        DIGITS,
    ),
    (
        "en",
        "x [[ ]] I",
        "'Eks i",
        "ˈɛks i",
        30392,
        0x4e50_8edd_3b51_64a8,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[]] I",
        "'i",
        "ˈi",
        21462,
        0xf679_04a6_8ee7_ba19,
        0,
        CHECKED,
    ),
    (
        "tr",
        "[[ a ]] I x",
        "a 'iks",
        "a ˈiks",
        32064,
        0xbd9d_a021_5994_5124,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a]] I",
        "a 'aI",
        "a ˈaɪ",
        28412,
        0x01a1_9a11_189b_ef52,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] Ab",
        "a 'ab",
        "a ˈab",
        27954,
        0x9436_af72_78cc_c103,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]]I",
        "a 'i",
        "a ˈi",
        24138,
        0xdd1d_2735_bbd4_3b73,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]]. I",
        "'a\n'aI",
        "ˈa\nˈaɪ",
        46604,
        0x5324_96e3_b023_0226,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] I I",
        "a i; 'aI",
        "a i ˈaɪ",
        30302,
        0x561e_3e41_d150_7fcd,
        0,
        CHECKED,
    ),
    (
        "en",
        "[[ a ]] 1.2.3",
        "'a 1",
        "ˈa 1",
        19184,
        0x842a_0db7_028c_35eb,
        0,
        DIGITS,
    ),
];

#[rustfmt::skip]
const SYMBOL_ROWS: &[Row] = &[
    ("en", "[[ a ]] %5", "a f'aIv", "a fˈaɪv", 35666, 0x3133_28e5_c212_284f, 0, CHECKED),
    ("en", "[[ a ]] $5", "a f'aIv", "a fˈaɪv", 35666, 0x3133_28e5_c212_284f, 0, CHECKED),
    ("en", "[[ a ]] %", "'a", "ˈa", 21914, 0xefe8_ef29_d459_6503, 0, CHECKED),
    ("en", "[[ a ]] @", "a '@", "a ˈə", 23692, 0x42ae_3cac_5e66_e14c, 0, CHECKED),
    ("en", "[[ a ]] .5", "'a", "ˈa", 21914, 0xefe8_ef29_d459_6503, 0, CHECKED),
    ("en", "[[ a ]] \"5", "a f'aIv", "a fˈaɪv", 35666, 0x3133_28e5_c212_284f, 0, CHECKED),
    // With no carry, the phoneme input `[[ a =@]]` already differs from C in length.
    ("en", "[[ a ]] =@", "a '@", "a ˈə", 24160, 0x37be_2ccf_f252_ec1a, 0, DIGITS),
    ("en", "[[ h ]]. world", "h w'3:ld", "h wˈɜːld", 34920, 0x2346_8e63_c57c_f1ed, 0, CHECKED),
    ("en", "[[ _^_de h ]]. world", "(de) h w'oUlt", "(de) h wˈoʊlt", 37218, 0x29e2_d501_ab9b_72fc, 0, CHECKED),
    ("en", "[[ a ]] %,@", "a '@", "a ˈə", 24160, 0x37be_2ccf_f252_ec1a, 0, CHECKED),
    // The text `_@` renders a different length from C without any carry.
    ("en", "[[ a ]] %_@", "a _'at_", "a ˈat", 30116, 0x349e_7850_0ab8_cb5f, 0, DIGITS),
    ("en", "[[ a ]] % %", "a p3s'Ent", "a pəsˈɛnt", 38284, 0x597f_be62_2c93_43a1, 0, CHECKED),
    ("en", "[[ a ]] %a", "a p3s'Ent 'eI", "a pəsˈɛnt ˈeɪ", 45864, 0x763f_0ebc_8a48_5b58, 0, CHECKED),
    // Differs from C (#262): C keeps the apostrophe's pause before a number that reads nothing.
    ("en", "[[ a ]] '5", "'a_:_:", "ˈa", 26762, 0xc66e_1c41_d7ec_0b2a, 0, IPA),
    ("en", "[[ a ]] _I", "a 'i", "a ˈi", 24138, 0xdd1d_2735_bbd4_3b73, 0, CHECKED),
    ("en", "[[ a ]] - I", "a_:_: 'i", "a ˈi", 30860, 0x0769_29b7_b1d1_d178, 0, CHECKED),
    ("en", "[[ a ]] --I", "a_:_: 'i", "a ˈi", 30860, 0x0769_29b7_b1d1_d178, 0, CHECKED),
    ("en", "[[ a ]] -5", "a f'aIv", "a fˈaɪv", 35666, 0x3133_28e5_c212_284f, 0, CHECKED),
    ("en", "[[ a ]] \" I", "a 'aI", "a ˈaɪ", 28412, 0x01a1_9a11_189b_ef52, 0, CHECKED),
    ("de", "[[ a ]] %5", "a f'ynf", "a fˈʏnf", 31892, 0xc5cf_cb47_404b_0cbd, 0, CHECKED),
];

// C `TranslateClause` counts a phoneme word that gives no sound in `word_count`, so the last
// clause keeps its end pause. An empty `[[]]` holds no word.
#[rustfmt::skip]
const SILENT_WORD_ROWS: &[Row] = &[
    ("ar", "[[]]%", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, CHECKED),
    ("en", "[[]](", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, CHECKED),
    ("en", "[[]]5", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, CHECKED),
    ("en", "[[%]]", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, CHECKED),
    ("en", "b. [[]]%", "b'i:", "bˈiː", 23370, 0xa2d2_37ef_6bd4_3550, 0, CHECKED),
    ("ja", "x [[%]] y", "_:(en)'Eks _:w'aI(ja)", "(en)ˈɛks wˈaɪ(ja)", 46408, 0xaaac_5de6_f470_0fd3, 0, CHECKED),
    ("ja", "x [[%]]", "_:(en)'Eks(ja)", "(en)ˈɛks(ja)", 30274, 0x53b1_ac43_63c3_4861, 0, CHECKED),
    ("en", "[[%]]. b", "b'i:", "bˈiː", 24992, 0x7fd7_109e_357f_a8dd, 0, CHECKED),
    ("en", "b, [[%]], b", "b'i:\nb'i:", "bˈiː\nbˈiː", 43518, 0xe060_f94b_03de_ae35, 0, CHECKED),
    ("en", "b, [[%]] [[%]]", "b'i:", "bˈiː", 31748, 0xcf8e_4be7_e832_2968, 0, CHECKED),
    ("en", "[[]]", "", "", 308, 0xc10f_a6af_0a66_b7b5, 0, CHECKED),
    ("en", "[[ ]]", "", "", 308, 0xc10f_a6af_0a66_b7b5, 0, CHECKED),
];

#[test]
fn a_phoneme_word_without_phonemes_keeps_the_end_pause_like_c() {
    assert_rows(SILENT_WORD_ROWS, |row| row.7);
}

#[test]
fn the_word_after_a_blank_before_close_brackets_keeps_phonemes_like_c() {
    assert_rows(ROWS, |row| row.7);
}

#[test]
fn a_symbol_word_after_a_blank_before_close_brackets_keeps_phonemes_like_c() {
    assert_rows(SYMBOL_ROWS, |row| row.7);
}

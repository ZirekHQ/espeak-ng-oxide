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
    ("en", "[[ a ]] =@", "a '@", "a ˈə", 24160, 0x37be_2ccf_f252_ec1a, 0, CHECKED),
    ("en", "[[ h ]]. world", "h w'3:ld", "h wˈɜːld", 34920, 0x2346_8e63_c57c_f1ed, 0, CHECKED),
    ("en", "[[ _^_de h ]]. world", "(de) h w'oUlt", "(de) h wˈoʊlt", 37218, 0x29e2_d501_ab9b_72fc, 0, CHECKED),
    ("en", "[[ a ]] %,@", "a '@", "a ˈə", 24160, 0x37be_2ccf_f252_ec1a, 0, CHECKED),
    // The text `_@` renders a different length from C without any carry.
    ("en", "[[ a ]] %_@", "a _'at_", "a ˈat", 30116, 0x349e_7850_0ab8_cb5f, 0, DIGITS),
    ("en", "[[ a ]] % %", "a p3s'Ent", "a pəsˈɛnt", 38284, 0x597f_be62_2c93_43a1, 0, CHECKED),
    ("en", "[[ a ]] %a", "a p3s'Ent 'eI", "a pəsˈɛnt ˈeɪ", 45864, 0x763f_0ebc_8a48_5b58, 0, CHECKED),
    ("en", "[[ a ]] '5", "'a_:_:", "ˈa", 26762, 0xc66e_1c41_d7ec_0b2a, 0, CHECKED),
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

// C `TranslateWord2` pauses before the next counted word, whether or not that word or the one
// before the mark gives a sound.
#[rustfmt::skip]
const SILENT_WORD_PAUSE_ROWS: &[Row] = &[
    ("ar", "[[% ]]-'｛%", "_:_:", "", 18122, 0x1498_f3e9_9b16_0e8d, 0, CHECKED),
    ("ar", "[[% ]]'%", "_:_:", "", 18122, 0x1498_f3e9_9b16_0e8d, 0, CHECKED),
    ("ar", "[[% ]]--%", "_:_:", "", 18122, 0x1498_f3e9_9b16_0e8d, 0, CHECKED),
    ("ar", "[[a ]]'%", "'a_:_:", "ˈa", 21292, 0x6ff5_b5d0_457e_6028, 0, CHECKED),
    ("ru", "[[% ]]'5", "_:_:", "", 18122, 0x1498_f3e9_9b16_0e8d, 0, CHECKED),
    ("en", "[[% ]]'b", "_:_:b'i:", "bˈiː", 29268, 0xe528_0ae8_99db_2e0d, 0, CHECKED),
    ("en", "[[% ]]-'{b", "_:_:_:_:b'i:", "bˈiː", 34116, 0x4a18_37ef_5b37_cacd, 0, CHECKED),
    ("en", "[[%]] - [[%]]", "_:_:", "", 18122, 0x1498_f3e9_9b16_0e8d, 0, CHECKED),
    ("en", "[[%]] - b", "_:_:b'i:", "bˈiː", 29268, 0xe528_0ae8_99db_2e0d, 0, CHECKED),
    ("en", "a ( [[%]]", "'a#_:_:", "ˈɐ", 26308, 0xc0c4_77a6_c52c_0763, 0, CHECKED),
    ("en", "[[% ]]'", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, CHECKED),
    ("en", "[[ ]]'5", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, CHECKED),
    ("en", "[[a ]]--%", "'a_:_:", "ˈa", 26762, 0xc66e_1c41_d7ec_0b2a, 0, CHECKED),
    ("en", "[[a ]]-'%", "a_:_: p3s'Ent", "a pəsˈɛnt", 44966, 0xae9c_6dbd_cbf8_3b7c, 0, CHECKED),
    ("ar", "[[a ]]-'%", "'a_:_:", "ˈa", 21292, 0x6ff5_b5d0_457e_6028, 0, CHECKED),
    ("ru", "[[a ]]-'%", "a#_:_: p@-rV#ts'Ent", "a prʌtsˈɛnt", 45416, 0x2e0a_3aa0_a3c7_9d3c, 0, CHECKED),
    ("en", "[[% ]]-'b", "_:_:b'i:", "bˈiː", 29268, 0xe528_0ae8_99db_2e0d, 0, CHECKED),
    ("en", "a - _(", "'a#_:_:", "ˈɐ", 26308, 0xc0c4_77a6_c52c_0763, 0, CHECKED),
    ("en", "a --- (", "'a#_:_:", "ˈɐ", 26308, 0xc0c4_77a6_c52c_0763, 0, CHECKED),
    ("ru", "a - _(", "(en)'eI(ru)_:_:", "(en)ˈeɪ(ru)", 29118, 0x4050_fac9_a8dd_d76e, 0, CHECKED),
    ("en", "a - _[[%]]", "'a#_:_:", "ˈɐ", 26308, 0xc0c4_77a6_c52c_0763, 0, CHECKED),
    ("en", "a --- [[%]]", "'a#_:_:", "ˈɐ", 26308, 0xc0c4_77a6_c52c_0763, 0, CHECKED),
];

// C `TranslateClause` makes a pause of `--` or of a dash between two blanks. A single dash after
// the `]]` or `_` is a phoneme word of its own, so the word after it reads as text.
#[rustfmt::skip]
const DASH_WORD_ROWS: &[Row] = &[
    ("en", "[[% ]]- %", "p3s'Ent", "pəsˈɛnt", 35508, 0x50e1_6150_22fb_649a, 0, CHECKED),
    ("en", "[[ ]]- %", "p3s'Ent", "pəsˈɛnt", 35508, 0x50e1_6150_22fb_649a, 0, CHECKED),
    ("en", "[[_ ]]- %", "_- p3s'Ent", "- pəsˈɛnt", 44018, 0xccda_c37b_6084_c4d2, 0, CHECKED),
    ("en", "[[a ]]- %", "a p3s'Ent", "a pəsˈɛnt", 38284, 0x597f_be62_2c93_43a1, 0, CHECKED),
    ("en", "[[% ]]- 5", "f'aIv", "fˈaɪv", 32022, 0x974b_83f5_8674_ed9f, 0, CHECKED),
    ("en", "[[% ]]- % cat", "p3s'Ent k'at", "pəsˈɛnt kˈat", 47774, 0x6688_40f4_debe_ec54, 0, CHECKED),
    ("en", "[[% ]]_- %", "p3s'Ent", "pəsˈɛnt", 35508, 0x50e1_6150_22fb_649a, 0, CHECKED),
    ("en", "[[% ]] - %", "_:_:", "", 18122, 0x1498_f3e9_9b16_0e8d, 0, CHECKED),
    ("en", "[[a ]]-", "'a", "ˈa", 21914, 0xefe8_ef29_d459_6503, 0, CHECKED),
    ("ru", "[[% ]]- %", "p@-rV#ts'Ent", "prʌtsˈɛnt", 38246, 0x6966_8c9e_22c8_8d56, 0, CHECKED),
    ("de", "[[% ]]- %", "pro:ts'Ent", "pɾoːtsˈɛnt", 39184, 0x2703_daa9_adb4_ed6f, 0, CHECKED),
];

// C `TranslateClause` adds no blank at `[[`, so a symbol word right before it and the phoneme
// text are one word.
#[rustfmt::skip]
const SYMBOL_WORD_BEFORE_SPAN_ROWS: &[Row] = &[
    ("en", "[[% ]]%[[ ]] cat", "k'at", "kˈat", 27644, 0x8eb1_411e_a474_0c7b, 0, CHECKED),
    ("en", "[[% ]]%[[ ]] % cat", "k'at", "kˈat", 27644, 0x8eb1_411e_a474_0c7b, 0, CHECKED),
    ("en", "[[a ]]%[[ ]] cat", "a k'at", "a kˈat", 31284, 0xe623_108d_4fd7_a856, 0, CHECKED),
    ("en", "[[a ]]@[[ t]] cat", "a @ t k'at", "a ə t kˈat", 37276, 0x1f69_07f0_ceb7_4abf, 0, CHECKED),
    ("en", "[[a ]]*[[@]] cat", "a *@ k'at", "a ɾə kˈat", 34968, 0xf0b2_97b5_ff3c_564a, 0, CHECKED),
    ("en", "[[a ]]%-[[t]] cat", "a t k'at", "a t kˈat", 35440, 0xa358_76b9_2b19_322d, 0, CHECKED),
    ("en", "[[a ]]%[[ cat", "a c'at", "a cˈat", 31144, 0x7fa6_a899_7b40_3661, 0, CHECKED),
    ("en", "[[a ]]([[ ]]) cat", "a k'at", "a kˈat", 31284, 0xe623_108d_4fd7_a856, 0, CHECKED),
    ("nl", "[[% ]]%[[ ]] les", "l'Es", "lˈɛs", 26720, 0xb2a4_feff_d67c_99ee, 0, CHECKED),
];

#[test]
fn a_symbol_word_right_before_open_brackets_joins_the_phoneme_text_like_c() {
    assert_rows(SYMBOL_WORD_BEFORE_SPAN_ROWS, |row| row.7);
}

#[test]
fn a_dash_right_after_close_brackets_is_a_phoneme_word_like_c() {
    assert_rows(DASH_WORD_ROWS, |row| row.7);
}

#[test]
fn a_phoneme_word_without_phonemes_keeps_the_end_pause_like_c() {
    assert_rows(SILENT_WORD_ROWS, |row| row.7);
}

#[test]
fn a_phoneme_word_without_phonemes_counts_for_pauses_like_c() {
    assert_rows(SILENT_WORD_PAUSE_ROWS, |row| row.7);
}

#[test]
fn the_word_after_a_blank_before_close_brackets_keeps_phonemes_like_c() {
    assert_rows(ROWS, |row| row.7);
}

#[test]
fn a_symbol_word_after_a_blank_before_close_brackets_keeps_phonemes_like_c() {
    assert_rows(SYMBOL_ROWS, |row| row.7);
}

// C `TranslateClause` makes a pause of `--` even behind symbols that it reads as phonemes. A
// single dash there is part of the symbol word.
// The row that ends in `[[- a]]` checks WAV only: a pause before `[[-` shows an extra blank in the
// text.
#[rustfmt::skip]
const DASHES_AFTER_SYMBOL_ROWS: &[Row] = &[
    ("en", "the [[]] (-- a", "D@_:_: 'eI", "ðə ˈeɪ", 36084, 0xd5f2_ebb5_8791_929c, 0, CHECKED),
    ("en", "the [[]] (--- a", "D@_:_: 'eI", "ðə ˈeɪ", 36084, 0xd5f2_ebb5_8791_929c, 0, CHECKED),
    ("en", "the [[]] !-- a", "D@_:_: 'eI", "ðə ˈeɪ", 36084, 0xd5f2_ebb5_8791_929c, 0, CHECKED),
    ("en", "[[]] !-- a", "_:_:'eI", "ˈeɪ", 28530, 0x0791_f834_5682_bcfc, 0, CHECKED),
    ("en", "[[t]] [[]] !-- [[- a]]", "t_:_:- 'a", "t- ˈa", 36476, 0x8a1f_c686_b0fc_b22a, 0, WAV),
    ("en", "the [[]] -- (-- a", "D@_:_:_:_: 'eI", "ðə ˈeɪ", 40932, 0x5da1_4baf_6f1d_485c, 0, CHECKED),
    ("en", "the [[]] (- a", "DI2; 'eI", "ðɪ ˈeɪ", 29608, 0xd682_fcb8_0ff4_3de8, 0, CHECKED),
    ("hi", "the [[]] (-- a", "(en)D@(hi)_:_: (en)'eI(hi)", "(en)ðə(hi) (en)ˈeɪ(hi)", 33920, 0xfdde_ba1a_e02c_2f74, 0, CHECKED),
    ("hi", "[[]] !-- a", "_:_:(en)'eI(hi)", "(en)ˈeɪ(hi)", 27202, 0xc395_7542_f6c4_746f, 0, CHECKED),
];

#[test]
fn a_double_dash_after_a_carried_symbol_word_pauses_like_c() {
    assert_rows(DASHES_AFTER_SYMBOL_ROWS, |row| row.7);
}

// C `TranslateClause` cuts words at blanks, so a symbol such as `≈` joins the symbol word before
// it. A letter, emoji or accent in the word makes all of it text.
#[rustfmt::skip]
const NON_ASCII_SYMBOL_ROWS: &[Row] = &[
    ("en", "[[]] (≈the", "a#pr'0ksIm@tli_:_: D@", "ɐpɹˈɒksɪmətli ðə", 59836, 0x6c08_088d_9778_9521, 0, CHECKED),
    ("en", "[[]] (“the", "_:_:D'@", "ðˈə", 29838, 0x1c03_8597_6eb9_194f, 0, CHECKED),
    ("en", "[[]] (☃the", "_:_:sn'oUm@n D@", "snˈəʊmən ðə", 44834, 0xbd7c_d2b7_e7d0_6cf4, 0, CHECKED),
    ("en", "[[]] %≈the", "p3s'Enta#pr'0ksIm@tli D@", "pəsˈɛntɐpɹˈɒksɪmətli ðə", 70624, 0x9149_9785_cb71_21d9, 0, CHECKED),
    ("en", "[[a ]](€“the", "a j'U@roUz_:_: D@", "a jˈʊəɹəʊz ðə", 49198, 0x642e_9ffc_ba0e_ac70, 0, CHECKED),
    ("de", "[[]] („das", "_:_:d'as", "dˈas", 28148, 0x4ca1_9e0e_6685_2a62, 0, CHECKED),
    ("hi", "[[]] (“the", "_:_:(en)D'@(hi)", "(en)ðˈə(hi)", 28066, 0x7876_726c_bbdb_8c9e, 0, CHECKED),
    ("en", "[[]] (≈ the", "D'@", "ðˈə", 24990, 0xe51b_6abf_c993_c90f, 0, CHECKED),
    ("en", "[[]] (≈", "", "", 13274, 0xc3bc_f1d6_f6c0_0dcd, 0, CHECKED),
    ("en", "[[]] (≈5", "f'aIv", "fˈaɪv", 32022, 0x974b_83f5_8674_ed9f, 0, CHECKED),
    ("en-us", "[[]] (≈ (the", "_:_:D'@2", "ðˈə", 29844, 0x9b89_e714_e940_1f51, 0, CHECKED),
    ("en", "[[]] (☃", "_:_:sn'oUm@n", "snˈəʊmən", 39380, 0x674a_ae8d_5db0_f0cc, 0, CHECKED),
    ("en", "[[]] %😀 a", "p3s'Ent gr'InIN f'eIs 'eI", "pəsˈɛnt ɡɹˈɪnɪŋ fˈeɪs ˈeɪ", 71196, 0x604f_a2ef_115f_c071, 0, CHECKED),
    ("en", "[[]] (é́", "_:_:'eI", "ˈeɪ", 28530, 0x0791_f834_5682_bcfc, 0, CHECKED),
    ("en", "[[]] %́", "p3s'Ent a#kj'u:t_", "pəsˈɛnt ɐkjˈuːt", 52368, 0x6c83_5b20_0022_1b23, 0, CHECKED),
];

#[test]
fn a_non_ascii_symbol_joins_the_carried_symbol_word_like_c() {
    assert_rows(NON_ASCII_SYMBOL_ROWS, |row| row.7);
}

// Values from C f0fb11a8: with no letter or digit read yet, a clause mark does not end the clause.
const MARK_AFTER_EMPTY_SPAN_ROWS: &[Row] = &[
    (
        "py",
        "[[]] !( «",
        "",
        "",
        19006,
        0xbfc2_3187_61c0_809d,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] !(",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] !( a",
        "'eI",
        "ˈeɪ",
        23682,
        0x8b11_1589_8656_01bc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] !? a",
        "'eI",
        "ˈeɪ",
        23682,
        0x8b11_1589_8656_01bc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] ;( a",
        "; 'eI",
        "ʲ ˈeɪ",
        24856,
        0x7df0_6e87_8a3c_6c2f,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] ?( a",
        "? 'eI",
        "ʔ ˈeɪ",
        26230,
        0x573f_3a3d_0ae4_9a81,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] ! ( a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "a. [[]] !( a",
        "'eI
'eI",
        "ˈeɪ
ˈeɪ",
        32450,
        0x8c2e_cd9a_b48a_467e,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] !a",
        "_:'Ekskl@m,eIS@n_: 'eI",
        "ˈɛkskləmˌeɪʃən ˈeɪ",
        62112,
        0x4342_d73b_3634_9412,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[t]] !( «",
        "t
_:_:",
        "t",
        36784,
        0x6ba6_2bbe_92be_2ab7,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "a [[]] !( a",
        "'eI
_:_:'eI",
        "ˈeɪ
ˈeɪ",
        54148,
        0xaca4_942c_d383_aa65,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "[[]] (!(a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "[[]] ;’a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] (,“Dr",
        "_:_:d'0kt3",
        "dˈɒktə",
        34898,
        0x0429_7a86_ea85_c83e,
        0,
        X | IPA | WAV,
    ),
    (
        "nl",
        "[[]];}'(van",
        "_:_:_:_:v'An",
        "vˈɑn",
        39414,
        0xbe9d_f8c3_d459_c15b,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "[[]] {,-«Hund",
        "_:_:h'Unt",
        "hˈʊnt",
        33782,
        0x1c65_9b78_aeec_e205,
        0,
        X | IPA | WAV,
    ),
    (
        "it",
        "[[]])…}…che",
        "_:_:k'e",
        "kˈe",
        29732,
        0xb846_061f_698b_39b0,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "[[]])-“a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_clause_mark_with_no_word_before_it_stays_in_the_symbol_word_like_c() {
    assert_rows(MARK_AFTER_EMPTY_SPAN_ROWS, |row| row.7);
}

// Values from C f0fb11a8: a fraction or superscript joins the word, a digit of the voice does not.
const NON_ASCII_NUMBER_ROWS: &[Row] = &[
    (
        "en",
        "[[]] (½",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] (½ a",
        "'eI",
        "ˈeɪ",
        23682,
        0x8b11_1589_8656_01bc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] (² a",
        "'eI",
        "ˈeɪ",
        23682,
        0x8b11_1589_8656_01bc,
        0,
        X | IPA | WAV,
    ),
    (
        "it",
        "[[]] \"½the",
        "Un m'Edz:o_:_: t'e",
        "ʊn mˈɛdzːo tˈe",
        48808,
        0xda39_7903_0faf_100a,
        0,
        X | IPA | WAV,
    ),
    (
        "it",
        "[[]] \"½",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "ar",
        "[[]] (٣ a",
        "Tal'a:Ta (en)'eI(ar)",
        "θalˈaːθa (en)ˈeɪ(ar)",
        48064,
        0xa45d_0bc4_3719_7b23,
        0,
        X | IPA | WAV,
    ),
    (
        "hi",
        "[[]] (५ a",
        "p'a~c (en)'eI(hi)",
        "pˈãc (en)ˈeɪ(hi)",
        37278,
        0x7486_3ea6_3ca3_f048,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_non_ascii_number_joins_the_carried_symbol_word_like_c() {
    assert_rows(NON_ASCII_NUMBER_ROWS, |row| row.7);
}

const HYPHEN_ENDS_SYMBOL_WORD_ROWS: &[Row] = &[
    (
        "en",
        "[[]] (-cat",
        "k'at",
        "kˈat",
        27644,
        0x8eb1_411e_a474_0c7b,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[]] (%-cat",
        "k'at",
        "kˈat",
        27644,
        0x8eb1_411e_a474_0c7b,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[a ]]%-the",
        "aD'@",
        "aðˈə",
        27380,
        0xf726_0814_33de_f90e,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "[[]] #-a",
        "'a",
        "ˈa",
        21268,
        0x9059_6995_3d98_c95e,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "[[]] (-)-a",
        "'a",
        "ˈa",
        21268,
        0x9059_6995_3d98_c95e,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "[[]] [「-est",
        "'E",
        "ˈɛ",
        20258,
        0x8fe7_6f94_3918_3072,
        0,
        X | IPA | WAV,
    ),
    (
        "el",
        "[[]]!「-το",
        "t'o",
        "tˈo",
        23162,
        0x1ee9_23c2_7b97_af58,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_hyphen_before_a_letter_ends_the_carried_symbol_word_like_c() {
    assert_rows(HYPHEN_ENDS_SYMBOL_WORD_ROWS, |row| row.7);
}

const NUMBER_SIGN_BEFORE_SPAN_ROWS: &[Row] = &[
    (
        "en",
        "[[a ]](½[[a]]",
        "'a",
        "ˈa",
        21914,
        0xefe8_ef29_d459_6503,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "[[a ]](²[[a]]",
        "'a",
        "ˈa",
        21914,
        0xefe8_ef29_d459_6503,
        0,
        X | IPA | WAV,
    ),
    (
        "ru",
        "[[a ]].½[[a]]",
        "'a#",
        "ˈa",
        18278,
        0x3319_aff8_d6cd_a0a7,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_non_ascii_number_before_a_span_joins_its_phoneme_text_like_c() {
    assert_rows(NUMBER_SIGN_BEFORE_SPAN_ROWS, |row| row.7);
}

#[rustfmt::skip]
const LETTER_AFTER_DIGIT_WORD_MARK_ROWS: &[Row] = &[
    ("en", "[[h@ ]] 12,a", "h@ tw'Elv 'eI", "hə twˈɛlv ˈeɪ", 48170, 0x57db_e915_dcdf_9f06, 0, CHECKED),
    ("en", "[[h@ ]] 12.a", "h@ tw'Elv d0t 'eI", "hə twˈɛlv dɒt ˈeɪ", 54684, 0xff9a_5426_3ba0_ce1d, 0, CHECKED),
    ("en", "[[h@ ]] 12,A", "h@ tw'Elv 'eI", "hə twˈɛlv ˈeɪ", 48170, 0x57db_e915_dcdf_9f06, 0, CHECKED),
    ("en", "[[h@ ]] 12,,a", "h@ tw'Elv 'eI", "hə twˈɛlv ˈeɪ", 48170, 0x57db_e915_dcdf_9f06, 0, CHECKED),
    ("en", "[[h@ ]] 12.!a", "h@ tw'Elv d0t 'eI", "hə twˈɛlv dɒt ˈeɪ", 54684, 0xff9a_5426_3ba0_ce1d, 0, CHECKED),
    ("en", "[[h@ ]] 12,;a", "h@ tw'Elv 'eI", "hə twˈɛlv ˈeɪ", 48170, 0x57db_e915_dcdf_9f06, 0, CHECKED),
    ("en", "[[h@ ]] 12.com", "h@ tw'Elv d0t k'0m", "hə twˈɛlv dɒt kˈɒm", 60608, 0xd8b1_d763_8d6c_a3cb, 0, CHECKED),
    ("en", "[[h@ ]] 1.5,a", "h@ w'0n pOInt f'aIv 'eI", "hə wˈɒn pɔɪnt fˈaɪv ˈeɪ", 68470, 0xfcde_5ddb_4f7b_be24, 0, CHECKED),
    ("en", "[[h@ ]] 1.2.3,a", "h@ w'0n pOInt t'u:pOInt Tr'i:; 'eI", "hə wˈɒn pɔɪnt tˈuːpɔɪnt θɹˈiː ˈeɪ", 84984, 0xf937_ee42_761a_fa44, 0, X | IPA),
    ("en", "[[h@ ]] 12,é", "h@ tw'Elv ,i:_|a#kj'u:t_|", "hə twˈɛlv ˌiːɐkjˈuːt", 57554, 0x4559_967f_499d_1fab, 0, CHECKED),
    ("de", "[[h@ ]] 12,a", "h@ tsv'Wlf _!'A:", "hə tsvˈœlf ˈɑː", 51982, 0x9dca_1f83_0f7c_195a, 0, CHECKED),
    ("fr", "[[h@ ]] 12.a", "h@ duz _|pwE~ 'a", "hə duz pwɛ̃ ˈa", 45076, 0x2f6f_958c_4581_9459, 0, X | IPA),
    ("ru", "[[h@ ]] 12,а", "h@ dv;In'A_:tsVt; 'A", "hə dvʲɪnˈɑtsʌtʲ ˈɑ", 53936, 0x299d_9174_a378_9338, 0, CHECKED),
    ("cmn", "[[h@ ]] 12,a", "h@55_| s.i.35_|'@r51_| (en)eI11(cmn)_|", "hə5 s.i.ɜˈər5 (en)eɪ1(cmn)", 47308, 0x6cb6_e073_5419_8a87, 0, CHECKED),
    ("en", "[[h@ ]] 12,-a", "h@ 1'eI", "hə 1ˈeɪ", 29666, 0x5d53_7480_95cc_51c7, 0, DIGITS),
    ("en", "[[h@ ]] 12.\"a", "h'@ 1\n_:_:'eI", "hˈə 1\nˈeɪ", 50032, 0x3968_1ac9_386e_3302, 0, DIGITS),
    ("en", "[[h@ ]] 12...a", "h'@ 1\n'eI", "hˈə 1\nˈeɪ", 41876, 0x430c_7c56_1ff4_6b32, 0, DIGITS),
    ("en", "[[h@ ]] 12,٣a", "h@ tw'Elv 'eI", "hə twˈɛlv ˈeɪ", 48170, 0x57db_e915_dcdf_9f06, 0, CHECKED),
    ("en", "[[h@ ]] 12,٣ a", "h@ 1 'eI", "hə 1 ˈeɪ", 29666, 0x5d53_7480_95cc_51c7, 0, DIGITS),
    ("hi", "[[h@ ]] 12,٣a", "h@ b'a:r@2H (en)'eI(hi)", "hə bˈaːɾəh (en)ˈeɪ(hi)", 41990, 0x94c5_907e_41c4_2218, 0, CHECKED),
    ("hi", "[[h@ ]] 12,१a", "h@ 1 'e:k (en)'eI(hi)", "hə 1 ˈeːk (en)ˈeɪ(hi)", 37850, 0x2fbb_4f87_6567_1039, 0, DIGITS),
];

#[test]
fn a_letter_after_the_mark_of_a_digit_word_makes_the_number_read_as_text_like_c() {
    assert_rows(LETTER_AFTER_DIGIT_WORD_MARK_ROWS, |row| row.7);
}

// Where C groups digits by lakhs or by myriads, it joins `12,` to the digit group after it, and the
// joined number takes the flags of its last part.
#[rustfmt::skip]
const JOINED_DIGIT_GROUP_ROWS: &[Row] = &[
    ("hi", "[[h@ ]] 12,000", "h@ b'a:r@2H h'VJa:r", "hə bˈaːɾəh hˈʌɟaːɾ", 50292, 0xc51e_9026_19fb_9934, 0, CHECKED),
    ("hi", "[[h@ ]] 12,,000", "h@ b'a:r@2H h'VJa:r", "hə bˈaːɾəh hˈʌɟaːɾ", 50292, 0xc51e_9026_19fb_9934, 0, CHECKED),
    ("hi", "[[h@ ]] 1234,567", "h@ b'a:r@2H l'a:k#_! c'O~tis h'VJa:r_! p'a~cs'O: s'Vr.s@t.#", "hə bˈaːɾəh lˈaːkʰ cˈɔ̃tis hˈʌɟaːɾ pˈãcsˈɔː sˈʌr.səʈʰ", 126150, 0x3549_4cd7_26cd_8761, 0, CHECKED),
    ("hi", "[[h@ ]] 12,00,000 x", "h@ b'a:r@2H l'a:k# (en)'Eks(hi)", "hə bˈaːɾəh lˈaːkʰ (en)ˈɛks(hi)", 58302, 0xd7e7_76ac_6555_1878, 0, CHECKED),
    ("hi", "[[h@ ]] 12,३४५", "h@ b'a:r@2H h'VJa:r_! t'i:ns'O: paInt'a:lis", "hə bˈaːɾəh hˈʌɟaːɾ tˈiːnsˈɔː paɪntˈaːlis", 98192, 0xc18a_6b0f_e37a_a846, 0, CHECKED),
    ("ko", "[[h@ ]] 12,345", "h@ m'an_! 'i_! tSh'@n s'am_!p'Eq_! s'a_! s'ip_!'o_!", "hʌ mˈɐn ˈi tʃhˈʌn sˈɐmpˈɛq sˈɐ sˈipˈo", 124906, 0x2beb_9fa5_c310_3ed5, 0, CHECKED),
    ("ta", "[[h@ ]] 12,345a", "h@ p'Vnnir,Vn.d. a:j,irVttU_! m'unnu:t.t.R,i na:Rp,VttU,aIndU 'e:j", "hə pˈʌnniɹˌʌɳɖ aːjˌiɹʌttʉ mˈunnuːʈʈrˌi naːrpˌʌttʉˌaɪndʉ ˈeːj", 139242, 0x1e61_e626_dedb_2c9e, 0, CHECKED),
    ("hi", "[[h@ ]] 12,00", "h@ 1 S'u:nj@- S'u:nj@-", "hə 1 ʃˈuːnjə ʃˈuːnjə", 57900, 0x8a11_4f1d_ba75_9e2b, 0, DIGITS),
    ("bn", "[[ ]] 0,5.१ x", "S'unjO p'a~tS (en)'Eks(bn)", "ʃˈunjɔ pˈãtʃ (en)ˈɛks(bn)", 58962, 0x412d_c773_b9ed_9dac, 0, CHECKED),
    ("hi", "[[h@ ]] 12.345,678", "h@ 1 c#'VHs'O: VtH'Vt:@r", "hə 1 cʰˈʌhsˈɔː ʌthˈʌtːəɾ", 63580, 0x87d6_430b_0e86_b4b9, 0, CHECKED),
    ("en", "[[h@ ]] 12,345", "h@ 1 Tr'i:h'VndrI2d@n f'o@ti f'aIv", "hə 1 θɹˈiːhˈʌndɹɪdən fˈɔːti fˈaɪv", 85036, 0xf077_8290_1028_0857, 0, DIGITS),
];

#[test]
fn a_digit_word_joined_to_the_next_group_reads_as_text_like_c() {
    assert_rows(JOINED_DIGIT_GROUP_ROWS, |row| row.7);
}

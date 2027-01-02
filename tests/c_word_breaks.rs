// Word breaks, pauses and stress that C's `TranslateClause` and `TranslateWord2` set around
// phoneme input, one-letter words of another script and hyphens.

#[path = "common/reader_rows.rs"]
mod reader_rows;

use std::path::Path;

use espeak_ng::{EspeakNg, Parameter, Translator};
use reader_rows::{assert_reader_rows_tuned, Row};

/// A case holds the voice, the input, C's `-x` output, and C's PCM byte count and FNV-1a 64 hash.
type Case = (&'static str, &'static str, &'static str, (usize, u64));

// In phoneme input `:` lengthens and `-` marks a syllabic consonant.
#[rustfmt::skip]
const SYLLABIC: &[Case] = &[
    ("cs", "É,-[[x]]", "dl'oUhe:,e: x\n", (43116, 0x2dc4_05a5_a13e_c1ca)),
    ("cs", "sÉ,-[[x]] cat", "s_ dl'oUhe:,e: x ts'at\n", (59578, 0x1346_2b3e_625c_8417)),
    ("cs", "[[a]] sÉ,-[[x]]", "a s_ dl'oUhe:,e: x\n", (51662, 0xf172_1800_bc03_c62c)),
    ("en", "[[a,-]]", "'a\n", (21914, 0xefe8_ef29_d459_6503)),
    ("en", "[[a',-]]", "'a\n", (21914, 0xefe8_ef29_d459_6503)),
    ("en", "[[,-n]]", "n\n", (14498, 0x0deb_f9b5_33ba_cbc5)),
    ("en", "[[a'n,-]] b", "a,n- b'i:\n", (34706, 0xbff0_e57d_659a_73ff)),
    ("en", "cat,-[[x]]", "k'a,t- x\n", (29968, 0x155b_b2dc_fddb_1111)),
    ("en", "the,-[[xa]]", "D,@ x'a\n", (32864, 0xffc5_dc08_0eb9_1854)),
    ("en", "cat [[,-xa]]", "k'a,t- x,a\n", (35112, 0x5819_cc87_d6ab_188d)),
    ("en", "cat [[=-a]]", "k'a,t- ,a\n", (29968, 0x9a47_3eb8_482b_65c2)),
    ("en", "cat =-[[a]]", "k'a,t- ,a\n", (29968, 0x9a47_3eb8_482b_65c2)),
];

#[test]
fn a_syllabic_marker_takes_the_pending_stress() {
    assert_cases(SYLLABIC);
}

// The stress of `[[,-]]` reaches the last phoneme in Cantonese and Hakka. In French and Mandarin
// C's output shows neither the stress nor the syllabic mark.
#[rustfmt::skip]
const SYLLABIC_AFTER_A_WORD: &[Case] = &[
    ("fr", "arbre [[,-]]", "'arbr\n", (28872, 0x4b46_71cb_9d81_8437)),
    ("fr", "lettre [[,-]]", "l'Etr\n", (28024, 0x6835_4d86_b372_0835)),
    ("fr", "か[[,-]]", "_:(en)dZ'ap@ni:z(fr)l'Etr\n", (51168, 0x0646_54d3_9467_9c45)),
    ("cmn", "[[ma11]] [[,-]]", "ma11_|\n", (20322, 0x886f_4598_a5a1_0bd7)),
    ("cmn", "吗 [[,-]]", "mA11_|\n", (20322, 0x04bf_3f07_9fa1_d5fb)),
    ("cmn", "か[[,-]] a", "_:(en)dZ'a55p@55ni:55z(cmn)@:22_| (en)eI11(cmn)_|\n", (49402, 0xd649_50cb_eba1_1b3e)),
    ("yue", "か[[,-]]", "_:(en)dZ'a1p@1ni:1z(yue)l'e1t,@1_|\n", (55912, 0xa0be_44ce_7597_a6f6)),
    ("hak", "か[[,-]]", "_:(en)dZ'a1p@1ni:1z(hak)l'e1t,@1\n", (55448, 0xc736_4798_5c90_5113)),
];

#[test]
fn a_syllabic_marker_flags_the_last_phoneme_of_the_word_before_it() {
    assert_cases(SYLLABIC_AFTER_A_WORD);
}

#[rustfmt::skip]
const REPEATED_SYLLABIC: &[Case] = &[
    ("en", "cat[[,-]][[-]]", "k'at-\n", (26152, 0xf2f3_0473_b20d_3be4)),
    ("en", "cat [[,-]] [[-]]", "k'at-\n", (26152, 0xf2f3_0473_b20d_3be4)),
    ("en", "cat [[-]] [[,-]]", "k'a,t-\n", (26152, 0xf2f3_0473_b20d_3be4)),
    ("en", "cat [[,-]] [[,-]]", "k'a,t-\n", (26152, 0xf2f3_0473_b20d_3be4)),
    ("en", "cat[[,--]]", "k'a,t-\n", (26152, 0xf2f3_0473_b20d_3be4)),
    ("en", "5[[-]]", "f'aIv-\n", (31826, 0x2872_7fcc_b123_9ab2)),
    ("en", "5[[,-]]", "f'aI,v-\n", (31826, 0x2872_7fcc_b123_9ab2)),
    ("en", "5[[,-]][[-]]", "f'aIv-\n", (31826, 0x2872_7fcc_b123_9ab2)),
    ("tn", "1000", "_|'s-'ikete\n", (37302, 0xf930_ab15_0412_5ff8)),
    ("en", "[[,-a]][[-]][[,-a]]",",a 'a\n", (25912, 0x3fd4_23a9_b11d_d752)),
    ("yue", "[[,-a]][[-]][[,-a]]", ",a1_| ,a1_|\n", (22440, 0xd214_0c60_043b_8ddd)),
    ("yue", "[[,]],[[ma22]][[-]]cat", "ma2_| (en)k'a1t(yue)_|\n", (34460, 0xfa40_79fd_b60a_b533)),
    ("cs", "[[ma11]][[,-]][[-]][[ma22]]lettre", "ma11- ma l'ettRe\n", (51106, 0xfce1_925f_3878_aea5)),
];

#[test]
fn a_later_syllabic_marker_sets_the_stress_of_its_phoneme_again() {
    assert_cases(REPEATED_SYLLABIC);
}

#[rustfmt::skip]
const HYPHEN_AFTER_SILENT_PHONEMES: &[Case] = &[
    ("en", "cat-[[]]-A", "k'at-'eI\n", (32986, 0x296a_c98c_6da8_2f06)),
    ("en", "cat-[[,]]-A", "k'at-'eI\n", (32986, 0x296a_c98c_6da8_2f06)),
    ("en", "cat -[[,]]-dog", "k'at-d'0g\n", (36474, 0x0a38_baa6_91b5_6161)),
    ("sv", "arbre[[,]]-[[,]]-A", "'aRbRE-'A:\n", (21166, 0xc281_53af_6224_2d87)),
];

#[test]
fn phonemes_with_no_sound_between_hyphens_start_no_word() {
    assert_cases(HYPHEN_AFTER_SILENT_PHONEMES);
}

#[rustfmt::skip]
const STRESS_ONLY_WORDS: &[Case] = &[
    ("en", "[[,-]]'s", "_:_:'Es\n", (28544, 0x38a5_362e_e051_bc18)),
    ("en", "[[,-]] ) cat", "_:_:k'at\n", (32492, 0xd047_a403_a88e_df3b)),
    ("en", "[[,]] ) cat", "_:_:k'at\n", (32492, 0xd047_a403_a88e_df3b)),
    ("en", "cat [[,-]] ) dog", "k'a,t-_:_: d'0g\n", (40364, 0x531a_4459_3755_f6b9)),
];

#[test]
fn a_stress_without_a_sound_leaves_the_pause_to_the_next_word() {
    assert_cases(STRESS_ONLY_WORDS);
}

#[rustfmt::skip]
const STRESS_BEFORE_A_WORD: &[Case] = &[
    ("en", "[[,-]]A dog", "a# d'0g\n", (30800, 0x6220_4697_9a87_7420)),
    ("en", "[[,-]] ) A dog", "_:_:a# d'0g\n", (35648, 0x38ce_1bc6_3ecc_5ce0)),
    ("en", "([[,-]]A dog", "a# d'0g\n", (30836, 0xca34_aa34_50d7_253e)),
    ("en", "[[,-]]'A dog", "_:_:a# d'0g\n", (35648, 0x38ce_1bc6_3ecc_5ce0)),
    ("de", "[[,-]][[,-a]]A", ",a _!'A:\n", (29468, 0xac43_e74b_3a66_9d30)),
    ("en", "[[,-]] [[,-]] dog", "d'0g\n", (25684, 0x720c_8522_17c9_da72)),
];

#[test]
fn a_stress_without_a_sound_does_not_reach_the_next_word() {
    assert_cases(STRESS_BEFORE_A_WORD);
}

#[rustfmt::skip]
const LETTER_BEHIND_PHONEME_DIGITS: &[Case] = &[
    ("en", "([[a1]]A dog", "a# d'0g\n", (30836, 0xca34_aa34_50d7_253e)),
    ("en", "-[[a1]]A dog", "a1 a# d'0g\n", (34446, 0x3d06_8a64_3096_28d2)),
    ("en", "-[[1]]IV cat", "1 r,oUm@n_ f'o@ k'at\n", (51290, 0xba89_85e1_d5e1_4ca2)),
    ("en", "-[[5]]a cat", "a# k'at\n", (30808, 0xda71_4596_f4e3_9838)),
    ("en", "1[[]] 5A dog", "w'0n 'eI d'0g\n", (42022, 0x1752_00b9_415f_fafb)),
];

#[test]
fn closing_brackets_part_a_letter_from_the_digit_before_them() {
    assert_cases(LETTER_BEHIND_PHONEME_DIGITS);
}

#[rustfmt::skip]
const LENGTHENER:&[Case] = &[
    ("en", "-:[[a]]", "'a\n", (21828, 0x7894_b9c7_2637_ad48)),
    ("pl", ". -:[[1]]", "1\n", (13274, 0xc3bc_f1d6_f6c0_0dcd)),
    ("pl", "cat . -:[[1]]", "ts'at\n1\n", (42474, 0x72f9_e42d_096b_d7d0)),
];

#[test]
fn a_lengthener_behind_a_syllabic_marker_has_no_sound_to_lengthen() {
    assert_cases(LENGTHENER);
}

#[test]
fn a_stress_only_phoneme_word_leaves_the_embedded_pause_to_the_next_silent_word() {
    let mut translator = Translator::new("en", Some(Path::new("espeak-ng-data"))).expect("voice");
    translator.set_phoneme_input(true);
    for (key, x) in [("5", "a _|_:_: f'aIv k'at"), ("a", "a _|_:_: a# k'at")] {
        let text = format!("[[a ]] <say-as interpret-as=\"telephone\">, ({key}</say-as> cat");
        let doc = translator
            .translate_ssml(&text, Default::default())
            .expect("translate");
        assert_eq!(doc.mnemonic_lines(None, None).expect("-x"), [x], "{text:?}");
    }
}

#[rustfmt::skip]
const LETTERS_OF_OTHER_SCRIPTS: &[Case] = &[
    ("ja", "a\u{2803}ᄀ\u{2801}", "_:(en)'eI _:br'eIl(ja)_|'it_si_!_|n'i:_!_: _:(en)h'aNgul(ja)gij'@q _:(en)br'eIl(ja)_|'it_si_!_:\n", (137322, 0x63ac_7722_ac68_229a)),
    ("ja", "Яa\u{2803}ᄀ\u{2801}", "_:(en)sI2r'IlIk_:j'a: _:'eI _:br'eIl(ja)_|'it_si_!_|n'i:_!_: _:(en)h'aNgul(ja)gij'@q _:(en)br'eIl(ja)_|'it_si_!_:\n", (172398, 0x7154_b3f4_f770_1ee6)),
    ("ko", "가\u{2803}α\u{2801}", "g'a _:(en)br'eIl(ko)_|'iR_!_|'i_!_: (el)'alfa _:(en)br'eIl(ko)_|'iR_!_:\n", (100758, 0xfcb2_8a7f_b0b4_3757)),
    ("ko", "한一क\u{2803} 가", "h'an _:(en)tS'aIni:z(ko)l'et@ _:(en)h'Indi(ko)k'@ _:(en)br'eIl(ko)_|'iR_!_|'i_!_: g'a\n", (138236, 0xeb39_668f_3a2c_cfa6)),
    ("ko", "b α", "(en)b'i:(el) 'alfa(ko)\n", (39334, 0xa153_8084_1cdb_5bf5)),
    ("ko", "b-α", "(en)b'i:(el)'alfa(ko)\n", (37772, 0x096a_42c0_2732_ce76)),
    ("ru", "b α", "(en)b'i:(el) 'alfa(ru)\n", (39448, 0xaeb1_13ac_be64_e54b)),
    ("ko", "क α", "_:(en)h'Indi(ko)k'@(el) 'alfa(ko)\n", (57748, 0x0b83_0af8_35ab_8a03)),
];

#[test]
fn a_letter_for_another_voice_starts_its_word_after_the_switch() {
    assert_cases(LETTERS_OF_OTHER_SCRIPTS);
}

// C maps U+3131 to the jamo U+1100 before it looks for the script, so it is Hangul, not Han.
#[rustfmt::skip]
const HANGUL_NEXT_TO_BRAILLE: &[Case] = &[
    ("yue", "\u{2803}ㄱ\u{2801}", "_:(en)br'eI1l(yue)_|j'a1t_| _|j'i6_| _:_| _:(en)h'a1Ngu1l(yue)gi1j'@1q_| _:(en)br'eI1l(yue)_|j'a1t_| _:_|\n", (111444, 0xb53a_fb69_68aa_3e56)),
    ("yue", "\u{301}\u{301}\u{2803}ㄱ\u{2801}", "_:(en)br'eI1l(yue)_|j'a1t_| _|j'i6_| _:_| _:(en)h'a1Ngu1l(yue)gi1j'@1q_| _:(en)br'eI1l(yue)_|j'a1t_| _:_|\n", (111444, 0xb53a_fb69_68aa_3e56)),
    ("ja", "\u{2803}ㄱ\u{2801}", "_:(en)br'eIl(ja)_|'it_si_!_|n'i:_!_: _:(en)h'aNgul(ja)gij'@q _:(en)br'eIl(ja)_|'it_si_!_:\n", (128792, 0x3e18_321b_9a17_d125)),
    ("ja", "\u{2803}가\u{2801}", "_:(en)br'eIl(ja)_|'it_si_!_|n'i:_!_: _:(en)h'aNgul(ja)gij'@q_: (en)h'aNgul(ja)'a _:(en)br'eIl(ja)_|'it_si_!_:\n", (156210, 0x625c_4b93_d047_7acf)),
    ("cmn", "ㄱ\u{2801}", "_:_| (en)h'a55Ngu55l(cmn)gi55j'@55q_| _:(en)br'eI55l(cmn)_|j'i55_:_|\n", (80442, 0x1a8b_c561_b117_de14)),
    ("en", "\u{2803}ㄱ\u{2801}", "br'eIl_|w'0n_|t'u:_: _:h'aNgul(ko)gij'@q(en) br'eIl_|w'0n_:\n", (112790, 0xffe2_6ae5_ada6_294e)),
];

#[test]
fn hangul_next_to_braille_is_spelled_as_jamo() {
    assert_cases(HANGUL_NEXT_TO_BRAILLE);
}

#[rustfmt::skip]
const GLUED_BRACKET:&[Case] = &[
    ("ko", "\"\\ α", "(en)b'akslaS(ko)_:_: (el)'alfa(ko)\n", (57390, 0x1d98_3063_f552_0b8a)),
    ("ko", "\u{ab}\\ α", "(en)b'akslaS(ko)_:_: (el)'alfa(ko)\n", (57390, 0x1d98_3063_f552_0b8a)),
    ("ar", "\"\\ w", "(en)b'akslaS(ar)_:_: (en)d'Vb@Lj,u:(ar)\n", (63826, 0xe2fd_61dc_f52c_e91c)),
];

#[test]
fn a_glued_brackets_pause_parts_a_symbol_from_the_next_switched_word() {
    assert_cases(GLUED_BRACKET);
}

#[rustfmt::skip]
const HYPHEN_BEFORE_PHONEMES: &[Case] = &[
    ("en", "a -[[a]]", "a# 'a\n", (24586, 0x89d2_a6b2_d6d6_7b81)),
    ("en", "a-[[a]]", "eI 'a\n", (25994, 0x5ce6_4bd7_8440_d092)),
    ("en", "a.-[[x]]", "'eI x\n", (26322, 0x81b6_fb90_2be6_0d4f)),
    ("en", "cat.-[[x]]", "k'at- x\n", (29968, 0x155b_b2dc_fddb_1111)),
    ("en", "a .-[[x]]", "'a#\n", (21460, 0x0472_95be_f0f3_0246)),
];

#[test]
fn a_hyphen_behind_a_blank_keeps_the_article_from_reading_as_a_letter() {
    assert_cases(HYPHEN_BEFORE_PHONEMES);
}

#[rustfmt::skip]
const HYPHEN_AFTER_APOSTROPHE: &[Case] = &[
    ("en", "b '- 12", "b'i:_:_: m'aIn@s tw'Elv\n", (61108, 0x55ff_02ff_c77b_4c67)),
    ("en", "b '_- 12", "b'i:_:_: m'aIn@s tw'Elv\n", (61108, 0x55ff_02ff_c77b_4c67)),
    ("en", "b[[]] )''- 12", "b'i:_:_: m'aIn@s tw'Elv\n", (61108, 0x55ff_02ff_c77b_4c67)),
    ("en", "1[[]] AB'-1", "w'0n ab_:_: m'aIn@s w'0n\n", (63700, 0x8ffd_a02d_bfb0_2dbe)),
    ("en", "b '- \u{967}\u{968}", "b'i:_:_: m'aIn@s _!\n", (46768, 0x9fdf_05fa_72a0_9ba0)),
    ("de", "b '-12", "b'e:_:_: m'i:nUs tsv'Wlf\n", (64470, 0x55a6_f73b_a9e9_ddcb)),
    ("de", "b 5'- 12", "b'e: f'ynf_:_: m'i:nUs tsv'Wlf\n", (76522, 0xa7fe_7561_acfa_ea22)),
    ("fr", "b '- 12", "b'e_:_: d'uz\n", (37098, 0xdedc_10e4_3ce6_26a6)),
    ("en", "b '-", "b'i:_:_:\n", (29840, 0x0852_680d_2853_570f)),
    ("en", "b '-, c", "b'i:_:_:\ns'i:\n", (49258, 0x66cc_765f_5e52_fa4f)),
];

#[test]
fn a_hyphen_behind_an_apostrophe_is_a_word_of_its_own() {
    assert_cases(HYPHEN_AFTER_APOSTROPHE);
}

#[rustfmt::skip]
const CLOSING_SWITCHES: &[Case] = &[
    ("ne", "ا--x", "_:(en)'ar@bIk(ne)'alif_:_: (en)'Eks(ne)\n", (66932, 0x5748_1f00_aa9d_158c)),
    ("ne", "ا x", "_:(en)'ar@bIk(ne)'alif(en) 'Eks(ne)\n", (62084, 0x573b_87d6_c438_600c)),
    ("ne", "x--b", "(en)'Eks(ne)_:_: (en)b'i:(ne)\n", (40770, 0x33d2_5590_a2a4_7320)),
    ("ka", "\u{1}3FaA", "_!(en)'a(ka)_! (en)'eI(ka)\n", (32330, 0x5e38_4ced_85e0_7830)),
    ("bg", "\u{1}3FnI", "_!(en)'En(bg)_! (en)'aI(bg)\n", (35376, 0x4904_a31f_815e_6d7e)),
    ("ka", "\u{1}3Fa b", "_!(en)'a(ka)_! (en)b'i:(ka)\n", (34490, 0xa64b_7976_e1f6_4ced)),
    ("ko", "가α\u{2801}", "g'a (el) 'alfa _:(en)br'eIl(ko)_|'iR_!_:\n", (66438, 0xd9ba_bbad_967e_bc77)),
    ("ar", "αβ\u{2801}", "(el) 'alfa v'ita _:(en)br'eIl(ar)_|w'a:Hid_:\n", (85832, 0xd9cb_24f3_115c_9fcb)),
];

#[test]
fn a_pause_behind_a_closing_switch_keeps_the_next_word_start_before_its_switch() {
    assert_cases(CLOSING_SWITCHES);
}

#[rustfmt::skip]
const PAUSES_AFTER_TONES: &[Case] = &[
    ("yue", "ㄱ'[[1]] A", "_:(en)h'a1Ngu1l(yue)gi1j'@1q_:_:_| (en)'eI1(yue)_|\n", (63956, 0xfaf7_d612_6dba_4206)),
    ("yue", "ㄱ' A", "_:(en)h'a1Ngu1l(yue)gi1j'@1q_:_:_| (en)'eI1(yue)_|\n", (63956, 0xfaf7_d612_6dba_4206)),
    ("yue", "ㄱ) A", "_:(en)h'a1Ngu1l(yue)gi1j'@1q_:_:_| (en)'eI1(yue)_|\n", (63956, 0xfaf7_d612_6dba_4206)),
    ("cmn", "か' A", "_:(en)dZ'a55p@55ni:55z(cmn)@:22_:_:_| (en)eI11(cmn)_|\n", (54250, 0x2cb6_a85f_a344_8a3e)),
];

#[test]
fn a_tone_behind_a_pause_keeps_the_next_word_start_before_its_switch() {
    assert_cases(PAUSES_AFTER_TONES);
}

#[rustfmt::skip]
const SPOKEN_PUNCTUATION: &[Case] = &[
    ("ko", "( α", "(en) l'Eftpa#r,En _: (el)'alfa(ko)\n", (59330, 0x89d2_3667_5a68_b970)),
    ("ko", "} α", "(en) r'aItbreIs _: (el)'alfa(ko)\n", (56648, 0x6f52_1439_9172_e935)),
    ("cmn", "(α", "(en)_| l'E55ftpa#55r,E55n_| _:_| (el)'a55lfa55(cmn)_|\n", (55360, 0x8551_e7c6_9ba7_670e)),
    ("ko", "α β", "(el)'alfa v'ita(ko)\n", (41996, 0xb920_0348_854d_37d3)),
];

#[test]
fn a_spoken_punctuation_name_keeps_the_next_word_start_before_its_switch() {
    assert_cases_tuned(
        SPOKEN_PUNCTUATION,
        |translator| translator.options.punct = Some(Vec::new()),
        |engine| {
            engine.set_parameter(Parameter::Punctuation, 1);
        },
    );
}

#[rustfmt::skip]
const SPOKEN_CAPITALS:&[Case] = &[
    ("ne", "aA", "(en)a#(ne) _#X1(en)'eI(ne)\n", (28730, 0x70a1_3d35_a9e6_3879)),
    ("ne", "x B", "(en)'Eks(ne) _#X1(en)b'i:(ne)\n", (37614, 0x481c_f311_0138_e399)),
    ("ne", "ab B", "(en)'ab(ne) _#X1(en)b'i:(ne)\n", (33934, 0x6ba0_4be4_c9b7_952d)),
    ("ne", "x BC", "(en)'Eks(ne) _#X1_#X1(en)b,i:s'i:(ne)\n", (45614, 0xb5fa_b802_f683_e685)),
    ("uk", "aB", "(en)a(uk) _#X1(en)b'i:(uk)\n", (44710, 0x1dc0_3174_0c02_8b4b)),
    ("ko", "b Α", "(en)b'i:(ko) _#X1(el)'alfa(ko)\n", (41334, 0x870b_62f7_4692_7288)),
];

#[test]
fn a_capital_sound_keeps_the_word_start_before_the_switch() {
    assert_cases_with_capitals(SPOKEN_CAPITALS, 1);
}

#[rustfmt::skip]
const RAISED_CAPITALS: &[Case] = &[
    ("uk", "H\nb", "(en)'eItS(uk)_ (en)b'i:(uk)\n", (54114, 0xea38_f917_62c4_5641)),
    ("uk", "Ab b", "(en)'ab(uk)_ (en)b'i:(uk)\n", (49906, 0xdaae_3d38_c807_771e)),
    ("ne", "A b", "(en)a#(ne)_ (en)b'i:(ne)\n", (29764, 0x722d_b018_3473_47ba)),
    ("uk", "aA b", "(en)a a(uk)_ (en)b'i:(uk)\n", (48128, 0xab16_11fb_8efa_489a)),
];

#[test]
fn a_pitch_reset_after_a_capital_keeps_the_word_start_before_the_switch() {
    assert_cases_with_capitals(RAISED_CAPITALS, 18);
}

fn assert_cases_with_capitals(cases: &[Case], capitals: u8) {
    assert_cases_tuned(
        cases,
        |translator| translator.options.capitals = capitals,
        |engine| {
            engine.set_parameter(Parameter::Capitals, i32::from(capitals));
        },
    );
}

#[rustfmt::skip]
const WORD_GAPS: &[Case] = &[
    ("ne", "국a", "(ko)g'uq(en)_ 'eI(ne)_\n", (47858, 0xf1b4_18d5_701d_d144)),
    ("ne", "국 a", "(ko)g'uq(en)_ 'eI(ne)_\n", (47858, 0xf1b4_18d5_701d_d144)),
    ("ko", "b α", "(en)b'i:(el)_ 'alfa(ko)_\n", (55118, 0x0235_c0f8_2eb5_2f35)),
    ("ko", "cat α", "(en)k'at(el)_ 'alfa(ko)_\n", (58438, 0x2fe0_56ba_c2e8_ce58)),
    ("ne", "ab α", "(en)'ab(el)_ 'alfa(ne)_\n", (54350, 0x665d_ad6f_61fc_e24a)),
];

#[test]
fn a_word_gap_follows_the_switch_that_the_next_word_takes_over() {
    assert_cases_with_gap(WORD_GAPS);
}

#[rustfmt::skip]
const NO_GAP_AFTER_STRESS: &[Case] = &[
    ("en", "[[,-]]A dog", "a#_ d'0g_\n", (45394, 0x5c89_e525_d2f8_656c)),
    ("en", "[[,-]]cat", "k'at_\n", (35536, 0x5e63_8c39_9820_016b)),
    ("en", "[[']]cat", "k'at_\n", (35536, 0x5e63_8c39_9820_016b)),
];

#[test]
fn a_stress_without_a_sound_gets_no_word_gap() {
    assert_cases_with_gap(NO_GAP_AFTER_STRESS);
}

fn assert_cases_with_gap(cases: &[Case]) {
    assert_cases_tuned(
        cases,
        |translator| translator.options.word_gap = 17,
        |engine| {
            engine.set_parameter(Parameter::WordGap, 17);
        },
    );
}

#[rustfmt::skip]
const HYPHEN_BEHIND_PHONEMES: &[Case] = &[
    ("es", "([[x]]-5", "T'inko\n", (33020, 0x1ad8_112d_de83_8abe)),
    ("es", "a-[[x]]-5", "a x T'inko\n", (40574, 0xb6cf_6cbe_78b2_eb13)),
    ("es", "*[[x]]-5", "*x T'inko\n", (39204, 0x542e_2aa9_5540_02e3)),
    ("en", "a-[[x]]-A", "eI x'eI\n", (32604, 0x78a2_5730_d7ad_f9e4)),
];

#[test]
fn a_hyphen_behind_closing_brackets_adds_no_pause() {
    assert_cases(HYPHEN_BEHIND_PHONEMES);
}

#[rustfmt::skip]
const SWITCHED_WORD_AFTER_A_LETTER_NAME: &[Case] = &[
    ("ru", "か cat", "_:(en)dZ'ap@ni:z(ru)l'et@ (en)k'at(ru)\n", (61156, 0x6cc0_9060_0119_a86b)),
    ("bg", "か cat", "_:(en)dZ'ap@ni:z(bg)b'ukva (en)k'at(bg)\n", (67572, 0x3763_c633_3832_631f)),
    ("ar", "か cat", "_:(en)dZ'ap@ni:z(ar)l'et@ (en)k'at(ar)\n", (65202, 0x803d_a3f7_9038_b5dd)),
    ("yue", "か cat", "_:(en)dZ'a1p@1ni:1z(yue)l'e1t@1_| (en)k'a1t(yue)_|\n", (68082, 0x109f_e87c_1b73_55b3)),
    ("cmn", "か cat", "_:(en)dZ'a55p@55ni:55z(cmn)@:22_| (en)ka11t(cmn)_|\n", (56176, 0x369e_3f69_d9ec_2405)),
];

#[test]
fn a_switched_word_after_a_letter_name_starts_before_its_switch() {
    assert_cases(SWITCHED_WORD_AFTER_A_LETTER_NAME);
}

#[rustfmt::skip]
const DOTTED_LETTERS_OF_TWO_ALPHABETS: &[Case] = &[
    ("ko", "가.B", "g'a (en)b'i:(ko)\n", (35564, 0xb3f5_8d80_1db6_0d6c)),
    ("ko", "ㄱ.B", "gij'@q (en)b'i:(ko)\n", (42340, 0xd2a0_975d_051b_d4aa)),
    ("ko", "(가..B", "_:_:g'a (en)b'i:(ko)\n", (39840, 0x6284_24da_7b6a_bbfc)),
    ("ko", "B.가", "(en)b'i:(ko) g'a\n", (35604, 0x5aa6_ce60_f31f_62ba)),
    ("bg", "ж.B", "Z'@ (en)b'i:(bg)\n", (32400, 0xd79e_d3d9_7993_8871)),
    ("hi", "क.B", "k'@ (en)b'i:(hi)\n", (32292, 0x961b_ba19_3b28_bfce)),
    ("ka", "ა.B", "'a (en)b'i:(ka)\n", (31384, 0xe568_b1c4_c704_8bf0)),
];

#[test]
fn dotted_letters_of_two_alphabets_are_separate_words() {
    assert_cases(DOTTED_LETTERS_OF_TWO_ALPHABETS);
}

#[rustfmt::skip]
const SYLLABIC_AFTER_A_SWITCH: &[Case] = &[
    ("cs", "ㄱ-[[a]]", "_:(en)h'aNgul(cs)gij'@q a\n", (51118, 0x4012_80dd_3f7f_ea32)),
    ("cs", "ㄱ[[-]]q", "_:(en)h'aNgul(cs)gij'@q kv'e:\n", (64678, 0x6583_03af_8f75_4148)),
    ("cs", "ㄱ[[-]]", "_:(en)h'aNgul(cs)gij'@q\n", (47644, 0x3a4a_5ccc_fcd8_61bd)),
    ("ru", "ㄱ-[[a]]", "_:(en)h'aNgul(ru)gij'@q a#\n", (51466, 0x35c1_8371_4143_d3e3)),
    ("yue", "ㄱ-[[a]]", "_:(en)h'a1Ngu1l(yue)gi1j'@1q_| a1_|\n", (56194, 0xaaf2_60cd_048c_6970)),
];

#[test]
fn a_syllabic_marker_behind_a_silent_switch_is_not_spoken() {
    assert_cases(SYLLABIC_AFTER_A_SWITCH);
}

#[rustfmt::skip]
const APOSTROPHE_BEFORE_A_PAUSING_WORD: &[Case] = &[
    ("cs", ",[[-]][[-]]'s l", "_:_:s_ 'el\n", (31882, 0x9ce5_3f37_a0f9_f5a1)),
    ("cs", ",[[-]] [[-]]'s l", "_:_:s_ 'el\n", (31882, 0x9ce5_3f37_a0f9_f5a1)),
    ("cs", ",[[- -]]'s l", "_:_:s_ 'el\n", (31882, 0x9ce5_3f37_a0f9_f5a1)),
    ("cs", "a [[-]][[-]]'s l", "_!a_:_: s_ 'el\n", (36614, 0xfa06_bcbd_3b53_172b)),
    ("cs", ",[[-]][[-]]s l", "_:_:s_ 'el\n", (31882, 0x9ce5_3f37_a0f9_f5a1)),
];

#[test]
fn the_pauses_of_an_apostrophe_and_of_the_word_behind_it_do_not_add_up() {
    assert_cases(APOSTROPHE_BEFORE_A_PAUSING_WORD);
}

#[rustfmt::skip]
const ARABIC_IDEOGRAPHS: &[(&str, &str)] = &[
    ("中文", "(cmn)ts.'ong55 w'u@35n(ar)\n"),
    ("日本", "(cmn)z.i.51p'@214n(ar)\n"),
    ("你好", "(cmn)ni214X'Au214(ar)\n"),
    ("你好吗", "(cmn)ni214X'Au214 m'A11(ar)\n"),
    ("中かな", "(cmn)ts.'ong55 _:(en)dZ'ap@ni:z(ar)l'et@ _:(en)dZ'ap@ni:z(ar)l'et@\n"),
    ("ㄱ中", "_:(en)h'aNgul(ar)gij'@q(cmn) ts.'ong55(ar)\n"),
    ("中한", "(cmn)ts.'ong55(ko) h'an(ar)\n"),
    ("한一", "(ko)h'an(cmn) j'i55(ar)\n"),
];

#[test]
fn arabic_reads_each_ideograph_as_a_word() {
    let rows: Vec<Row> = ARABIC_IDEOGRAPHS
        .iter()
        .map(|&(input, x)| Row {
            voice: "ar",
            input,
            x: Some(x),
            ..Row::default()
        })
        .collect();
    assert_reader_rows_tuned(&rows, |_| {}, |_| {});
}

fn assert_cases(cases: &[Case]) {
    assert_cases_tuned(cases, |_| {}, |_| {});
}

fn assert_cases_tuned(
    cases: &[Case],
    tune_translator: impl Fn(&mut Translator),
    tune_engine: impl Fn(&mut EspeakNg),
) {
    let rows: Vec<Row> = cases
        .iter()
        .map(|&(voice, input, x, wav)| Row {
            voice,
            input,
            x: Some(x),
            wav: Some(wav),
            ..Row::default()
        })
        .collect();
    assert_reader_rows_tuned(
        &rows,
        |translator| {
            translator.set_phoneme_input(true);
            tune_translator(translator);
        },
        |engine| {
            engine.set_phoneme_input(true);
            tune_engine(engine);
        },
    );
}

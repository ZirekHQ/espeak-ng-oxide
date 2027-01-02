// tests/c_word_start_edges.rs
//
// Where C starts a word, puts the `-g` gap and spends an embedded command around language
// switches, typed pauses and words without phonemes. Expected values are what C espeak-ng at
// f0fb11a8 produces for `-m`: `-q -x` and the PCM of `-w` (byte count and FNV-1a 64 hash).
// A `None` for the `-x` output marks a row whose text still differs from C.

#[path = "common/c_fields.rs"]
mod c_fields;

use c_fields::{differing_fields, Expected};

/// Voice, `-g`, input, `-x` output, PCM byte count and hash.
type GapRow<'a> = (&'a str, &'a str, &'a str, Option<&'a str>, (usize, u64));

fn assert_rows_with_gap(rows: &[GapRow<'_>]) {
    let differing: Vec<String> = rows
        .iter()
        .flat_map(|&(voice, gap, input, x, wav)| {
            let want = Expected {
                x,
                ipa: None,
                wav: Some(wav),
                events: None,
            };
            differing_fields(&["-v", voice, "-m", "-g", gap], voice, input, &want)
                .into_iter()
                .map(move |field| format!("{field} {voice} -g {gap} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:#?}");
}

#[test]
fn word_gaps_replace_the_copy_of_a_lengthened_sound_like_c() {
    assert_rows_with_gap(&[
        (
            "cmn",
            "0",
            "[[ta s: a]]",
            Some("ta55_| s_| a55_|"),
            (34514, 0xfa0a_8ce2_533a_e6f0),
        ),
        (
            "vi",
            "0",
            "[[a s: a]]",
            Some("a1_| s_| a1_|"),
            (27624, 0x11b4_bab9_f9b9_e469),
        ),
        (
            "en",
            "5",
            "[[a s: a]]",
            Some("a_ s_ 'a_"),
            (37442, 0x3a63_a687_4474_3b11),
        ),
        (
            "en",
            "5",
            "cat [[s:a]]",
            Some("k'at_ sa_"),
            (40718, 0xf37a_fa83_64d2_95a9),
        ),
        (
            "cmn",
            "0",
            "cat [[s:a]]",
            Some("(en)k'a55t(cmn)_| sa55_|"),
            (36834, 0x2fd9_1ccd_05cf_a2d4),
        ),
        (
            "cmn",
            "0",
            "[[a]] [[_:]] [[-]] [[: a]]",
            Some("a55_| _:-55_| a55_|"),
            (35830, 0x7135_852e_674e_a206),
        ),
    ]);
}

#[test]
fn word_gaps_keep_the_copy_inside_a_word_and_of_a_short_pause_like_c() {
    assert_rows_with_gap(&[
        (
            "cmn",
            "0",
            "[[an: a]]",
            Some("a55nn_| a55_|"),
            (34314, 0xbc5b_7b6d_a487_bed3),
        ),
        (
            "cmn",
            "0",
            "cat [[_]] [[:]]",
            None,
            (27438, 0x5fc6_26e9_0212_4c10),
        ),
        (
            "cmn",
            "0",
            "[[a]] [[_|]] [[: a]]",
            Some("a55_| _|_| a55_|"),
            (26868, 0xafc9_8c41_e472_dc04),
        ),
    ]);
}

#[test]
fn hyphens_beside_a_lengthened_sound_read_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "-[[_:]][[:]] cat",
            Some("_:: k'at"),
            (30068, 0xec1b_c995_6385_245b),
        ),
        (
            "cmn",
            "0",
            "-[[_:]][[:]]",
            Some("_::_|"),
            (15698, 0x15df_bc9f_f573_742d),
        ),
        (
            "hi",
            "0",
            "cat. -[[_! ]] [[:]]",
            Some("(en)k'at(hi)\n_!:"),
            (42144, 0x7bdf_ce3f_aeb9_dd25),
        ),
        (
            "en",
            "0",
            "[[-n:a]]",
            Some("n:'a"),
            (26262, 0x9049_1f62_c90c_e7a5),
        ),
        (
            "en",
            "0",
            "dog -[[_:]] [[:]]",
            Some("d'0g-_: _:"),
            (30990, 0xdbfc_2296_9eb3_8f65),
        ),
        (
            "en",
            "0",
            "a[[_:-:]] cat",
            Some("a#_: _:- k'at"),
            (43188, 0x7d63_c946_d5e1_22b7),
        ),
        (
            "en",
            "0",
            "a [[n]] [[- : a]]",
            Some("a#n 'n- a"),
            (25330, 0x5c75_46ca_5cf1_c46b),
        ),
        (
            "ar",
            "0",
            "[[_:]][[:]][[_!]][[:]]dog",
            Some("_::_! _! (en)d'0g(ar)"),
            (31400, 0xca55_d74e_6920_f276),
        ),
    ]);
}

#[test]
fn length_marks_behind_a_switch_read_like_c() {
    assert_rows_with_gap(&[
        (
            "ar",
            "0",
            "5[[_^_ar :]]دوو",
            Some("x'amsa d'u:w"),
            (50706, 0xd1ce_f085_8612_27ac),
        ),
        (
            "yue",
            "0",
            "5[[_^_en : a]]",
            Some("'ng5_| (en)_| a1_|"),
            (31692, 0x9aeb_43ad_9e9d_7cd6),
        ),
        (
            "en",
            "0",
            "5[[_^_fr : a]]",
            Some("f'aIv(base) (fr) a"),
            (37496, 0x5df4_108d_935f_2453),
        ),
        (
            "en",
            "0",
            "-[[_: _: _^_en]] [[:]]",
            Some("_: _:"),
            (18122, 0x1498_f3e9_9b16_0e8d),
        ),
    ]);
}

#[test]
fn marks_without_phonemes_keep_a_waiting_command_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "a -</say-as> [[-]]( x",
            Some("a#_:_:-_:_: 'Eks"),
            (48172, 0xcfa8_f7f6_3531_7f0b),
        ),
        (
            "en",
            "0",
            "a - <prosody pitch=\"high\">[[-]]( x</prosody>",
            Some("a#_:_:-_:_: 'Eks"),
            (48110, 0xac90_f232_ca53_9719),
        ),
        (
            "en",
            "0",
            "\"/<prosody pitch=\"high\">[[-]]( x</prosody>",
            Some("sl'aS_:_:-_:_: 'Eks"),
            (57896, 0xb75e_31bb_bd51_df87),
        ),
        (
            "de",
            "0",
            "\"/<prosody pitch=\"high\">[[-]]( x</prosody>",
            Some("_:_:-_:_:_!'Iks"),
            (43656, 0x8853_18db_3e97_92b0),
        ),
        (
            "de",
            "0",
            "\",<prosody pitch=\"high\">[[-]]( x</prosody>",
            Some("_:_:-_:_:_!'Iks"),
            (43656, 0x8853_18db_3e97_92b0),
        ),
        (
            "en",
            "0",
            "\"%<prosody pitch=\"high\">[[-]]( x</prosody>",
            Some("p3s'Ent_:_:-_:_: 'Eks"),
            (63220, 0xebf8_ca67_2b4b_df7b),
        ),
        (
            "en",
            "0",
            "(/<prosody pitch=\"high\">[[-]]( x</prosody>",
            Some("sl'aS_:_:-_:_: 'Eks"),
            (57896, 0xb75e_31bb_bd51_df87),
        ),
        (
            "en",
            "0",
            "\" /<prosody pitch=\"high\">[[-]]( x</prosody>",
            Some("_:_:sl'aS- _|_:_: 'Eks"),
            (51416, 0xfb52_a36b_34d9_59cc),
        ),
    ]);
}

#[test]
fn alias_text_after_a_switched_word_starts_no_word_like_c() {
    assert_rows_with_gap(&[
        (
            "hi",
            "5",
            "&<sub alias=\"x\">y</sub>",
            Some("(en)_and'Eks(hi)_"),
            (37322, 0x04c9_214f_a60b_c5f8),
        ),
        (
            "hi",
            "5",
            "#<sub alias=\"x\">y</sub>",
            Some("(en)h'aS'Eks(hi)_"),
            (40018, 0xb9da_ef59_8713_821d),
        ),
        (
            "hi",
            "5",
            "cat <sub alias=\"x\">y</sub>",
            Some("(en)k'at'Eks(hi)_"),
            (39976, 0x9239_8542_a3ec_079a),
        ),
        (
            "hi",
            "5",
            "ж<sub alias=\"x\">y</sub>",
            Some("sI*Ik'Ik_:(en)Z'E:'Eks(hi)_"),
            (58846, 0x39f9_b21c_8e8c_7332),
        ),
        (
            "ar",
            "0",
            "α <sub alias=\"x\">y</sub>",
            Some("(el)'alfa(en)'Eks(ar)"),
            (41064, 0x2b04_f4ca_0184_bff9),
        ),
        (
            "ar",
            "5",
            "α <sub alias=\"x\">y</sub>",
            Some("(el)'alfa(en)'Eks(ar)_"),
            (43356, 0xdef9_4b70_b316_91c9),
        ),
        (
            "ru",
            "0",
            "cat <sub alias=\"α\">y</sub>",
            Some("(en)k'at(el)'alfa(ru)"),
            (41654, 0x842f_1d29_60d8_c00c),
        ),
        (
            "hi",
            "0",
            "α <sub alias=\"x y\">y</sub>",
            Some("(el)'alfa(en)'Eksw'aI(hi)"),
            (48772, 0xeca6_ad59_fb28_d983),
        ),
        (
            "ru",
            "0",
            "α <sub alias=\"x\">y</sub> cat",
            Some("(el)'alfa(en) 'Eks k'at(ru)"),
            (52532, 0xe383_bbcb_031c_d1f0),
        ),
    ]);
}

#[test]
fn a_typed_pause_starts_a_word_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[_!]]--[[;]] cat",
            Some("_!_:_: k'at"),
            (33594, 0xb64f_fcdc_ab8a_1fd3),
        ),
        (
            "ar",
            "0",
            "[[_!]]--[[;]] cat",
            Some("_!_:_: (en)k'at(ar)"),
            (34192, 0x6ade_1038_8880_29f8),
        ),
        (
            "en",
            "0",
            "[[_:]]/ cat",
            Some("_: sl'aS k'at"),
            (42394, 0x3929_a2ef_e7d1_f1aa),
        ),
        (
            "en",
            "0",
            "[[_:]] ( slash",
            Some("_:_:_: sl'aS"),
            (37290, 0x8bb4_d171_832b_ce87),
        ),
        (
            "hi",
            "0",
            "[[_:]] slash",
            Some("_: (en)sl'aS(hi)"),
            (32106, 0xac69_d7a6_d8eb_3a44),
        ),
        (
            "en",
            "0",
            "[[_:]] [[s]] cat",
            Some("_: s k'at"),
            (32974, 0x4286_6fde_638d_73e5),
        ),
        (
            "en",
            "5",
            "[[_:]] slash",
            Some("_:_ sl'aS_"),
            (37026, 0x7fbf_c01b_a834_5aa7),
        ),
        (
            "en",
            "0",
            "[[_:]] 5",
            Some("_: f'aIv"),
            (34446, 0x33c2_76ef_bfd4_efff),
        ),
        (
            "cmn",
            "0",
            "[[_:]]好 [[_:]]/ 好",
            Some("_:_| X'Au21_| _:_| (en)sla44S(cmn)_| X'Au214_|"),
            (58022, 0xe30d_02de_5c57_c746),
        ),
    ]);
}

#[test]
fn each_typed_pause_word_starts_a_word_like_c() {
    assert_rows_with_gap(&[
        (
            "cmn",
            "0",
            "[[_: _:]]好",
            Some("_:_| _:_| X'Au214_|"),
            (32732, 0x2c65_6cf8_fa00_179e),
        ),
        (
            "ru",
            "0",
            "[[_: _:]]😀",
            Some("_: _: SyrVk'o ulyb'AjitsV"),
            (55520, 0x767d_93f9_8ddd_35d2),
        ),
        (
            "en",
            "0",
            "[[_: _:]]<sub alias=\"cat\">y</sub>",
            None,
            (111794, 0xe5d8_2e04_db4e_a646),
        ),
        (
            "cmn",
            "0",
            "[[_! _!]]好",
            Some("_!_| _!_| X'Au214_|"),
            (30088, 0xe827_1bcf_4104_31ee),
        ),
        (
            "cmn",
            "0",
            "[[_: _: _:]]好",
            Some("_:_| _:_| _:_| X'Au214_|"),
            (35156, 0xb5e5_5f36_747a_15fe),
        ),
        (
            "en",
            "0",
            "cat-[[_! _!]]",
            Some("k'at- _! _!"),
            (27376, 0x5b8b_e501_86b8_7d18),
        ),
        (
            "en",
            "0",
            "cat-[[_: _: _:]]",
            Some("k'at- _: _: _:"),
            (32444, 0xff76_bb97_1563_a598),
        ),
        (
            "en",
            "0",
            "cat-[[_: a]]",
            Some("k'at- _: a"),
            (33190, 0x6dd5_ec43_e1d0_7858),
        ),
        (
            "en",
            "0",
            "cat-[[_! a]]",
            Some("k'at- _! a"),
            (31868, 0xc9a5_0dae_4782_0f18),
        ),
    ]);
}

#[test]
fn pauses_behind_a_dropped_switch_are_a_word_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[;]][[_^_en]](cat",
            Some("_:_: k'at"),
            (32492, 0xd047_a403_a88e_df3b),
        ),
        (
            "en",
            "0",
            "[[_^_en]](cat",
            Some("_:_: k'at"),
            (32492, 0xd047_a403_a88e_df3b),
        ),
        (
            "en",
            "0",
            "[[;]][[_^_en]]<s>x</s>",
            Some("_:_: 'Es_:_: 'Eks"),
            (46204, 0x0e0c_220b_b11c_d2a2),
        ),
        (
            "en",
            "0",
            "[[;]][[_^_en]]<sub alias=\"x\">y</sub>",
            Some("_:_: s'Vb 'eIli@s _:'i:kw@Lz_:_:_: 'Eks_:_: w'aI"),
            (106810, 0x34e3_e06b_d3e5_0a83),
        ),
        (
            "en",
            "0",
            "[[;]] [[_^_en]](cat",
            Some("_:_: k'at"),
            (32492, 0xd047_a403_a88e_df3b),
        ),
        (
            "en",
            "0",
            "[[a]][[_^_en]](cat",
            Some("a _:_: k'at"),
            (37038, 0xd29b_f914_aec4_6cdc),
        ),
        (
            "en",
            "0",
            "dog [[_^_en]](cat",
            Some("d'0g _:_: k'at"),
            (42282, 0x6985_5b2f_4eea_1c35),
        ),
        (
            "en",
            "5",
            "dog [[_^_en]](cat",
            Some("d'0g_ _:_:_ k'at_"),
            (49158, 0x00c1_2eb5_8b2a_b3c5),
        ),
        (
            "en",
            "0",
            "dog [[_^_en]] ((cat",
            Some("d'0g _:_: k'at"),
            (42282, 0x6985_5b2f_4eea_1c35),
        ),
        (
            "en",
            "5",
            "dog [[_^_en]]((cat",
            Some("d'0g_ _:_:_ k'at_"),
            (49158, 0x00c1_2eb5_8b2a_b3c5),
        ),
        (
            "en",
            "0",
            "[[_^_en]] - cat",
            Some("_:_: k'at"),
            (32492, 0xd047_a403_a88e_df3b),
        ),
    ]);
}

#[test]
fn a_hyphen_behind_a_dropped_switch_is_dropped_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[_: _^_en]]-[[a]]",
            Some("_: 'a"),
            (24338, 0x5da1_c11d_8684_02a3),
        ),
        (
            "en",
            "0",
            "dog [[_^_en]]-[[a]]",
            Some("d'0g a"),
            (28186, 0x7966_3e94_2655_3261),
        ),
        (
            "en",
            "0",
            "[[_^_en]]-[[_: a]]",
            Some("_: 'a"),
            (24338, 0x5da1_c11d_8684_02a3),
        ),
        (
            "en",
            "0",
            "cat[[_^_en]]-[[a]]",
            Some("k'at a"),
            (31098, 0x43e1_86b7_8697_dc1a),
        ),
        (
            "en",
            "5",
            "[[_: _^_en]]-[[_: a]]",
            Some("_:_ _:_ 'a_"),
            (33638, 0x8d0d_1fac_0227_ce2a),
        ),
        (
            "cmn",
            "0",
            "[[_: _^_cmn]]-[[a]]",
            Some("_:_| a55_|"),
            (22940, 0xffbe_e3e6_494c_cbc4),
        ),
    ]);
}

#[test]
fn a_switch_behind_the_same_switch_keeps_its_place_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "5",
            "[[_^_ru]][[_^_ru]] [[-]] cat",
            Some("(ru)_ k'At_"),
            (37976, 0x513a_0b62_5002_3f08),
        ),
        (
            "en",
            "0",
            "[[_^_ru]][[_^_ru]]-[[a]]",
            Some("(ru) 'A"),
            (27182, 0xa990_5d54_c979_500d),
        ),
        (
            "en",
            "5",
            "dog [[_^_ru]][[_^_ru]] [[-]] cat",
            Some("d'0g_ (ru)_ k'At_"),
            (50090, 0x1ad4_a94b_3510_37f5),
        ),
    ]);
}

#[test]
fn a_hyphen_behind_a_typed_pause_starts_no_word_like_c() {
    assert_rows_with_gap(&[
        (
            "fr",
            "0",
            "chat[[_!]]-chat",
            Some("S'a _!S'a"),
            (34246, 0xb09d_c846_bdf4_aef2),
        ),
        (
            "fr",
            "0",
            "x[[_!]]-chat",
            Some("_!'iks _!S'a"),
            (38092, 0xed06_48ac_f0b3_a65c),
        ),
        (
            "fr",
            "0",
            "x[[a _!]]-chat",
            Some("_!'iks a _!S'a"),
            (40802, 0xa3a3_6903_934c_6438),
        ),
        (
            "fr",
            "0",
            "x[[_:]]-chat",
            Some("_!'iks _:S'a"),
            (39414, 0x7883_0d1c_1503_d464),
        ),
        (
            "fr",
            "5",
            "x[[_!]]-chat",
            Some("_!'iks_ _!S'a_"),
            (42676, 0x5d3a_06d5_8c34_af0c),
        ),
        (
            "fr",
            "0",
            "x[[_!]]chat",
            Some("_!'iks _! S'a"),
            (38620, 0xeade_ac35_901b_691c),
        ),
    ]);
}

#[test]
fn a_mark_behind_a_typed_pause_starts_no_word_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[_:]][[-]]-cat",
            Some("_:-k'at"),
            (35712, 0x48a0_ce1b_7f73_77cb),
        ),
        (
            "en",
            "0",
            "[[; _:]][[-]]-cat",
            Some("_:-k'at"),
            (35712, 0x48a0_ce1b_7f73_77cb),
        ),
        (
            "en",
            "0",
            "[[_: ; _:]][[-]]-cat",
            Some("_: _:-k'at"),
            (38136, 0x3b79_59b6_95a4_442b),
        ),
        (
            "en",
            "0",
            "[[_: _:]][[-]]-cat",
            Some("_: _:-k'at"),
            (38136, 0x3b79_59b6_95a4_442b),
        ),
        (
            "en",
            "0",
            "cat [[_:]][[-]]-cat",
            Some("k'at _:-k'at"),
            (47832, 0xabd8_f0b0_db48_b29a),
        ),
        (
            "cmn",
            "0",
            "[[_: ; _:]][[-]]-好",
            None,
            (38290, 0x1362_ddbf_6d2c_f506),
        ),
    ]);
}

#[test]
fn a_switch_ahead_of_one_pause_and_a_switch_is_dropped_like_c() {
    assert_rows_with_gap(&[
        (
            "ru",
            "0",
            "dog-[[_: _^_ru]]кот",
            Some("(en)d'0g _: (ru) k'ot"),
            (38608, 0x1a77_3a62_ae4e_7e4b),
        ),
        (
            "ru",
            "5",
            "dog-[[_: _^_ru]]кот",
            Some("(en)d'0g_ _:_ (ru)_ k'ot_"),
            (47776, 0x35d3_7be1_6202_4c8b),
        ),
        (
            "ru",
            "0",
            "dog-[[_:]][[_^_ru]]кот",
            Some("(en)d'0g _: (ru) k'ot"),
            (38608, 0x1a77_3a62_ae4e_7e4b),
        ),
        (
            "ru",
            "5",
            "dog [[_: _^_ru]]кот",
            Some("(en)d'0g_ _:_ (ru)_ k'ot_"),
            (47776, 0x35d3_7be1_6202_4c8b),
        ),
        (
            "cmn",
            "0",
            "好 dog-[[_: _^_cmn]]",
            Some("X'Au21_| (en)d044g_| _:_| (cmn)_|"),
            (37148, 0xd6d5_20a1_3fbd_2582),
        ),
        (
            "en",
            "0",
            "[[_^_fr _: _^_en]]dog",
            Some("_: d'0g"),
            (27536, 0x5fdf_8558_8bea_8aa2),
        ),
        (
            "en",
            "0",
            "[[_^_fr]]-[[_: _^_en]]dog",
            Some("_: d'0g"),
            (27536, 0x5fdf_8558_8bea_8aa2),
        ),
        (
            "en",
            "5",
            "[[_^_fr _: _^_ru a]]",
            Some("_:_ (ru)_ 'A_"),
            (27886, 0xef39_8816_4817_c3ef),
        ),
        (
            "ru",
            "0",
            "[[_^_fr a _^_ru _: _^_fr]]кот",
            Some("(fr) a _: k'ot"),
            (34634, 0x3dcd_0d4f_7d84_8280),
        ),
        (
            "en",
            "0",
            "[[_^_fr]][[_: _: _^_en]]dog",
            Some("(fr) _\nk'oUl@n 'En_:_: d'0g"),
            (64930, 0x1c70_eb5d_7d3d_7660),
        ),
        (
            "en",
            "0",
            "[[_^_fr _! _^_en]]dog",
            Some("(fr) _! (en) d'0g"),
            (27888, 0xcdbd_f738_7ab7_4a22),
        ),
    ]);
}

#[test]
fn a_word_behind_an_opening_typed_pause_starts_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[_:]]-[[- a]]",
            Some("_:- 'a"),
            (30338, 0x20f6_e397_4b4c_0030),
        ),
        (
            "ru",
            "0",
            "[[_:]]-[[- a]]",
            Some("_:- 'a#"),
            (26736, 0x9613_2f0e_f20e_d247),
        ),
        (
            "en",
            "0",
            "dog [[_:]]-[[- a]]",
            Some("d'0g _:- a"),
            (38838, 0xfe9b_d770_e20c_5601),
        ),
        (
            "en",
            "5",
            "dog [[_:]]-[[- a]]",
            Some("d'0g_ _:-_ a_"),
            (45714, 0xbb63_c381_d3b0_2531),
        ),
        (
            "en",
            "0",
            "[[_:]]-[[a]]",
            Some("_:- 'a"),
            (30338, 0x20f6_e397_4b4c_0030),
        ),
        (
            "en",
            "0",
            "[[_:]] cat",
            Some("_: k'at"),
            (30068, 0xec1b_c995_6385_245b),
        ),
        (
            "en",
            "5",
            "[[_:]] cat",
            Some("_:_ k'at_"),
            (34652, 0xe783_6fd4_88c2_085b),
        ),
        (
            "en",
            "0",
            "[[_:]][[-a]]",
            Some("_:- 'a"),
            (30338, 0x20f6_e397_4b4c_0030),
        ),
        (
            "en",
            "0",
            "[[_:]][[-]] x",
            Some("_:- 'Eks"),
            (35982, 0x4943_ceb1_5100_2fe1),
        ),
    ]);
}

#[test]
fn a_mark_behind_an_untyped_pause_writes_no_blank_like_c() {
    assert_rows_with_gap(&[
        (
            "de",
            "0",
            "\"/ [[-]] x",
            Some("_:_:-_!'Iks"),
            (38506, 0x0b5a_b636_b028_cf5e),
        ),
        (
            "de",
            "0",
            "\"/<prosody pitch=\"high\">[[-]] x</prosody>",
            Some("_:_:-_!'Iks"),
            (38808, 0x4103_2bb4_7ff3_fa70),
        ),
    ]);
}

#[test]
fn a_typed_switch_back_to_the_voice_replaces_the_automatic_one_like_c() {
    assert_rows_with_gap(&[
        (
            "yue",
            "0",
            "yue ab</say-as>[[_^_yue]][[_: _:]]",
            Some("(en)j'u:1_| 'a1b_| (yue)_| __|"),
            (41622, 0xe938_fb6c_3037_680c),
        ),
        (
            "yue",
            "0",
            "ab[[_^_yue]][[_: _:]]",
            Some("(en)'a1b_| (yue)_| __|"),
            (33816, 0xe260_3e24_5a16_5d3b),
        ),
        (
            "yue",
            "0",
            "cat[[_^_yue]]中",
            Some("(en)k'a1t_| (yue)_| z'ung1_|"),
            (42100, 0x5890_6352_eda3_9f28),
        ),
        (
            "yue",
            "5",
            "cat[[_^_yue]]中",
            Some("(en)k'a1t_ (yue)_ z'ung1_"),
            (49430, 0xf87f_2abd_be0a_d0b8),
        ),
        (
            "yue",
            "0",
            "cat[[_^_yue]]",
            Some("(en)k'a1t_| (yue)_|"),
            (26836, 0xbe89_e153_8b9d_5a9d),
        ),
    ]);
}

#[test]
fn a_lengthened_switch_is_doubled_like_c() {
    assert_rows_with_gap(&[
        ("vi", "0", "cat-[[:]]", None, (35966, 0x7496_7e66_5064_87ce)),
        ("vi", "5", "cat-[[:]]", None, (38258, 0x1d1e_7647_5ae6_502e)),
        (
            "cmn",
            "0",
            "cat-[[:]]",
            Some("(en)k'a55t(base)(cmn)_|"),
            (34822, 0xaffe_d796_96ef_1d2a),
        ),
        (
            "cmn",
            "0",
            "dog [[:]][[-]]",
            Some("(en)d'055g(base)(cmn)_|"),
            (33016, 0x7748_050e_a07b_c19e),
        ),
        (
            "ru",
            "0",
            "cat [[:]]",
            Some("(en)k'at(base)(ru)"),
            (28550, 0xa6e0_1b59_2062_fd4f),
        ),
        (
            "ru",
            "0",
            "cat [[:]] [[:]]",
            Some("(en)k'at(base)(ru)"),
            (28550, 0xa6e0_1b59_2062_fd4f),
        ),
        (
            "ru",
            "0",
            "cat [[:]] cat",
            Some("(en)k'at k'at(ru)"),
            (40804, 0x555a_8bb4_3756_2828),
        ),
        (
            "ru",
            "0",
            "cat [[:]]кот",
            Some("(en)k'at(base)(ru) k'ot"),
            (38770, 0x665b_4883_35ac_d795),
        ),
        (
            "ru",
            "0",
            "cat [[:]], cat",
            Some("(en)k'at(base)(ru)\n(en)k'at(ru)"),
            (50398, 0x5ef0_d32d_c99c_9b74),
        ),
        (
            "ru",
            "0",
            "cat, [[:]] cat",
            Some("(en)k'at(ru)\n(en)k'at(ru)"),
            (50090, 0x09d8_62c0_984b_2c24),
        ),
        (
            "fr",
            "0",
            "[[a _^_en : a]]",
            Some("'a(base) (en) a"),
            (23948, 0x8734_6a63_0c49_9c46),
        ),
    ]);
}

#[test]
fn a_length_mark_behind_a_spaced_hyphen_lengthens_its_last_pause_like_c() {
    assert_rows_with_gap(&[
        (
            "cmn",
            "0",
            "dog - [[:]]",
            Some("(en)d'055g(cmn)_:_:_:_|"),
            (31778, 0x6862_d703_3606_a10e),
        ),
        (
            "cmn",
            "0",
            "dog - [[:]][[-]]",
            Some("(en)d'055g(cmn)_:_:_:-55_|"),
            (37864, 0x0809_14ef_5603_521e),
        ),
        (
            "en",
            "0",
            "cat - [[:]] dog",
            Some("k'at_:_:_: d'0g"),
            (44948, 0x0117_f549_c982_8599),
        ),
    ]);
}

#[test]
fn a_typed_pause_and_switch_behind_a_hyphen_keep_the_word_end_like_c() {
    assert_rows_with_gap(&[
        (
            "ru",
            "0",
            "dog -[[_: _^_ru]] cat",
            Some("(en)d'0g _: k'at(ru)"),
            (41328, 0x009a_d9a5_1ffa_2931),
        ),
        (
            "ru",
            "5",
            "dog -[[_: _^_ru]] cat",
            Some("(en)d'0g_ _:_ k'at(ru)_"),
            (48204, 0x28b4_59ef_4893_c0e1),
        ),
    ]);
}

#[test]
fn a_typed_pause_behind_an_opening_hyphen_is_a_word_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "-[[_: a]]",
            Some("_: 'a"),
            (24252, 0xb713_b806_7904_d1a8),
        ),
        (
            "en",
            "0",
            "-[[_! a]]",
            Some("_! 'a"),
            (22930, 0xa66f_9a87_bd38_aff0),
        ),
        (
            "en",
            "0",
            "-[[_: _^_en]][[a]]",
            Some("_: 'a"),
            (24252, 0xb713_b806_7904_d1a8),
        ),
        (
            "en",
            "5",
            "-[[_: _^_en]][[a]]",
            Some("_:_ 'a_"),
            (28836, 0x7aa9_6e7e_4cb5_8ed0),
        ),
        (
            "en",
            "0",
            "-[[_: _^_en]]cat",
            Some("_: k'at"),
            (30068, 0xec1b_c995_6385_245b),
        ),
        (
            "en",
            "0",
            "-[[_: _^_en _:]]",
            Some("_: _:"),
            (18122, 0x1498_f3e9_9b16_0e8d),
        ),
        (
            "en",
            "0",
            "-[[_: _^_ru]] cat",
            Some("_: (ru) k'At"),
            (27614, 0xa124_be01_a36f_e620),
        ),
        (
            "en",
            "5",
            "-[[_: _^_ru]] cat",
            Some("_:_ (ru)_ k'At_"),
            (34490, 0x8b2c_8abf_cf53_4100),
        ),
    ]);
}

#[test]
fn a_language_pause_goes_behind_a_command_and_a_switch_like_c() {
    assert_rows_with_gap(&[
        ("vi", "0", "cat<prosody pitch=\"high\">[[-]]( x</prosody>", Some("(en)k'a1t(vi)_| _|_:_:_| 'i3c_|"), (45372, 0x4105_eead_9924_d904)),
        ("yue", "0", "cat<prosody pitch=\"high\">[[-]]( x</prosody>", Some("(en)k'a1t(yue)_| _|_:_:_| (en)'E1ks(yue)_|"), (53644, 0xbd9d_bcf4_a1b4_e3e9)),
        ("vi", "0", "cat <prosody pitch=\"high\">( x</prosody>", Some("(en)k'a1t(vi)_| _|_:_:_| 'i3c_|"), (37170, 0x2fd8_33a0_4e5d_3acc)),
        ("vi", "0", "cat [[-]] x", Some("(en)k'a1t(vi)_| 'i3c_|"), (39998, 0x9d32_3361_eb80_fda6)),
        ("yue", "0", "<say-as interpret-as=\"tts:char\">b</say-as>[[-]]<prosody pitch=\"high\">cat</prosody>", Some("(en)b'i:1_!(yue)_| _|_:_:_| (en)pr'01s@1di1_| p'I1tS_| _:'i:1kw@L1z_:(yue)_:_:_| (en)h'aI1(yue)_:_:_| (en)k'a1t(yue)_|"), (129560, 0xf89b_7640_8aa7_5b1a)),
        ("fr", "0", " .[[_^_ru]]<s>x</s><say-as interpret-as=\"tts:char\">b</say-as>", Some("(ru)_:_: _!d;s_:_: _!'iks\nb'e_!"), (62160, 0x4a40_0623_9011_a83f)),
    ]);
}

#[test]
fn an_unknown_switch_repeats_the_word_of_an_earlier_input_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[a]] [[_^_zz]]",
            Some("a 'a"),
            (24590, 0x93c2_fa13_8679_d72a),
        ),
        (
            "en",
            "0",
            "[[a]][[_^_zz]]",
            Some("a 'a"),
            (24590, 0x93c2_fa13_8679_d72a),
        ),
        (
            "en",
            "0",
            "[[a]] [[b]] [[_^_zz]] cat",
            Some("a b b k'at"),
            (36308, 0x5ef1_bc5b_7238_cd03),
        ),
        (
            "en",
            "0",
            ",[[_ _^_de_^_en]]",
            Some("_ _"),
            (14858, 0x500f_4419_df00_b78d),
        ),
        (
            "en",
            "0",
            ",[[a _^_zz b]]",
            Some(",a 'a b"),
            (27342, 0xa192_dc5a_8814_a506),
        ),
        (
            "yue",
            "2",
            "-[[a _^_zz]] [[a]]",
            Some("a1_ a1_ a1_"),
            (30278, 0xd0f0_5c7e_d84b_7130),
        ),
        (
            "cmn",
            "2",
            "?[[a _^_zz]]cat",
            Some("?a55_ ?a55_ (en)k'a55t(cmn)_"),
            (47924, 0x35d2_0ec0_4d58_5ce9),
        ),
        (
            "en",
            "5",
            "[[||]][[_^_qq]]",
            Some(""),
            (13274, 0xc3bc_f1d6_f6c0_0dcd),
        ),
        (
            "en",
            "5",
            "[[a ||]][[_^_qq]]",
            Some("'a_"),
            (24206, 0x9aaf_cd87_ec83_9aca),
        ),
        (
            "en",
            "5",
            "[[a||a _^_qq]]",
            Some("a_ a_ a_ 'a_"),
            (41994, 0xbc49_763a_cc0a_7ff6),
        ),
        (
            "ja",
            "2",
            "[[||]][[_^_zz]]chat",
            Some("_:(en)s'i:_ _:'eItS_ _:'eI_ _:t'i:(ja)_"),
            (70008, 0x6e7d_bb3a_a3eb_ce6e),
        ),
    ]);
}

#[test]
fn an_inner_word_break_ends_one_word_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "5",
            "[[a||a _^_fr a]]",
            Some("a_ a_ (fr)_ 'a_"),
            (39082, 0x2b39_c3f7_cc6a_67ec),
        ),
        (
            "en",
            "5",
            "[[a || _^_fr a]]",
            Some("a_ (fr)_ 'a_"),
            (34096, 0x84c0_8922_b8a6_3e9b),
        ),
        (
            "en",
            "5",
            "[[_^_fr a||a]]",
            Some("(fr)_ a_ 'a_"),
            (33632, 0x66f2_dee4_1dbb_7bfd),
        ),
        (
            "fr",
            "5",
            "[[a||a _^_en a]]",
            Some("a_ a_ (en)_ 'a_"),
            (37772, 0x60b8_598e_60e0_2e86),
        ),
        (
            "en",
            "5",
            "[[a||a _^_fr]] cat",
            Some("a_ a_ (fr)_ k'at_"),
            (44184, 0x93a7_b494_64bb_05e5),
        ),
    ]);
}

#[test]
fn an_unknown_switch_carries_the_command_before_it_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "<mark name=\"m\"/>[[_^_zz]]",
            Some("_|"),
            (13274, 0xc3bc_f1d6_f6c0_0dcd),
        ),
        (
            "en",
            "0",
            "<mark name=\"m\"/>[[_^_zz]] cat",
            Some("_| k'at"),
            (27644, 0x8eb1_411e_a474_0c7b),
        ),
        (
            "en",
            "0",
            "\u{1}50P[[_^_zz]] cat",
            Some("_| k'at"),
            (27952, 0x0c00_5916_ba70_9c8b),
        ),
        (
            "yue",
            "0",
            "<mark name=\"m\"/>[[_^_zz]] cat",
            Some("_|_| (en)k'a1t(yue)_|"),
            (27750, 0xe588_ed44_68bb_1874),
        ),
    ]);
}

#[test]
fn a_tone_language_puts_its_gap_behind_a_lone_switch_like_c() {
    assert_rows_with_gap(&[
        (
            "yue",
            "0",
            "[[_^_fr]]",
            Some("(fr)_|"),
            (13582, 0xd6f1_977e_8bd2_3edd),
        ),
        (
            "vi",
            "0",
            "[[_^_fr]]",
            Some("(fr)_|"),
            (13582, 0xd6f1_977e_8bd2_3edd),
        ),
        (
            "cmn",
            "0",
            "[[a _^_fr]]",
            Some("a55_| (fr)_|"),
            (20370, 0xf159_e046_e5a9_1cb5),
        ),
        (
            "yue",
            "0",
            "[[a]][[_^_fr]]",
            Some("a1_| (fr)_|"),
            (18160, 0xdae5_f72f_eee5_a176),
        ),
        (
            "cmn",
            "0",
            "好 [[_^_en]]",
            Some("X'Au214_| (en)_|"),
            (27688, 0x1de3_fde1_3ab9_6e49),
        ),
        (
            "yue",
            "0",
            "[[_^_fr]] [[a]]",
            Some("(fr)_| a1_|"),
            (19082, 0x1f03_deff_6dd1_6f05),
        ),
        (
            "yue",
            "0",
            "[[_^_fr]](cat",
            Some("(fr)_:_:_| (en)k'a1t(yue)_|"),
            (32906, 0x8800_33ce_a048_40e4),
        ),
        (
            "yue",
            "2",
            "; [[a || _^_fr]][[||]]",
            Some("a1_ (fr)_"),
            (20012, 0x2326_0911_fa31_1b16),
        ),
    ]);
}

#[test]
fn a_word_behind_an_opening_switch_keeps_its_space_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[- _^_fr]]<mark name=\"m\"/>",
            Some("(fr)_:_: mk n'@m _:kwjz_:_:_: 'Im sl'aS"),
            (81328, 0x6d17_86b5_cb55_124a),
        ),
        (
            "en",
            "0",
            "[[_^_fr]] \"cat",
            Some("(fr)_:_: k'at"),
            (32536, 0xbe44_46e1_5ea7_622d),
        ),
        (
            "en",
            "0",
            "[[_^_fr]] (cat",
            Some("(fr)_:_: k'at"),
            (32536, 0xbe44_46e1_5ea7_622d),
        ),
        (
            "en",
            "0",
            "[[- _^_fr]] (cat",
            Some("(fr)_:_: k'at"),
            (32536, 0xbe44_46e1_5ea7_622d),
        ),
        (
            "fr",
            "0",
            "[[_^_en]] (chat",
            Some("(en)_:_: S'a"),
            (29470, 0x287b_50a8_e513_fa1b),
        ),
    ]);
}

#[test]
fn an_announced_mark_behind_a_command_carries_one_pause_like_c() {
    let want = Expected {
        x: Some("_!_|"),
        ipa: Some(""),
        wav: Some((14684, 0x7d0b_b644_8828_cad5)),
        events: None,
    };
    let args = ["-v", "cmn", "--punct=-", "-m"];
    let differing = differing_fields(&args, "cmn", "\u{1}3F\u{300a}", &want);
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}

#[test]
fn a_bracket_behind_a_dropped_switch_counts_the_pause_before_the_gap_like_c() {
    assert_rows_with_gap(&[
        (
            "fr",
            "3",
            "<emphasis>[[_^_fr]]</emphasis> VERY",
            None,
            (61380, 0x34bb_f81e_8ea7_b229),
        ),
        (
            "fr",
            "3",
            "<emphasis>[[a _^_fr]] (cat</emphasis> VERY",
            None,
            (51510, 0x5cc7_d982_270f_499d),
        ),
        (
            "fr",
            "3",
            "<emphasis>[[_^_fr]] (cat</emphasis> VERY",
            Some("_!_:_:_ k'a_ (en)v'Eri(fr)_"),
            (45584, 0x88f6_afd1_e612_614d),
        ),
        (
            "en",
            "3",
            "<emphasis>[[_^_en]] \"cat\" dog</emphasis>",
            None,
            (55912, 0x7b04_c09c_5fb3_4278),
        ),
        (
            "sw",
            "3",
            "cat [[_^_sw]] (za cat",
            Some("k'at_ _:_:_ za_ k'at_"),
            (60580, 0x07fc_f262_c4c8_668f),
        ),
    ]);
}

#[test]
fn an_unknown_switch_carries_a_command_only_behind_an_empty_word_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "2",
            r#"[[_^_zz]] <s> <mark name="m"/> [[_^_zz a]]"#,
            Some("_|_ 'a_"),
            (47006, 0x2785_afec_ecb5_9862),
        ),
        (
            "en",
            "2",
            r#"cat ( <s> <mark name="m"/> [[_^_zz a]]"#,
            Some("k'at_\n_|_ 'a_"),
            (62316, 0xf5c0_5c40_cc1a_5176),
        ),
        (
            "en",
            "2",
            r#"cat <s> ( <s> <mark name="m"/> [[_^_zz a]]"#,
            Some("k'at_\n\n_|_ 'a_"),
            (85556, 0x9505_b2a8_d318_9916),
        ),
        (
            "en",
            "2",
            r#"[[||]] <s> <mark name="m"/> [[_^_zz a]]"#,
            Some("'a_"),
            (46080, 0x1c54_397c_0e67_56ba),
        ),
        (
            "en",
            "2",
            r#"[[:]] <s> <mark name="m"/> [[_^_zz a]]"#,
            Some("'a_"),
            (46080, 0x1c54_397c_0e67_56ba),
        ),
    ]);
}

#[test]
fn a_length_mark_behind_a_word_end_lengthens_the_sound_before_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "a [[_^_fr ||:]] cat",
            Some("a#(base) (fr) k'at"),
            (32534, 0x0e81_27ce_14ae_c11e),
        ),
        (
            "yue",
            "0",
            "[[_^_fr ||:]][[a]]",
            Some("(fr)_| a1_|"),
            (19082, 0x1f03_deff_6dd1_6f05),
        ),
        (
            "en",
            "0",
            "[[a]] [[||:a]] cat",
            Some("a: a k'at"),
            (34066, 0x6232_3b14_b7bc_c3d5),
        ),
        (
            "de",
            "2",
            "[[_^_zz]] [[; :]]",
            Some("_"),
            (14200, 0x9d15_1d21_7f97_7685),
        ),
    ]);
}

#[test]
fn a_lengthened_switch_replaces_the_switches_ahead_of_it_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[a]] [[_^_de]] [[_^_hi :]] [[a]]",
            Some("a(base) (hi) 'a"),
            (26172, 0xc812_cbae_3654_0c38),
        ),
        (
            "en",
            "0",
            "[[a]] [[_^_de :]] [[_^_hi :]] [[a]]",
            Some("a(base) (hi) 'a"),
            (26172, 0xc812_cbae_3654_0c38),
        ),
        (
            "en",
            "0",
            "[[a]] [[_^_de]] [[_^_hi ||:]] [[a]]",
            Some("a(base) (hi) 'a"),
            (26172, 0xc812_cbae_3654_0c38),
        ),
        (
            "en",
            "0",
            "[[a]] [[_^_vi]] [[_^_en :]] [[a]]",
            Some("a 'a"),
            (24590, 0x93c2_fa13_8679_d72a),
        ),
    ]);
}

#[test]
fn a_lengthened_switch_is_copied_in_voices_that_pause_only_before_vowels_like_c() {
    assert_rows_with_gap(&[
        (
            "de",
            "0",
            "[[a]] [[_^_hi :]] [[a]]",
            Some("'a(base) (hi) a"),
            (22116, 0x6fd7_0f0d_7a27_8451),
        ),
        (
            "de",
            "0",
            "[[_ _^_vi :]] [[_^_hi :]] [[a]]",
            Some("_(base) (hi) 'a"),
            (22412, 0x1809_dba8_3360_1dcb),
        ),
        (
            "nl",
            "0",
            "[[a _^_vi :]] [[_^_hi :]]",
            Some("'a(base) (hi)"),
            (21166, 0xb5fa_9a8e_de40_665f),
        ),
    ]);
}

#[test]
fn a_dropped_lengthened_switch_leaves_no_word_gap_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "5",
            "[[_^_vi :]] [[_:]][[_^_vi]][[a]]",
            Some("_:_ (vi)_ 'a_"),
            (35178, 0xb07e_e8da_f55e_faf0),
        ),
        (
            "en",
            "5",
            "[[a]] [[_^_vi :]] [[_:]][[_^_vi]][[a]]",
            Some("a_ _:_ (vi)_ 'a_"),
            (41958, 0xefee_4f80_4397_201f),
        ),
    ]);
}

#[test]
fn a_repeated_switch_replaces_the_length_of_the_first_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[_ _^_vi :]] [[_^_vi]] [[a]]",
            Some("_ (vi) 'a"),
            (26670, 0x33e6_ccca_e107_e6b5),
        ),
        (
            "en",
            "0",
            "[[a _^_vi]] [[_^_vi :]] [[a]]",
            Some("a(base) (vi) 'a"),
            (30674, 0xf397_27ee_b51a_c643),
        ),
        (
            "en",
            "0",
            "[[a _^_vi]] [[_^_vi : a]]",
            Some("a(base) (vi) 'a"),
            (30674, 0xf397_27ee_b51a_c643),
        ),
        (
            "en",
            "0",
            "[[a _^_vi :]] [[_^_vi a]]",
            Some("a (vi) 'a"),
            (30366, 0x2e01_b70f_85c9_0b93),
        ),
        (
            "en",
            "0",
            "[[a _^_vi : _^_vi]] [[a]]",
            Some("a (vi) 'a"),
            (30366, 0x2e01_b70f_85c9_0b93),
        ),
        (
            "yue",
            "2",
            "[[_^_hi :]] [[_^_hi :]] [[-]] [[a]]",
            Some("(hi)_ a1_"),
            (28678, 0x2144_dc57_e92e_bf4e),
        ),
    ]);
}

#[test]
fn a_length_mark_next_to_a_switched_word_follows_c() {
    assert_rows_with_gap(&[
        (
            "hi",
            "0",
            "I[[:]].ab",
            Some("(en)'aI; 'ab(hi)"),
            (30210, 0xd378_c3f6_6175_573c),
        ),
        (
            "hi",
            "0",
            "I[[:]]",
            Some("(en)'aI(base)(hi)"),
            (23112, 0xc78e_d6de_62e1_47ab),
        ),
        (
            "ar",
            "0",
            "cat[[:]][[_^_de]]",
            Some("(en)k'at (de)"),
            (27788, 0x6266_62d1_3900_b043),
        ),
        (
            "ar",
            "0",
            "cat[[:]][[_^_de a]]",
            Some("(en)k'at (de) a"),
            (31352, 0xf5c8_82aa_f3cb_194d),
        ),
        (
            "ar",
            "0",
            "cat[[:]] cat",
            Some("(en)k'at k'at(ar)"),
            (40804, 0x93ef_ae00_53be_4b5b),
        ),
        (
            "hi",
            "0",
            "[[_ _^_vi :]]ab",
            Some("_(base) (en) 'ab(hi)"),
            (25390, 0x5b63_c299_7c79_031b),
        ),
        (
            "hi",
            "0",
            "[[a _^_vi :]]ab",
            Some("a(base) (en) 'ab(hi)"),
            (28268, 0x3da7_993f_123a_88c8),
        ),
    ]);
}

#[test]
fn an_opening_mark_before_a_lengthened_switch_makes_no_copy_like_c() {
    assert_rows_with_gap(&[
        (
            "fr",
            "0",
            "-/[[a _^_en]] [[:]]",
            Some("(en)"),
            (13582, 0xd6f1_977e_8bd2_3edd),
        ),
        (
            "fr",
            "0",
            "-/[[a _^_en]] [[: a]]",
            Some("(en) 'a"),
            (20330, 0xd488_eb3f_f286_7c59),
        ),
        (
            "fr",
            "0",
            "-[[: _^_en]] [[:]]",
            Some("(en)"),
            (13582, 0xd6f1_977e_8bd2_3edd),
        ),
        (
            "en",
            "0",
            "-[[: _^_fr :]] cat",
            Some("(fr) k'at"),
            (27688, 0x1d46_bc6e_d34a_fe6d),
        ),
        (
            "fr",
            "0",
            "-[[; _^_en :]]",
            Some("(base)(en)"),
            (13890, 0x0013_13b9_90af_14ed),
        ),
        (
            "fr",
            "0",
            "cat-[[: _^_en :]]",
            None,
            (25140, 0x42c2_96da_60a4_f8c4),
        ),
    ]);
}

#[test]
fn a_length_mark_behind_a_dropped_phoneme_is_dropped_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            ";[[:]] cat",
            Some("k'at"),
            (27644, 0x8eb1_411e_a474_0c7b),
        ),
        (
            "en",
            "0",
            ";[[::k'at]]",
            Some("k'at"),
            (27644, 0x8eb1_411e_a474_0c7b),
        ),
        (
            "en",
            "0",
            ";[[:t]]",
            Some("t"),
            (16988, 0x960c_a02f_dec0_9a07),
        ),
        (
            "fr",
            "2",
            ";[[:]]-cat",
            Some("k'a_"),
            (24626, 0x5698_51f9_25dd_a6cd),
        ),
    ]);
}

#[test]
fn a_word_behind_an_opening_pause_starts_like_c() {
    assert_rows_with_gap(&[
        (
            "cmn",
            "0",
            "[[-]] <say-as interpret-as=\"characters\">a</say-as>",
            Some("_:_:_|(en)'eI55_!(cmn)_|"),
            (27242, 0xc876_629d_d95a_f7f4),
        ),
        (
            "vi",
            "0",
            "-/[[-]] <say-as interpret-as=\"characters\">a</say-as>",
            Some("_:_:_|'a:7_!_|"),
            (31160, 0x3761_8667_03fe_6f47),
        ),
        (
            "cmn",
            "0",
            "[[_^_cmn]] <say-as interpret-as=\"characters\">a</say-as>",
            Some("_:_:_| (en)'eI55_!(cmn)_|"),
            (27242, 0xc876_629d_d95a_f7f4),
        ),
        (
            "cmn",
            "0",
            "/[[a]] <say-as interpret-as=\"characters\">a</say-as>",
            Some("_:_:_|(en)'eI55_!(cmn)_|"),
            (27242, 0xc876_629d_d95a_f7f4),
        ),
        (
            "vi",
            "0",
            "[[-]] <say-as interpret-as=\"characters\">ab",
            Some("_:_:_|,a:1_|b'e7_!_|"),
            (35976, 0xd2e1_2b58_e279_9711),
        ),
        (
            "vi",
            "0",
            "[[%]] <say-as interpret-as=\"characters\">ib",
            Some("_:_:_|,i1_|b'e7_!_|"),
            (36360, 0xfd11_e740_9a98_ce5b),
        ),
        (
            "vi",
            "0",
            "[[=]] <say-as interpret-as=\"characters\">obc",
            Some("_:_:_|,O1_|b,e1_|s'e7_!_|"),
            (41916, 0x92b4_de22_f17d_8509),
        ),
        (
            "en",
            "0",
            "[[_^_en]] [[-]] <say-as interpret-as=\"characters\">a</say-as>",
            Some("_:_: 'eI_!"),
            (30248, 0x8ed7_8c1a_0647_8e75),
        ),
    ]);
}

#[test]
fn a_word_gap_goes_behind_the_switch_a_word_takes_over_like_c() {
    assert_rows_with_gap(&[
        (
            "ru",
            "5",
            "cat,α",
            Some("(en)k'at(el)_ 'alfa(ru)_"),
            (47462, 0x91b1_6728_1f4e_139d),
        ),
        (
            "ru",
            "5",
            "cat αx",
            Some("(en)k'at(el)_ 'alfa(en)_ 'Eks(ru)_"),
            (62210, 0x0c9d_fe06_7ccc_c70d),
        ),
        (
            "ru",
            "5",
            "cat,ж",
            Some("(en)k'at(ru)_ Z'E_"),
            (41460, 0xdc7e_58f3_ee24_fa0d),
        ),
        (
            "ru",
            "5",
            "cat α,x",
            Some("(en)k'at(el)_ 'alfa(en)_ 'Eks(ru)_"),
            (62210, 0x0c9d_fe06_7ccc_c70d),
        ),
        (
            "ru",
            "5",
            "cat αxα",
            Some("(en)k'at(el)_ 'alfa(en)_ 'Eks(el)_ 'alfa(ru)_"),
            (79084, 0x1081_47ee_8017_28ad),
        ),
        (
            "hi",
            "12",
            "cat.α",
            Some("(en)k'at(el)_ 'alfa(hi)_"),
            (52758, 0xecd6_b9c0_0d53_bd04),
        ),
        (
            "hi",
            "5",
            "cat/αx",
            Some("(en)k'at_ sl'aS(el)_ 'alfa(en)_ 'Eks(hi)_"),
            (76308, 0x65a8_4f54_c199_a00b),
        ),
        (
            "ru",
            "0",
            "cat,α",
            Some("(en)k'at(el) 'alfa(ru)"),
            (42878, 0x34a6_7842_b58b_ba2d),
        ),
        (
            "ru",
            "5",
            "cat α x",
            Some("(en)k'at(el)_ 'alfa(en)_ 'Eks(ru)_"),
            (62210, 0x0c9d_fe06_7ccc_c70d),
        ),
    ]);
}

#[test]
fn a_deleted_sound_of_another_table_takes_the_length_mark_behind_it_like_c() {
    assert_rows_with_gap(&[
        (
            "de",
            "0",
            "cat [[_:]] [[_^_fr]] [[;]] [[:]]",
            Some("k'A:t _: (fr)"),
            (32330, 0x953f_31d8_5962_e4bc),
        ),
        (
            "en",
            "0",
            "[[a]] [[_^_fr a]] [[;]] [[:]]",
            Some("a (fr) 'a"),
            (27220, 0x7e6b_c9ad_8514_0e1b),
        ),
        (
            "en",
            "0",
            "[[a]] [[_^_fr]] [[;]] [[_^_de :]] [[a]]",
            Some("a (fr)(base) (de) 'a"),
            (24662, 0x0651_a348_b8b6_f6e0),
        ),
    ]);
}

#[test]
fn a_repeated_switch_loses_the_syllabic_mark_of_the_first_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[_^_fr]] [[-]] [[_^_fr]]",
            Some("(fr)"),
            (13582, 0xd6f1_977e_8bd2_3edd),
        ),
        (
            "en",
            "0",
            "[[: _^_fr]] [[: _^_fr]] [[-]] [[: _^_fr]]",
            Some("(fr)"),
            (13582, 0xd6f1_977e_8bd2_3edd),
        ),
        (
            "en",
            "5",
            "[[a]] [[_^_fr - _^_fr :]] [[a]]",
            Some("a_ (fr)_ 'a_"),
            (34096, 0x84c0_8922_b8a6_3e9b),
        ),
    ]);
}

#[test]
fn a_repeated_switch_keeps_its_own_syllabic_mark_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[_^_fr]] [[_^_fr -]] [[a]]",
            Some("(fr) 'a"),
            (30786, 0xd0d2_58d2_c74e_1e30),
        ),
        (
            "en",
            "0",
            "1[[_^_en : ||:]]",
            Some("w'0n"),
            (28146, 0x6161_26cb_c238_d361),
        ),
        (
            "en",
            "0",
            "hi of[[||:a_ _^_en]]",
            Some("h'aI 0vv a_"),
            (38042, 0xdae3_c6f2_dffe_fb26),
        ),
    ]);
}

#[test]
fn a_length_mark_behind_a_syllabic_mark_lengthens_the_sound_before_like_c() {
    assert_rows_with_gap(&[
        (
            "it",
            "5",
            "[[a: -||:m]]",
            Some("'a:_ m_"),
            (27738, 0xd531_ed08_b5bc_3dde),
        ),
        (
            "ka",
            "5",
            "[[t||-||:m]]",
            Some("'t:-_ m_"),
            (21078, 0x948c_6226_5583_8a03),
        ),
        (
            "ar",
            "2",
            "[[n - :m]]",
            Some("'n:-_ m_"),
            (17270, 0xdbd6_5dc3_4f4e_0b68),
        ),
        (
            "en",
            "0",
            "[[a - : a]]",
            Some("a: 'a"),
            (25534, 0x1eb0_4e8d_6b3d_00f0),
        ),
        (
            "en",
            "0",
            ") [[:; _]]",
            Some("_:_:_:_"),
            (21338, 0x454a_fe6d_a4e6_73cd),
        ),
    ]);
}

#[test]
fn an_unknown_switch_repeats_the_last_word_spoken_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "cat [[_^_zz]]",
            Some("k'at k'at"),
            (40212, 0x8d01_d92e_ffa5_2177),
        ),
        (
            "en",
            "0",
            "x [[_^_zz]] [[a]]",
            Some("'Eks 'Eks a"),
            (42170, 0x209e_6039_02f1_0dd9),
        ),
        (
            "en",
            "0",
            "the [[_^_zz]]",
            Some("D@ D'@"),
            (30384, 0x5744_52d9_f075_c1bf),
        ),
        (
            "en",
            "0",
            "BBC [[_^_zz]]",
            Some("b,i:b,i:s'i: b,i:b,i:s'i:"),
            (60780, 0xdf1a_fcb2_c48b_06cf),
        ),
        (
            "en",
            "0",
            "3.14 [[_^_zz]] cat",
            Some("Tr'i: pOInt w'0n f'o@ Tr'i: pOInt w'0n f'o@ k'at"),
            (113650, 0x8e1d_fa8e_ffa9_021e),
        ),
        (
            "ru",
            "0",
            "кот cat [[_^_zz]]",
            Some("k'ot (en)k'at(ru) k'At"),
            (48994, 0x103f_e2fc_b58d_2a9d),
        ),
    ]);
}

#[test]
fn an_unknown_switch_repeats_the_last_word_of_an_earlier_clause_like_c() {
    assert_rows_with_gap(&[
        (
            "en",
            "0",
            "[[a]]. [[_^_zz]] dog",
            Some("'a\na d'0g"),
            (53294, 0xf0c6_a792_94b0_7522),
        ),
        (
            "en",
            "0",
            "[[_^_fr a]]. [[_^_zz]]",
            Some("(fr) 'a\n'a"),
            (44604, 0xf296_1181_8d9e_248f),
        ),
        (
            "en",
            "0",
            "cat, dog; [[_^_zz]] x. [[_^_zz]]",
            Some("k'at\nd'0g\nd'0g 'Eks\n'Eks"),
            (90824, 0x8d97_08e7_1f78_4cd0),
        ),
        (
            "cmn",
            "0",
            "好. [[_^_zz]] 好",
            Some("X'Au214_|\nX'Au35_| X'Au214_|"),
            (67286, 0x6e1e_ab26_4ee8_3f01),
        ),
        (
            "cs",
            "2",
            "[[n ;]].[[_^_zz ||]]",
            Some("n__\n_"),
            (30550, 0x8797_b4f8_54f0_94c3),
        ),
        (
            "sv",
            "2",
            "[[t]][[_|]].[[_^_base ||]]",
            Some("t_ _|_\n_|_"),
            (13972, 0xc8d7_15ac_e799_cbaa),
        ),
    ]);
}

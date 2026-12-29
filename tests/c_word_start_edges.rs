// tests/c_word_start_edges.rs
//
// Where C starts a word, puts the `-g` gap and spends an embedded command around language
// switches, typed pauses and words without phonemes. Expected values are what C espeak-ng master
// (f0fb11a8) produces for `-m`: `-q -x` and the PCM of `-w` (byte count and FNV-1a 64 hash).
// `None` marks a row whose text still differs from C.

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
            None,
            (42394, 0x3929_a2ef_e7d1_f1aa),
        ),
        (
            "en",
            "0",
            "[[_:]] ( slash",
            None,
            (37290, 0x8bb4_d171_832b_ce87),
        ),
        (
            "hi",
            "0",
            "[[_:]] slash",
            None,
            (32106, 0xac69_d7a6_d8eb_3a44),
        ),
        (
            "en",
            "0",
            "[[_:]] [[s]] cat",
            None,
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
            None,
            (58022, 0xe30d_02de_5c57_c746),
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

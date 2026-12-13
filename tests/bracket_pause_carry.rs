// C's `TranslateClause` gives a bracket's pause to the word after the bracket's own, which keeps
// every glued symbol, and `TranslateWord2` lets that pause take a silent word's embedded flag.

#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;

use reader_rows::Row;
use reader_rows_default::assert_reader_rows;

/// Voice, input, then C's `-x` output, PCM byte count and FNV-1a 64 hash.
type Case = (&'static str, &'static str, &'static str, (usize, u64));

#[rustfmt::skip]
const GLUED: &[Case] = &[
    ("en", "\"+a", "pl'Vs_:_: 'eI\n", (42252, 0x8620_aef8_12d3_854b)),
    ("en", "x \"+a", "'Eks pl'Vs_:_: 'eI\n", (53022, 0x7738_e4b9_3d1f_e019)),
    ("en", "x (+a", "'Eks pl'Vs_:_: 'eI\n", (53022, 0x7738_e4b9_3d1f_e019)),
    ("en", "x )+a", "'Eks pl'Vs_:_: 'eI\n", (53022, 0x7738_e4b9_3d1f_e019)),
    ("en", "x (+) b", "'Eks pl'Vs_:_: b'i:\n", (53762, 0x251e_073a_54cd_e696)),
    ("en", "x \"%\" b", "'Eks p3s'Ent_:_: b'i:\n", (59598, 0x6df3_9be6_f752_9300)),
    ("en", "x (++ b", "'Eks pl'Vspl'Vs_:_: b'i:\n", (64118, 0xda0f_e42d_8728_b902)),
    ("en", "\u{2014} %", "_:_:p3s'Ent\n", (40388, 0x17e9_6216_b446_0bef)),
    ("en", "\u{2014} % b", "_:_:p3s'Ent b'i:\n", (50868, 0x9acd_27dd_6fd2_99f3)),
    ("en", "( \u{2014} % b", "_:_:_:_:p3s'Ent b'i:\n", (55716, 0x84f5_e45b_6f60_e9b3)),
    ("de", "x e.g.<\u{2014} $", "_!'Iks _!,e:g'e:\n_:_:dOl'A:\n", (78820, 0xfff2_bc7b_0f85_cf2e)),
    ("en", "x (+'+ b", "'Eks pl'Vs_:_: pl'Vs b'i:\n", (67518, 0x4923_fc19_f307_899f)),
    ("en", "x (+_+ b", "'Eks pl'Vs_:_: pl'Vs b'i:\n", (67518, 0x4923_fc19_f307_899f)),
    ("en", "x ( + b", "'Eks_:_: pl'Vs b'i:\n", (55532, 0xe67e_ea1a_3a35_6cda)),
    ("en", "x (+", "'Eks pl'Vs\n", (40022, 0x46e3_e781_acb7_1e8f)),
];

#[rustfmt::skip]
const EMBEDDED: &[Case] = &[
    ("en", "x (\u{1}2T\u{2022}b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x ' \u{1}2T\u{2022} b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x - \u{1}2T\u{2022} b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x (\u{1}2T-b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x (\u{1}2T-(b", "'Eks_:_:_:_: b'i:\n", (47276, 0xf760_8f3d_5d6b_9313)),
    ("en", "x (\u{1}2T-\u{1}2T-b", "'Eks_:_: _| b'i:\n", (44146, 0x215d_8548_bfbc_6343)),
    ("en", "x '-\u{1}2T\u{2022}b", "'Eks_:_: _| b'i:\n", (43838, 0xc7d3_cc40_2d86_35a3)),
    ("en", "x (\u{1}2T\u{2022}\u{1}2T\u{2022}b", "'Eks_:_: _| b'i:\n", (44146, 0x215d_8548_bfbc_6343)),
    ("de", "x -['\u{1}2T-\u{1}2T_)", "_!'Iks_:_: _|\n", (32564, 0x8cc7_914a_b6c1_3153)),
    ("en", "x \u{1}2T)", "'Eks _|\n", (26744, 0xc3b9_e1e1_e94b_148f)),
    ("en", "x \u{1}2T\u{2014}_", "'Eks _|\n", (26744, 0xc3b9_e1e1_e94b_148f)),
    ("en", "x \u{1}2T_\u{2022}b", "'Eks _| b'i:\n", (38990, 0xef75_f5dc_91b5_e723)),
];

fn assert_cases(cases: &[Case]) {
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
    assert_reader_rows(&rows);
}

// C's `GetTranslatedPhonemeString` writes nothing for a very short pause that ends its clause.
/// Voice, input, then C's `-x` and `--ipa` output.
const LONE_PAUSE: &[(&str, &str, &str, &str)] = &[
    (
        "en",
        "\u{b7}\u{1}Y\u{bb}\n...e",
        "_|\n'i:\n",
        "\n\u{2c8}i\u{2d0}\n",
    ),
    (
        "en",
        "\u{1}Y\u{3011}\n...e",
        "_|\n'i:\n",
        "\n\u{2c8}i\u{2d0}\n",
    ),
    ("en", ".\n-\u{1}P\u{201d}.", "\n_|\n", "\n\n"),
    ("en", ".\n-\u{1}P\u{3011}.", "\n_|\n", "\n\n"),
];

#[test]
fn a_clause_that_is_only_a_carrying_pause_prints_an_empty_ipa_line() {
    let rows: Vec<Row> = LONE_PAUSE
        .iter()
        .map(|&(voice, input, x, ipa)| Row {
            voice,
            input,
            x: Some(x),
            ipa: Some(ipa),
            ..Row::default()
        })
        .collect();
    assert_reader_rows(&rows);
}

#[test]
fn a_brackets_pause_follows_the_symbols_glued_to_it() {
    assert_cases(GLUED);
}

#[test]
fn a_pre_paused_silent_word_adds_no_carrying_pause() {
    assert_cases(EMBEDDED);
}

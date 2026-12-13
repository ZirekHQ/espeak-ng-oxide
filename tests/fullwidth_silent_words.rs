//! C's `TranslateClause` reads the fullwidth brackets as words with no phonemes (`IsBracket`
//! lists none of them). Expected values come from C `espeak-ng` f0fb11a8.

use std::path::Path;

#[path = "common/cli.rs"]
mod cli;
#[path = "common/reader_rows.rs"]
mod reader_rows;

use espeak_ng::Translator;
use reader_rows::{assert_reader_rows_tuned, Row};

/// Voice, extra CLI options, input and the whole standard output of C.
type Case = (
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static str,
);

const X: &[Case] = &[
    (
        "et",
        &["--punct=.", "-s", "253"],
        "文'）0",
        "_:(en)tS'aIni:z(et)m'&rk_:_: n'ulll\n",
    ),
    ("my", &[], "!'（م", "_:_:_:(en)'ar@bIk(my)m'i:m\n"),
    ("en", &["--punct=（"], "a（b", "a# b'i:\n"),
    ("en", &[], "a（.\n\nb", "'a#\nb'i:\n"),
    ("en", &[], "a（\u{1}", "'a#\n"),
    ("en", &[], "a'\"｝1", "a#_:_:_:_: w'0n\n"),
    ("en", &[], "/’”¡x", "sl'aS_:_:_:_: 'Eks\n"),
    ("tr", &[], "!\n\u{a0}［", "\n\n"),
    ("ar", &[], "\"\\｝( 10", "(en)b'akslaS(ar)_:_: 'A-'aSar,a\n"),
    (
        "ar",
        &[],
        "km'\"\\｝ 10",
        "(en)k,eI'Em(ar)_:_: (en)b'akslaS(ar)_:_: 'A-'aSar,a\n",
    ),
    ("en", &[], "a. ｝ »", "'eI\n\n"),
    ("en", &[], "a. ｝ -", "'eI\n\n"),
    ("en", &[], "a. ｝ \u{1}A", "'eI\n\n"),
    ("en", &[], "a; （ .", "'eI\n\n"),
    ("en", &[], "a; （\n\n.", "'eI\n\n\n"),
    ("lt", &[], "c。（»", "ts;'ee\n\n"),
    ("en-us", &[], "ւ；（„", "_:A@m'i:ni@n(hy)'u:(en-us)\n\n"),
    (
        "my",
        &[],
        "\u{1}0B ） . 本",
        "_|\n_:(en)tS'aIni:z(my)l'et@\n",
    ),
];

const IPA: &[Case] = &[
    ("hy", &[], "）\u{1}S)ł", " (en)ˌɛlstɹˈəʊk(hy)\n"),
    ("ta", &[], "〕'（a", "ˈeːj\n"),
    ("ta", &["-P", "29"], "（\u{1}S 】5", " ˈaɪndʉ\n"),
    ("ta", &["-P", "29"], "（\u{1}S 】文", " tʃˈiːnʌkʉrijˌiːɖʉ\n"),
    ("mr", &["--punct=，"], "｝\u{1}0B>a", " (en)ˈeɪ(mr)\n"),
    ("sr", &[], "｛\u{1}0B{\u{c}+", " plˈus\n"),
    ("my", &[], "\u{1}0B ） . 本", "\n(en)tʃˈaɪniːz(my)lˈetə\n"),
    (
        "sw",
        &[],
        "{/\u{200b}ัส",
        "(en)slˈaʃ tˈaɪ(sw)lˈetəˈetˈatumˈoɟa (en)tˈaɪ(sw)lˈetəˈembˈiliˈa\n",
    ),
    (
        "uk",
        &[],
        "”{wI",
        "βˈiːtkreta fiːhˈurna dˈuʃka (en)dˈʌbəljˌuː ˈaɪ(uk)\n",
    ),
    ("ur", &[], "}%λ「λ", "fˈiːsəd (el)lˈamða lˈamða(ur)\n"),
];

/// Input, then C's `-x` output and the sample count and hash of its `en` audio.
#[rustfmt::skip]
const COMMANDED: &[(&str, &str, (usize, u64))] = &[
    ("b\u{1}0Y）{", "b'i: _|\n", (24396, 0xf3d6_d19c_4ccd_d53d)),
    ("b \u{1}0Y）（", "b'i: _|\n", (24396, 0xf3d6_d19c_4ccd_d53d)),
    ("b \u{1}0Y｝）}", "b'i: _|\n", (24396, 0xf3d6_d19c_4ccd_d53d)),
    ("\u{1}0Y）{ a", "_|_:_: 'eI\n", (28838, 0x92a0_fa98_c16f_7c4c)),
    ("b \u{1}0Y(）{5", "b'i: _|_:_: f'aIv\n", (45824, 0x4e4c_584b_a4c0_ecdc)),
    ("b \u{1}0Y(（{a", "b'i: _|_:_: 'eI\n", (37502, 0xc8d7_e858_6740_1955)),
    ("a, ｝ .", "'eI\n\n", (30042, 0x1d49_43bd_a8b8_b814)),
];

/// C's `TranslateWord2` gives a commanded word with no phonemes a very short pause, and one
/// pause to the word after a run of brackets.
#[test]
fn a_commanded_word_of_brackets_pauses_as_c_does() {
    let rows: Vec<Row> = COMMANDED
        .iter()
        .map(|&(input, x, wav)| Row {
            voice: "en",
            input,
            x: Some(x),
            wav: Some(wav),
            ..Row::default()
        })
        .collect();
    assert_reader_rows_tuned(&rows, |_| {}, |_| {});
}

fn plain_differences(mode: &str, cases: &[Case]) -> Vec<String> {
    cases
        .iter()
        .filter_map(|(voice, options, input, want)| {
            let out = cli::espeak_cli()
                .args(["-q", mode, "-v", voice])
                .args(*options)
                .args(["--", input])
                .output()
                .expect("run espeak_cli");
            let got = String::from_utf8_lossy(&out.stdout).into_owned();
            (!out.status.success() || got != *want)
                .then(|| format!("{voice} {input:?}: C {want:?}, got {got:?}"))
        })
        .collect()
}

#[test]
fn plain_x_matches_c() {
    let bad = plain_differences("-x", X);
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}

#[test]
fn plain_ipa_matches_c() {
    let bad = plain_differences("--ipa", IPA);
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}

#[test]
fn reader_path_matches_c() {
    let row = |voice, input, x| Row {
        voice,
        input,
        x: Some(x),
        ..Row::default()
    };
    assert_reader_rows_tuned(&[row("my", X[1].2, X[1].3)], |_| {}, |_| {});
    assert_reader_rows_tuned(
        &[row("et", X[0].2, X[0].3)],
        |t| t.options.punct = Some(vec!['.']),
        |_| {},
    );
    assert_reader_rows_tuned(
        &[row("en", X[2].2, X[2].3)],
        |t| t.options.punct = Some(vec!['（']),
        |_| {},
    );
}

#[test]
fn closing_pauses_after_a_bracket_word_carry_the_end_of_the_text() {
    let mut engine = espeak_ng::EspeakNg::builder()
        .voice("de")
        .data_dir(Path::new("espeak-ng-data"))
        .build()
        .expect("engine");
    engine.set_phoneme_events(true, false);
    let (_, _, events) = engine.synth_with_events("S，）\n\n").expect("synth");
    let positions: Vec<u32> = events
        .iter()
        .filter(|e| matches!(e.kind, espeak_ng::engine::EventKind::Phoneme(_)))
        .map(|e| e.text_position)
        .collect();
    assert_eq!(positions, [1, 1, 1, 3, 3, 7, 7]);
}

#[test]
fn a_long_run_of_brackets_translates() {
    let translator = Translator::new("en", Some(Path::new("espeak-ng-data"))).expect("translator");
    let ipa = translator.text_to_ipa(&"（'".repeat(20_000));
    assert!(ipa.is_ok(), "{ipa:?}");
}
